//! Installieren, Aktualisieren, Reparieren und Deinstallieren eines Builds.
//!
//! Ablauf (Dateilisten-Modus):
//! 1. **Prüfen** – welche Dateien fehlen oder haben sich geändert (SHA-256 aus dem alten Datensatz bzw.
//!    beim Reparieren/ohne Datensatz per Hash der Datei auf der Platte)?
//! 2. **Herunterladen** – nur die benötigten Inhalte (je SHA-256 einmal) in `<Installationsordner>/.vibe-staging`,
//!    bis zu 4 parallel, mit Range-Resume und Prüfung.
//! 3. **Einsetzen** – erst wenn alles da ist: Dateien an ihren Platz verschieben, vom alten Manifest
//!    verwaltete, nicht mehr benötigte Dateien löschen, Staging entfernen.
//!
//! Archiv-Modus: Archiv laden + prüfen, sicher in den Staging-Ordner entpacken, dann einsetzen.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use futures_util::stream::{self, TryStreamExt};
use tokio_util::sync::CancellationToken;
use vibe_source_protocol::{join_safe, resolve_url, Build, FileEntry};

use crate::auth::{AuthManager, SourceCtx};
use crate::error::{Error, Result};
use crate::install::db::{InstallMode, InstalledGame, ManagedFile};
use crate::install::download::{download_blob, part_path, sha256_file};
use crate::install::progress::{Phase, Tracker};
use crate::install::{archive, PARALLEL_DOWNLOADS, STAGING_DIR};

pub struct InstallRequest<'a> {
    pub ctx: &'a SourceCtx,
    pub build: &'a Build,
    pub dir: &'a Path,
    /// Bisherige Installation in diesem Ordner (für Updates: nur geänderte Dateien laden, alte löschen).
    pub prev: Option<&'a InstalledGame>,
    /// Jede vorhandene Datei per SHA-256 prüfen (Reparieren).
    pub full_verify: bool,
}

#[derive(Debug, Clone)]
pub struct InstallOutcome {
    pub mode: InstallMode,
    pub files: Vec<ManagedFile>,
    /// Anzahl der (neu) eingesetzten Dateien.
    pub replaced: usize,
}

pub fn staging_dir(dir: &Path) -> PathBuf {
    dir.join(STAGING_DIR)
}

/// Installiert/aktualisiert/repariert einen Build.
pub async fn install_build(
    auth: &AuthManager,
    req: InstallRequest<'_>,
    tracker: &Tracker,
    cancel: &CancellationToken,
) -> Result<InstallOutcome> {
    req.build.validate()?;
    // Der Staging-Ordner gehört dem Launcher – kein Build darf dort Dateien ablegen.
    let reserved = |p: &str| {
        p.split('/')
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case(STAGING_DIR))
    };
    if req.build.files.iter().any(|f| reserved(&f.path)) || reserved(&req.build.launch.executable) {
        return Err(Error::new(
            "invalid_build",
            format!("Pfade unter `{STAGING_DIR}` sind reserviert"),
        ));
    }
    tokio::fs::create_dir_all(req.dir).await?;
    if !req.build.files.is_empty() {
        install_files(auth, &req, tracker, cancel).await
    } else if req.build.archive.is_some() {
        install_archive(auth, &req, tracker, cancel).await
    } else {
        Err(Error::new(
            "invalid_build",
            "Der Build enthält keine Dateien",
        ))
    }
}

fn to_managed(f: &FileEntry) -> ManagedFile {
    ManagedFile {
        path: f.path.clone(),
        size: f.size,
        sha256: f.sha256.clone(),
        executable: f.executable,
    }
}

/// Hasht Dateien auf der Platte (blockierend in einem Hintergrund-Thread).
async fn hash_on_disk(
    path: PathBuf,
    tracker: &Tracker,
    cancel: &CancellationToken,
) -> Result<String> {
    // Tracker ist nicht 'static – Fortschritt wird über einen Kanal zurückgemeldet.
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<u64>();
    let c = cancel.clone();
    let handle = tokio::task::spawn_blocking(move || {
        sha256_file(&path, Some(&c), |n| {
            let _ = tx.send(n);
        })
    });
    while let Some(n) = rx.recv().await {
        tracker.add(n);
    }
    handle.await?
}

async fn install_files(
    auth: &AuthManager,
    req: &InstallRequest<'_>,
    tracker: &Tracker,
    cancel: &CancellationToken,
) -> Result<InstallOutcome> {
    let build = req.build;
    let staging = staging_dir(req.dir);

    // --- 1. Prüfen ---
    tracker.set_phase(Phase::Preparing);
    let prev_by_path: HashMap<&str, &ManagedFile> = req
        .prev
        .map(|p| p.files.iter().map(|f| (f.path.as_str(), f)).collect())
        .unwrap_or_default();
    let mut needed: Vec<&FileEntry> = Vec::new();
    let mut to_hash: Vec<(&FileEntry, PathBuf)> = Vec::new();
    for f in &build.files {
        let target = join_safe(req.dir, &f.path)?;
        let meta = tokio::fs::metadata(&target)
            .await
            .ok()
            .filter(|m| m.is_file());
        let Some(meta) = meta else {
            needed.push(f);
            continue;
        };
        if meta.len() != f.size {
            needed.push(f);
            continue;
        }
        match prev_by_path.get(f.path.as_str()) {
            Some(p) if !req.full_verify => {
                if p.sha256 != f.sha256 {
                    needed.push(f);
                }
                // sonst: unverändert laut Datensatz → nichts zu tun
            }
            _ => to_hash.push((f, target)),
        }
    }
    if !to_hash.is_empty() {
        tracker.set_phase(Phase::Verifying);
        tracker.reset(
            to_hash.iter().map(|(f, _)| f.size).sum(),
            to_hash.len() as u64,
        );
        for (f, path) in to_hash {
            let actual = hash_on_disk(path, tracker, cancel).await?;
            tracker.file_done();
            if actual != f.sha256 {
                needed.push(f);
            }
        }
    }
    needed.sort_by(|a, b| a.path.cmp(&b.path));

    // --- 2. Herunterladen ---
    let mut blobs: Vec<(&FileEntry, url::Url)> = Vec::new();
    let mut seen_sha = HashSet::new();
    for f in &needed {
        if seen_sha.insert(f.sha256.as_str()) {
            blobs.push((f, resolve_url(&req.ctx.base, &f.download_url())?));
        }
    }
    let total: u64 = blobs.iter().map(|(f, _)| f.size).sum();
    if !blobs.is_empty() {
        tokio::fs::create_dir_all(&staging).await?;
        let mut already = 0u64;
        for (f, _) in &blobs {
            let dest = staging.join(&f.sha256);
            already += tokio::fs::metadata(&dest)
                .await
                .map(|m| m.len())
                .unwrap_or(0);
            already += tokio::fs::metadata(part_path(&dest))
                .await
                .map(|m| m.len())
                .unwrap_or(0);
        }
        ensure_space(req.dir, total.saturating_sub(already))?;
        tracker.set_phase(Phase::Downloading);
        tracker.reset(total, blobs.len() as u64);
        stream::iter(blobs.iter().map(Ok::<_, Error>))
            .try_for_each_concurrent(PARALLEL_DOWNLOADS, |(f, url)| {
                let dest = staging.join(&f.sha256);
                async move {
                    download_blob(
                        auth, req.ctx, url, &dest, f.size, &f.sha256, tracker, cancel,
                    )
                    .await
                }
            })
            .await?;
    }
    if cancel.is_cancelled() {
        return Err(Error::Interrupted);
    }

    // --- 3. Einsetzen ---
    tracker.set_phase(Phase::Installing);
    tracker.reset(needed.len() as u64, needed.len() as u64);
    let mut uses: HashMap<&str, usize> = HashMap::new();
    for f in &needed {
        *uses.entry(f.sha256.as_str()).or_default() += 1;
    }
    for f in &needed {
        let src = staging.join(&f.sha256);
        let dst = join_safe(req.dir, &f.path)?;
        let left = uses.get_mut(f.sha256.as_str()).expect("gezählt");
        *left -= 1;
        place_file(&src, &dst, *left > 0)?;
        set_executable(&dst, f.executable)?;
        tracker.add(1);
        tracker.file_done();
    }
    let new_files: Vec<ManagedFile> = build.files.iter().map(to_managed).collect();
    if let Some(prev) = req.prev {
        remove_obsolete(req.dir, &prev.files, &new_files)?;
    }
    remove_staging(req.dir);
    Ok(InstallOutcome {
        mode: InstallMode::Files,
        files: new_files,
        replaced: needed.len(),
    })
}

async fn install_archive(
    auth: &AuthManager,
    req: &InstallRequest<'_>,
    tracker: &Tracker,
    cancel: &CancellationToken,
) -> Result<InstallOutcome> {
    let build = req.build;
    let a = build.archive.as_ref().expect("geprüft");
    let staging = staging_dir(req.dir);

    // Reparieren: sind alle Dateien noch korrekt, ist nichts zu tun.
    if let Some(prev) = req
        .prev
        .filter(|p| p.mode == InstallMode::Archive && req.full_verify)
    {
        tracker.set_phase(Phase::Verifying);
        tracker.reset(prev.size(), prev.files.len() as u64);
        let mut all_ok = true;
        for f in &prev.files {
            let path = join_safe(req.dir, &f.path)?;
            let ok = match tokio::fs::metadata(&path).await {
                Ok(m) if m.is_file() && m.len() == f.size => {
                    hash_on_disk(path, tracker, cancel).await? == f.sha256
                }
                _ => false,
            };
            tracker.file_done();
            if !ok {
                all_ok = false;
                break;
            }
        }
        if all_ok {
            return Ok(InstallOutcome {
                mode: InstallMode::Archive,
                files: prev.files.clone(),
                replaced: 0,
            });
        }
    }

    // --- Herunterladen ---
    tracker.set_phase(Phase::Preparing);
    tokio::fs::create_dir_all(&staging).await?;
    let url = resolve_url(&req.ctx.base, &a.url)?;
    let dest = staging.join(format!("archive-{}.zip", a.sha256));
    let already = tokio::fs::metadata(&dest)
        .await
        .map(|m| m.len())
        .unwrap_or(0)
        + tokio::fs::metadata(part_path(&dest))
            .await
            .map(|m| m.len())
            .unwrap_or(0);
    ensure_space(req.dir, (a.size + build.size).saturating_sub(already))?;
    tracker.set_phase(Phase::Downloading);
    tracker.reset(a.size, 1);
    download_blob(
        auth, req.ctx, &url, &dest, a.size, &a.sha256, tracker, cancel,
    )
    .await?;

    // --- Entpacken (in den Staging-Ordner) ---
    tracker.set_phase(Phase::Installing);
    tracker.reset(build.size, 0);
    let extract_dir = staging.join("extract");
    if extract_dir.exists() {
        tokio::fs::remove_dir_all(&extract_dir).await?;
    }
    let max_total = build
        .size
        .max(a.size)
        .saturating_mul(4)
        .max(256 * 1024 * 1024);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<u64>();
    let (archive_path, out, prefix, c) = (
        dest.clone(),
        extract_dir.clone(),
        a.strip_prefix.clone(),
        cancel.clone(),
    );
    let handle = tokio::task::spawn_blocking(move || {
        archive::extract_zip(&archive_path, &out, prefix.as_deref(), max_total, &c, |n| {
            let _ = tx.send(n);
        })
    });
    while let Some(n) = rx.recv().await {
        tracker.add(n);
    }
    let files = match handle.await? {
        Ok(f) => f,
        Err(e) => {
            let _ = tokio::fs::remove_dir_all(&extract_dir).await;
            if matches!(&e, Error::App { code, .. } if code == "unsafe_archive" || code == "bad_archive")
            {
                // Ein unbrauchbares Archiv nicht für einen späteren Versuch aufheben.
                let _ = tokio::fs::remove_file(&dest).await;
            }
            return Err(e);
        }
    };
    if !files.iter().any(|f| f.path == build.launch.executable) {
        let _ = tokio::fs::remove_dir_all(&extract_dir).await;
        return Err(Error::new(
            "invalid_build",
            format!("Startdatei `{}` fehlt im Archiv", build.launch.executable),
        ));
    }

    // --- Einsetzen ---
    for f in &files {
        let src = join_safe(&extract_dir, &f.path)?;
        let dst = join_safe(req.dir, &f.path)?;
        place_file(&src, &dst, false)?;
        set_executable(&dst, f.executable)?;
    }
    if let Some(prev) = req.prev {
        remove_obsolete(req.dir, &prev.files, &files)?;
    }
    remove_staging(req.dir);
    let replaced = files.len();
    Ok(InstallOutcome {
        mode: InstallMode::Archive,
        files,
        replaced,
    })
}

/// Setzt eine Datei aus dem Staging an ihren Platz (verschieben, oder kopieren falls der Inhalt noch
/// für weitere Pfade gebraucht wird).
fn place_file(src: &Path, dst: &Path, copy: bool) -> Result<()> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match std::fs::symlink_metadata(dst) {
        Ok(m) if m.is_dir() => {
            return Err(Error::new(
                "path_conflict",
                format!(
                    "`{}` ist ein Ordner und kann nicht ersetzt werden",
                    dst.display()
                ),
            ));
        }
        Ok(_) => std::fs::remove_file(dst).map_err(|e| {
            Error::new(
                "file_in_use",
                format!(
                    "`{}` kann nicht ersetzt werden ({e}) – läuft das Spiel noch?",
                    dst.display()
                ),
            )
        })?,
        Err(_) => {}
    }
    if copy {
        std::fs::copy(src, dst)?;
    } else if std::fs::rename(src, dst).is_err() {
        // Anderes Laufwerk o. Ä. → kopieren
        std::fs::copy(src, dst)?;
        let _ = std::fs::remove_file(src);
    }
    Ok(())
}

#[cfg(unix)]
fn set_executable(path: &Path, exec: bool) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = if exec { 0o755 } else { 0o644 };
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
    Ok(())
}

#[cfg(not(unix))]
fn set_executable(_path: &Path, _exec: bool) -> Result<()> {
    Ok(())
}

/// Löscht Dateien, die das alte Manifest verwaltet hat und die nicht mehr gebraucht werden.
/// Fremde Dateien (nie vom Launcher installiert) bleiben unangetastet.
pub fn remove_obsolete(dir: &Path, old: &[ManagedFile], new: &[ManagedFile]) -> Result<usize> {
    let keep: HashSet<String> = new.iter().map(|f| f.path.to_lowercase()).collect();
    let mut dirs = BTreeSet::new();
    let mut removed = 0;
    for f in old {
        if keep.contains(&f.path.to_lowercase()) {
            continue;
        }
        let Ok(path) = join_safe(dir, &f.path) else {
            continue;
        };
        if std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
            std::fs::remove_file(&path)?;
            removed += 1;
        }
        if let Some(p) = path.parent() {
            dirs.insert(p.to_path_buf());
        }
    }
    remove_empty_dirs(dir, dirs);
    Ok(removed)
}

/// Entfernt leere Ordner (von innen nach außen) bis zum Installationsordner (exklusiv).
fn remove_empty_dirs(root: &Path, dirs: BTreeSet<PathBuf>) {
    // Tiefste zuerst
    let mut list: Vec<PathBuf> = dirs.into_iter().collect();
    list.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    for d in list {
        let mut cur = d.as_path();
        while cur.starts_with(root) && cur != root {
            if std::fs::remove_dir(cur).is_err() {
                break; // nicht leer oder schon weg
            }
            match cur.parent() {
                Some(p) => cur = p,
                None => break,
            }
        }
    }
}

pub fn remove_staging(dir: &Path) {
    let s = staging_dir(dir);
    if s.exists() {
        if let Err(e) = std::fs::remove_dir_all(&s) {
            tracing::warn!(
                "Staging-Ordner {} konnte nicht entfernt werden: {e}",
                s.display()
            );
        }
    }
}

/// Verwirft angefangene Downloads; entfernt den Installationsordner, wenn er danach leer ist.
pub fn discard_staging(dir: &Path) {
    remove_staging(dir);
    let _ = std::fs::remove_dir(dir);
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallReport {
    pub removed: usize,
    /// Ordner blieb bestehen, weil er noch fremde Dateien enthält.
    pub kept_dir: bool,
}

/// Deinstalliert: löscht nur verwaltete Dateien und danach leere Ordner.
pub fn uninstall(dir: &Path, files: &[ManagedFile]) -> Result<UninstallReport> {
    let removed = remove_obsolete(dir, files, &[])?;
    remove_staging(dir);
    let kept_dir = if dir.exists() {
        std::fs::remove_dir(dir).is_err()
    } else {
        false
    };
    Ok(UninstallReport { removed, kept_dir })
}

/// Freier Speicherplatz prüfen (+ 32 MiB Reserve).
pub fn ensure_space(dir: &Path, needed: u64) -> Result<()> {
    if needed == 0 {
        return Ok(());
    }
    match fs4::available_space(dir) {
        Ok(avail) if avail < needed + 32 * 1024 * 1024 => Err(Error::new(
            "disk_full",
            format!(
                "Nicht genug Speicherplatz: benötigt {}, frei {}",
                crate::util::format_bytes(needed),
                crate::util::format_bytes(avail)
            ),
        )),
        Ok(_) => Ok(()),
        Err(e) => {
            tracing::warn!("Freier Speicher für {} unbekannt: {e}", dir.display());
            Ok(())
        }
    }
}
