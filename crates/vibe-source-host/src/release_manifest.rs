//! Release-Manifest-Import: Ein GitHub-Release enthält neben den Spieldateien (jede als eigenes Asset)
//! eine `manifest.json` mit Dateiliste und Startkonfiguration:
//!
//! ```json
//! { "id": "salzwind", "title": "…", "version": "0.4.0", "engine": "…",
//!   "builds": [ { "platform": "windows-x86_64", "size": 123, "files": [{ "path": "…", "size": 1, "sha256": "…" }],
//!                 "launch": { "executable": "Salzwind.exe", "args": [], "workingDir": ".", "env": {} } } ] }
//! ```
//!
//! Ein `builds[]`-Eintrag entspricht dem Build im Protokoll. Der Import lädt nur Dateien, deren SHA-256
//! noch nicht im Blob-Speicher liegt – ein Update, bei dem sich eine `.pck` geändert hat, lädt also nur
//! diese eine Datei. Jede Datei wird beim Laden gehasht und gegen das Manifest geprüft.
//!
//! Asset-Namen: GitHub erlaubt kein `/` im Namen. Für `patches/hotfix1.pck` werden deshalb (in dieser
//! Reihenfolge) `patches/hotfix1.pck`, `patches.hotfix1.pck`, `patches_hotfix1.pck` und `hotfix1.pck`
//! gesucht. Mehrdeutigkeit ist unkritisch: Bevorzugt wird ein Asset, dessen GitHub-Digest passt, sonst
//! eines mit passender Größe – und am Ende entscheidet immer der SHA-256 aus dem Manifest.

use std::collections::HashSet;
use std::path::Path;

use axum::http::StatusCode;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use vibe_source_protocol::{Build, FileEntry};

use crate::error::{AppError, AppResult};
use crate::github::GhAsset;
use crate::jobs::{self, BuildImportParams, Progress};
use crate::media::register_blob;
use crate::state::AppState;
use crate::util;

/// Name des Manifest-Assets im Release.
pub const MANIFEST_ASSET_NAME: &str = "manifest.json";
/// Obergrenze für die Größe der `manifest.json`.
pub const MANIFEST_MAX_BYTES: u64 = 1 << 20;

/// Inhalt einer `manifest.json` aus einem Release.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseManifest {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub engine: Option<String>,
    pub builds: Vec<Build>,
}

fn invalid(msg: impl Into<String>) -> AppError {
    AppError::new(StatusCode::BAD_REQUEST, "manifest_invalid", msg)
}

/// Liest und prüft eine `manifest.json` (Pfade, Duplikate, Größen, Startdatei in `files`).
pub fn parse_manifest(data: &[u8]) -> AppResult<ReleaseManifest> {
    let mut m: ReleaseManifest = serde_json::from_slice(data).map_err(|e| {
        invalid(format!(
            "manifest.json ist kein gültiges Release-Manifest: {e}"
        ))
    })?;
    if m.builds.is_empty() {
        return Err(invalid("manifest.json enthält keine Builds"));
    }
    let mut platforms = HashSet::new();
    for (i, b) in m.builds.iter_mut().enumerate() {
        if !platforms.insert(b.platform.clone()) {
            return Err(invalid(format!(
                "manifest.json: Plattform `{}` kommt mehrfach vor",
                b.platform
            )));
        }
        if b.files.is_empty() {
            return Err(invalid(format!(
                "manifest.json: builds[{i}] enthält keine Dateiliste (`files`)"
            )));
        }
        // Die Dateien kommen aus den Release-Assets und landen im eigenen Blob-Speicher;
        // fremde URLs und Archive werden nicht übernommen.
        b.archive = None;
        for f in &mut b.files {
            f.url = None;
        }
        b.validate().map_err(|e| {
            let issues: Vec<String> = e
                .issues
                .iter()
                .map(|issue| {
                    let path = issue.path.replacen("build", &format!("builds[{i}]"), 1);
                    format!("{path}: {}", issue.message)
                })
                .collect();
            invalid(format!(
                "manifest.json ist ungültig – {}",
                issues.join("; ")
            ))
        })?;
    }
    Ok(m)
}

impl ReleaseManifest {
    /// Build für genau diese Plattform.
    pub fn build_for(&self, platform: &str) -> AppResult<Build> {
        self.builds
            .iter()
            .find(|b| b.platform == platform)
            .cloned()
            .ok_or_else(|| {
                let have: Vec<&str> = self.builds.iter().map(|b| b.platform.as_str()).collect();
                AppError::new(
                    StatusCode::BAD_REQUEST,
                    "platform_missing",
                    format!(
                        "manifest.json enthält keinen Build für `{platform}` (vorhanden: {})",
                        have.join(", ")
                    ),
                )
            })
    }

    /// Prüft, ob `manifest.version` (falls angegeben) zur importierten Version passt.
    pub fn check_version(&self, version: &str) -> AppResult<()> {
        let Some(mv) = self
            .version
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        else {
            return Ok(());
        };
        if util::version_from_tag(mv) != version {
            return Err(AppError::new(
                StatusCode::BAD_REQUEST,
                "version_mismatch",
                format!(
                    "manifest.json nennt Version {mv}, importiert werden soll {version} – Tag und Manifest passen nicht zusammen"
                ),
            ));
        }
        Ok(())
    }
}

/// Das `manifest.json`-Asset eines Releases (Name ohne Groß-/Kleinschreibung).
pub fn find_manifest_asset(assets: &[GhAsset]) -> Option<&GhAsset> {
    assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(MANIFEST_ASSET_NAME))
}

/// Mögliche Asset-Namen für einen Pfad, spezifischste zuerst.
pub fn asset_name_candidates(path: &str) -> Vec<String> {
    let mut out = vec![path.to_string()];
    if let Some((_, base)) = path.rsplit_once('/') {
        for c in [
            path.replace('/', "."),
            path.replace('/', "_"),
            base.to_string(),
        ] {
            if !out.contains(&c) {
                out.push(c);
            }
        }
    }
    out
}

fn asset_sha(a: &GhAsset) -> Option<String> {
    a.digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .map(str::to_ascii_lowercase)
}

/// Ergebnis der Asset-Suche für eine Datei.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetMatch<'a> {
    Found(&'a GhAsset),
    /// Kein Asset mit passendem Namen.
    Missing,
    /// Es gibt Assets mit passendem Namen, aber Größe bzw. Digest passen nicht.
    Mismatch(&'a GhAsset),
}

/// Sucht das Release-Asset zu einer Datei aus dem Manifest.
pub fn match_asset<'a>(file: &FileEntry, assets: &'a [GhAsset]) -> AssetMatch<'a> {
    let names = asset_name_candidates(&file.path);
    let mut found: Vec<&GhAsset> = Vec::new();
    let exact = names
        .iter()
        .flat_map(|n| assets.iter().filter(move |a| a.name == *n));
    let folded = names.iter().flat_map(|n| {
        assets
            .iter()
            .filter(move |a| a.name.eq_ignore_ascii_case(n))
    });
    for a in exact.chain(folded) {
        if !found.iter().any(|f| f.id == a.id) {
            found.push(a);
        }
    }
    let Some(first) = found.first() else {
        return AssetMatch::Missing;
    };
    if let Some(a) = found
        .iter()
        .find(|a| asset_sha(a).as_deref() == Some(file.sha256.as_str()) && a.size == file.size)
    {
        return AssetMatch::Found(a);
    }
    if let Some(a) = found
        .iter()
        .find(|a| a.size == file.size && asset_sha(a).is_none())
    {
        return AssetMatch::Found(a);
    }
    AssetMatch::Mismatch(first)
}

/// Was mit einer Datei des Manifests passiert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilePlan<'a> {
    /// Liegt (mit gleichem SHA-256 und gleicher Größe) schon im Blob-Speicher.
    Stored,
    Download(&'a GhAsset),
    Missing,
    Mismatch(&'a GhAsset),
}

/// Plant den Import: welche Dateien liegen schon vor, welche kommen von welchem Asset?
pub async fn plan<'a>(
    state: &AppState,
    files: &[FileEntry],
    assets: &'a [GhAsset],
) -> Vec<FilePlan<'a>> {
    let mut out = Vec::with_capacity(files.len());
    for f in files {
        let stored = matches!(state.store.head(&f.sha256).await, Ok(Some(size)) if size == f.size);
        out.push(if stored {
            FilePlan::Stored
        } else {
            match match_asset(f, assets) {
                AssetMatch::Found(a) => FilePlan::Download(a),
                AssetMatch::Missing => FilePlan::Missing,
                AssetMatch::Mismatch(a) => FilePlan::Mismatch(a),
            }
        });
    }
    out
}

/// Lädt eine Antwort mit Obergrenze in den Speicher.
async fn read_capped(resp: reqwest::Response, max: u64) -> AppResult<Vec<u8>> {
    let too_large =
        || AppError::too_large(format!("manifest.json ist größer als {} KB", max >> 10));
    if resp.content_length().is_some_and(|l| l > max) {
        return Err(too_large());
    }
    let mut out = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| {
            AppError::upstream("github_error", format!("Download abgebrochen: {e}"))
        })?;
        if (out.len() + chunk.len()) as u64 > max {
            return Err(too_large());
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

/// Lädt die `manifest.json` eines Releases (serverseitig mit Token) und prüft sie.
pub async fn fetch_manifest(
    state: &AppState,
    repo: &str,
    asset: &GhAsset,
) -> AppResult<ReleaseManifest> {
    if asset.size > MANIFEST_MAX_BYTES {
        return Err(AppError::too_large(format!(
            "manifest.json ist größer als {} KB",
            MANIFEST_MAX_BYTES >> 10
        )));
    }
    let resp = state.github.open_asset_download(repo, asset.id).await?;
    let data = read_capped(resp, MANIFEST_MAX_BYTES).await?;
    if let Some(expected) = asset_sha(asset) {
        let got = hex::encode(Sha256::digest(&data));
        if expected != got {
            return Err(AppError::new(
                StatusCode::BAD_GATEWAY,
                "digest_mismatch",
                format!("SHA-256 der manifest.json stimmt nicht mit GitHub überein (erwartet {expected}, erhalten {got})"),
            ));
        }
    }
    parse_manifest(&data)
}

/// Fehler für Dateien ohne passendes Asset (fehlend oder Größe/Digest abweichend).
fn plan_error(files: &[FileEntry], plans: &[FilePlan<'_>]) -> Option<AppError> {
    let missing: Vec<String> = files
        .iter()
        .zip(plans)
        .filter(|(_, p)| matches!(p, FilePlan::Missing))
        .map(|(f, _)| {
            let names = asset_name_candidates(&f.path);
            if names.len() > 1 {
                format!("`{}` (gesucht: {})", f.path, names.join(", "))
            } else {
                format!("`{}`", f.path)
            }
        })
        .collect();
    if !missing.is_empty() {
        return Some(AppError::new(
            StatusCode::BAD_REQUEST,
            "asset_missing",
            format!(
                "Im Release fehlt das Asset für {} Datei(en) aus der manifest.json: {}",
                missing.len(),
                missing.join("; ")
            ),
        ));
    }
    let mismatched: Vec<String> = files
        .iter()
        .zip(plans)
        .filter_map(|(f, p)| match p {
            FilePlan::Mismatch(a) => Some(format!(
                "`{}` → Asset `{}` hat {} Bytes{}, laut manifest.json {} Bytes",
                f.path,
                a.name,
                a.size,
                if asset_sha(a).is_some_and(|s| s != f.sha256) {
                    " und einen anderen SHA-256"
                } else {
                    ""
                },
                f.size
            )),
            _ => None,
        })
        .collect();
    if !mismatched.is_empty() {
        return Some(AppError::new(
            StatusCode::BAD_REQUEST,
            "asset_mismatch",
            format!(
                "Release-Assets passen nicht zur manifest.json: {}",
                mismatched.join("; ")
            ),
        ));
    }
    None
}

/// Ergebnis eines Manifest-Imports (vor dem Speichern in der Datenbank).
pub struct ImportedBuild {
    pub build: Build,
    pub origin: String,
    pub downloaded_files: usize,
    pub downloaded_bytes: u64,
    pub reused_files: usize,
}

/// Job-Teil des Imports: Release + Manifest laden, prüfen, fehlende Dateien laden und als Blobs ablegen.
pub async fn import_build(
    state: &AppState,
    p: &BuildImportParams,
    repo: &str,
    release_id: u64,
    manifest_asset_id: u64,
    work: &Path,
    progress: &Progress,
) -> AppResult<ImportedBuild> {
    progress.report("download", "Frage GitHub ab …", 0, None, true);
    let release = state.github.release(repo, release_id).await?;
    if let Some(tag) = p.github_tag.as_deref() {
        if tag != release.tag_name {
            return Err(AppError::validation(format!(
                "Release {release_id} hat den Tag `{}`, nicht `{tag}`",
                release.tag_name
            )));
        }
    }
    let masset = release
        .assets
        .iter()
        .find(|a| a.id == manifest_asset_id)
        .ok_or_else(|| AppError::not_found("Das Manifest-Asset gehört nicht zu diesem Release"))?;
    progress.report("download", "Lade manifest.json …", 0, None, true);
    let manifest = fetch_manifest(state, repo, masset).await?;
    manifest.check_version(&p.version)?;
    let mut build = manifest.build_for(&p.platform)?;
    if let Some(launch) = &p.launch {
        build.launch = launch.clone();
    }
    if !p.platform.starts_with("windows-") {
        let exe = build.launch.executable.to_lowercase();
        for f in &mut build.files {
            if f.path.to_lowercase() == exe {
                f.executable = true;
            }
        }
    }
    build
        .validate()
        .map_err(|e| AppError::validation(format!("Build ungültig: {e}")))?;

    progress.report("download", "Prüfe vorhandene Dateien …", 0, None, true);
    let plans = plan(state, &build.files, &release.assets).await;
    if let Some(e) = plan_error(&build.files, &plans) {
        return Err(e);
    }
    let max = state.config.max_upload_bytes;
    let total = build.size;
    let mut done = 0u64;
    let mut reused = 0usize;
    let mut downloads: Vec<(&FileEntry, &GhAsset)> = Vec::new();
    for (f, plan) in build.files.iter().zip(&plans) {
        match plan {
            FilePlan::Stored => {
                // Registry auffrischen, damit die Speicherbereinigung den Blob nicht anfasst.
                register_blob(state, &f.sha256, f.size).await?;
                done += f.size;
                reused += 1;
            }
            FilePlan::Download(a) => {
                if f.size > max {
                    return Err(AppError::too_large(format!(
                        "`{}` ist größer als das Limit von {} MB",
                        f.path,
                        max >> 20
                    )));
                }
                downloads.push((f, a));
            }
            FilePlan::Missing | FilePlan::Mismatch(_) => unreachable!("von plan_error abgefangen"),
        }
    }

    let dir = work.join("files");
    tokio::fs::create_dir_all(&dir).await?;
    let mut fetched: HashSet<String> = HashSet::new();
    let mut downloaded_bytes = 0u64;
    let count = downloads.len();
    for (i, (f, asset)) in downloads.into_iter().enumerate() {
        if !fetched.insert(f.sha256.clone()) {
            // gleicher Inhalt unter mehreren Pfaden – nur einmal laden
            done += f.size;
            continue;
        }
        let label = format!("Lade {} ({}/{count}) …", f.path, i + 1);
        progress.report("download", &label, done, Some(total), true);
        let resp = state.github.open_asset_download(repo, asset.id).await?;
        let tmp = dir.join(i.to_string());
        let base = done;
        let (size, sha) = jobs::download_with(resp, &tmp, max, |n| {
            progress.report("download", &label, base + n, Some(total), false)
        })
        .await?;
        if size != f.size {
            return Err(AppError::new(
                StatusCode::BAD_GATEWAY,
                "size_mismatch",
                format!(
                    "`{}` (Asset `{}`): {size} Bytes geladen, laut manifest.json {} Bytes",
                    f.path, asset.name, f.size
                ),
            ));
        }
        if sha != f.sha256 {
            return Err(AppError::new(
                StatusCode::BAD_GATEWAY,
                "digest_mismatch",
                format!(
                    "SHA-256 von `{}` (Asset `{}`) stimmt nicht mit der manifest.json überein (erwartet {}, erhalten {sha})",
                    f.path, asset.name, f.sha256
                ),
            ));
        }
        state
            .store
            .put_file(&sha, &tmp, size)
            .await
            .map_err(AppError::internal)?;
        register_blob(state, &sha, size).await?;
        done += size;
        downloaded_bytes += size;
    }
    progress.report("verify", "Alle Dateien geprüft", total, Some(total), true);
    if let Some(id) = manifest.id.as_deref().filter(|id| *id != p.game_id) {
        tracing::debug!(
            manifest_id = id,
            game = %p.game_id,
            "manifest.json nennt eine andere Spiel-ID"
        );
    }
    Ok(ImportedBuild {
        origin: format!("github:{repo}@{}/{}", release.tag_name, masset.name),
        build,
        downloaded_files: fetched.len(),
        downloaded_bytes,
        reused_files: reused,
    })
}

/// Vorschau für die Oberfläche: Inhalt des Manifests und was beim Import geladen würde.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestPreview {
    pub asset_id: u64,
    pub asset_name: String,
    pub id: Option<String>,
    pub title: Option<String>,
    pub version: Option<String>,
    pub engine: Option<String>,
    pub builds: Vec<BuildPreview>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildPreview {
    pub platform: String,
    pub size: u64,
    pub file_count: usize,
    pub executable: String,
    /// Dateien, die schon im Speicher liegen (werden nicht geladen).
    pub reused_files: usize,
    pub download_files: usize,
    pub download_bytes: u64,
    /// Pfade ohne passendes Release-Asset.
    pub missing: Vec<String>,
    /// Pfade, deren Asset in Größe/Digest abweicht.
    pub mismatched: Vec<String>,
}

pub async fn preview(
    state: &AppState,
    repo: &str,
    release_id: u64,
    asset_id: Option<u64>,
) -> AppResult<ManifestPreview> {
    let release = state.github.release(repo, release_id).await?;
    let masset = match asset_id {
        Some(id) => release.assets.iter().find(|a| a.id == id),
        None => find_manifest_asset(&release.assets),
    }
    .ok_or_else(|| AppError::not_found("Release enthält keine manifest.json"))?;
    let manifest = fetch_manifest(state, repo, masset).await?;
    let mut builds = Vec::new();
    for b in &manifest.builds {
        let plans = plan(state, &b.files, &release.assets).await;
        let mut bp = BuildPreview {
            platform: b.platform.clone(),
            size: b.size,
            file_count: b.files.len(),
            executable: b.launch.executable.clone(),
            reused_files: 0,
            download_files: 0,
            download_bytes: 0,
            missing: vec![],
            mismatched: vec![],
        };
        for (f, plan) in b.files.iter().zip(&plans) {
            match plan {
                FilePlan::Stored => bp.reused_files += 1,
                FilePlan::Download(_) => {
                    bp.download_files += 1;
                    bp.download_bytes += f.size;
                }
                FilePlan::Missing => bp.missing.push(f.path.clone()),
                FilePlan::Mismatch(_) => bp.mismatched.push(f.path.clone()),
            }
        }
        builds.push(bp);
    }
    Ok(ManifestPreview {
        asset_id: masset.id,
        asset_name: masset.name.clone(),
        id: manifest.id,
        title: manifest.title,
        version: manifest.version,
        engine: manifest.engine,
        builds,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn manifest(files: &str, exe: &str) -> String {
        format!(
            r#"{{ "id": "salzwind", "title": "Salzwind", "version": "0.4.0", "engine": "4.7.2",
                 "builds": [ {{ "platform": "windows-x86_64", "size": 30, "files": [{files}],
                   "launch": {{ "executable": "{exe}", "args": [], "workingDir": ".", "env": {{}} }} }} ] }}"#
        )
    }

    fn file(path: &str, size: u64, sha: &str) -> String {
        format!(r#"{{ "path": "{path}", "size": {size}, "sha256": "{sha}" }}"#)
    }

    fn ok_files() -> String {
        [
            file("Salzwind.exe", 10, SHA_A),
            file("patches/hotfix1.pck", 20, SHA_B),
        ]
        .join(",")
    }

    fn asset(id: u64, name: &str, size: u64, digest: Option<&str>) -> GhAsset {
        GhAsset {
            id,
            name: name.into(),
            size,
            content_type: String::new(),
            digest: digest.map(|d| format!("sha256:{d}")),
        }
    }

    fn entry(path: &str, size: u64, sha: &str) -> FileEntry {
        FileEntry {
            path: path.into(),
            size,
            sha256: sha.into(),
            url: None,
            executable: false,
        }
    }

    #[test]
    fn parses_valid_manifest() {
        let m = parse_manifest(manifest(&ok_files(), "Salzwind.exe").as_bytes()).unwrap();
        assert_eq!(m.version.as_deref(), Some("0.4.0"));
        assert_eq!(m.engine.as_deref(), Some("4.7.2"));
        let b = m.build_for("windows-x86_64").unwrap();
        assert_eq!(b.files.len(), 2);
        assert_eq!(b.launch.executable, "Salzwind.exe");
        assert_eq!(b.launch.working_dir.as_deref(), Some("."));
        let e = m.build_for("linux-x86_64").unwrap_err();
        assert_eq!(e.code, "platform_missing");
        assert!(e.message.contains("windows-x86_64"), "{}", e.message);
    }

    #[test]
    fn parses_real_salzwind_shape() {
        // Auszug der echten Salzwind-0.4.0-manifest.json (Felder und Schreibweise unverändert)
        let json = r#"{
          "id": "salzwind", "title": "Salzwind – Die Insel Möwenfels", "version": "0.4.0",
          "engine": "4.7.2-stable (official)",
          "builds": [ { "platform": "windows-x86_64", "size": 115584008,
            "files": [
              { "path": "Salzwind.exe", "size": 109268480, "sha256": "d34d36f3be1a6c49c56525ae86469b92e4f417ddf0b43cf00dd80c385c4b0562" },
              { "path": "Salzwind.pck", "size": 6315528, "sha256": "2848938be3b46e675fc865d4b7ca5183b93357ccddf0039ad3052fcecb6a8d12" }
            ],
            "launch": { "executable": "Salzwind.exe", "args": [], "workingDir": ".", "env": {} } } ]
        }"#;
        let m = parse_manifest(json.as_bytes()).unwrap();
        m.check_version("0.4.0").unwrap();
        assert_eq!(m.builds[0].size, 115584008);
    }

    #[test]
    fn rejects_invalid_manifests() {
        let cases = [
            // Pfad-Traversal
            manifest(
                &[file("../evil.exe", 10, SHA_A), file("b.pck", 20, SHA_B)].join(","),
                "../evil.exe",
            ),
            // absoluter Pfad / Backslash
            manifest(
                &[file("C:/x.exe", 10, SHA_A), file("b.pck", 20, SHA_B)].join(","),
                "C:/x.exe",
            ),
            manifest(
                &[
                    file("Salzwind.exe", 10, SHA_A),
                    file("a\\\\b.pck", 20, SHA_B),
                ]
                .join(","),
                "Salzwind.exe",
            ),
            // Duplikat (ohne Groß-/Kleinschreibung)
            manifest(
                &[
                    file("Salzwind.exe", 10, SHA_A),
                    file("salzwind.EXE", 20, SHA_B),
                ]
                .join(","),
                "Salzwind.exe",
            ),
            // Startdatei nicht in files
            manifest(&ok_files(), "Other.exe"),
            // Größe passt nicht zur Summe
            manifest(
                &[file("Salzwind.exe", 10, SHA_A), file("b.pck", 5, SHA_B)].join(","),
                "Salzwind.exe",
            ),
            // kein SHA-256
            manifest(
                &[file("Salzwind.exe", 10, "abc"), file("b.pck", 20, SHA_B)].join(","),
                "Salzwind.exe",
            ),
            // keine Dateien / keine Builds / kaputtes JSON
            manifest("", "Salzwind.exe"),
            r#"{ "builds": [] }"#.to_string(),
            "{ kein json".to_string(),
        ];
        for c in &cases {
            let e = parse_manifest(c.as_bytes()).expect_err(c);
            assert_eq!(e.code, "manifest_invalid", "{c}");
        }
        // Plattform doppelt
        let one = r#"{ "platform": "windows-x86_64", "size": 1, "files": [{ "path": "a.exe", "size": 1, "sha256": "SHA" }], "launch": { "executable": "a.exe" } }"#
            .replace("SHA", SHA_A);
        let dup = format!(r#"{{ "builds": [{one}, {one}] }}"#);
        assert_eq!(
            parse_manifest(dup.as_bytes()).unwrap_err().code,
            "manifest_invalid"
        );
        // unbekannte Plattform
        let unknown = format!(
            r#"{{ "builds": [{}] }}"#,
            one.replace("windows-x86_64", "amiga")
        );
        assert!(parse_manifest(unknown.as_bytes()).is_err());
    }

    #[test]
    fn strips_foreign_urls_and_archives() {
        let json = format!(
            r#"{{ "builds": [ {{ "platform": "any", "size": 1,
                "files": [{{ "path": "a.exe", "size": 1, "sha256": "{SHA_A}", "url": "https://evil.example/a" }}],
                "archive": {{ "url": "https://evil.example/a.zip", "size": 1, "sha256": "{SHA_A}" }},
                "launch": {{ "executable": "a.exe" }} }} ] }}"#
        );
        let m = parse_manifest(json.as_bytes()).unwrap();
        assert!(m.builds[0].archive.is_none());
        assert!(m.builds[0].files[0].url.is_none());
    }

    #[test]
    fn version_check() {
        let m = parse_manifest(manifest(&ok_files(), "Salzwind.exe").as_bytes()).unwrap();
        assert!(m.check_version("0.4.0").is_ok());
        assert_eq!(
            m.check_version("0.4.1").unwrap_err().code,
            "version_mismatch"
        );
        let mut v = m.clone();
        v.version = Some("v0.4.1".into());
        assert!(v.check_version("0.4.1").is_ok());
        v.version = None;
        assert!(v.check_version("9.9.9").is_ok());
    }

    #[test]
    fn candidates() {
        assert_eq!(asset_name_candidates("Salzwind.pck"), vec!["Salzwind.pck"]);
        assert_eq!(
            asset_name_candidates("patches/hotfix1.pck"),
            vec![
                "patches/hotfix1.pck",
                "patches.hotfix1.pck",
                "patches_hotfix1.pck",
                "hotfix1.pck"
            ]
        );
    }

    #[test]
    fn matches_assets() {
        let f = entry("patches/hotfix1.pck", 20, SHA_B);
        // exakter Name (z. B. von anderen Hostern) – sonst Punkt, Unterstrich, Basisname
        for name in [
            "patches/hotfix1.pck",
            "patches.hotfix1.pck",
            "patches_hotfix1.pck",
            "hotfix1.pck",
            "Patches.Hotfix1.PCK",
        ] {
            let assets = vec![asset(1, "Salzwind.exe", 10, None), asset(2, name, 20, None)];
            assert_eq!(
                match_asset(&f, &assets),
                AssetMatch::Found(&assets[1]),
                "{name}"
            );
        }
        // fehlt
        let assets = vec![asset(1, "Salzwind.exe", 10, None)];
        assert_eq!(match_asset(&f, &assets), AssetMatch::Missing);
        // falsche Größe
        let assets = vec![asset(2, "hotfix1.pck", 21, None)];
        assert_eq!(match_asset(&f, &assets), AssetMatch::Mismatch(&assets[0]));
        // falscher Digest
        let assets = vec![asset(2, "hotfix1.pck", 20, Some(SHA_A))];
        assert_eq!(match_asset(&f, &assets), AssetMatch::Mismatch(&assets[0]));
    }

    #[test]
    fn ambiguous_names_resolved_by_digest_and_size() {
        // `hotfix1.pck` im Wurzelordner und in `patches/` – beide als Basisname-Kandidat
        let f = entry("patches/hotfix1.pck", 20, SHA_B);
        let assets = vec![
            asset(1, "hotfix1.pck", 99, Some(SHA_A)),
            asset(2, "patches.hotfix1.pck", 20, Some(SHA_B)),
        ];
        assert_eq!(match_asset(&f, &assets), AssetMatch::Found(&assets[1]));
        // spezifischerer Name gewinnt vor dem Basisnamen, wenn beide passen könnten
        let assets = vec![
            asset(1, "hotfix1.pck", 20, None),
            asset(2, "patches_hotfix1.pck", 20, None),
        ];
        assert_eq!(match_asset(&f, &assets), AssetMatch::Found(&assets[1]));
        // Digest entscheidet über die Reihenfolge der Namen
        let assets = vec![
            asset(1, "patches.hotfix1.pck", 20, Some(SHA_A)),
            asset(2, "hotfix1.pck", 20, Some(SHA_B)),
        ];
        assert_eq!(match_asset(&f, &assets), AssetMatch::Found(&assets[1]));
        // Größe entscheidet ohne Digest
        let assets = vec![
            asset(1, "patches.hotfix1.pck", 19, None),
            asset(2, "hotfix1.pck", 20, None),
        ];
        assert_eq!(match_asset(&f, &assets), AssetMatch::Found(&assets[1]));
    }

    #[test]
    fn manifest_asset_lookup() {
        let assets = vec![
            asset(1, "Salzwind-windows.zip", 10, None),
            asset(2, "Manifest.JSON", 10, None),
        ];
        assert_eq!(find_manifest_asset(&assets).map(|a| a.id), Some(2));
        assert!(find_manifest_asset(&assets[..1]).is_none());
    }

    #[test]
    fn plan_errors_are_german_and_specific() {
        let files = vec![
            entry("Salzwind.exe", 10, SHA_A),
            entry("patches/x.pck", 20, SHA_B),
        ];
        let a = asset(1, "Salzwind.exe", 11, None);
        let e = plan_error(&files, &[FilePlan::Stored, FilePlan::Missing]).unwrap();
        assert_eq!(e.code, "asset_missing");
        assert!(e.message.contains("patches.x.pck"), "{}", e.message);
        let e = plan_error(&files, &[FilePlan::Mismatch(&a), FilePlan::Stored]).unwrap();
        assert_eq!(e.code, "asset_mismatch");
        assert!(e.message.contains("11 Bytes"), "{}", e.message);
        assert!(plan_error(&files, &[FilePlan::Stored, FilePlan::Download(&a)]).is_none());
    }
}
