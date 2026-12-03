//! Sicheres Entpacken von ZIP-Archiven (Archiv-Builds).
//!
//! Jeder Eintrag wird wie ein `files[].path` geprüft ([`safe_relative_path`]); ein einziger unsicherer
//! Eintrag (`../`, absolute Pfade, Laufwerksbuchstaben, `\`, reservierte Namen …) lässt die ganze
//! Installation scheitern. Symbolische Links werden abgelehnt, die entpackte Gesamtgröße ist begrenzt
//! (Schutz vor „ZIP-Bomben“).

use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::Path;

use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;
use vibe_source_protocol::{join_safe, safe_relative_path};

use crate::error::{Error, Result};
use crate::install::db::ManagedFile;

fn unsafe_entry(name: &str, why: impl std::fmt::Display) -> Error {
    Error::new(
        "unsafe_archive",
        format!("Das Archiv enthält einen unsicheren Pfad `{name}`: {why}"),
    )
}

/// Entpackt `archive` nach `out` (muss leer sein/fehlen). Gibt die entpackten Dateien (relativ, mit
/// SHA-256) zurück.
pub fn extract_zip(
    archive: &Path,
    out: &Path,
    strip_prefix: Option<&str>,
    max_total: u64,
    cancel: &CancellationToken,
    mut on_bytes: impl FnMut(u64),
) -> Result<Vec<ManagedFile>> {
    let file = std::fs::File::open(archive)?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|e| {
        Error::new(
            "bad_archive",
            format!("Archiv kann nicht gelesen werden: {e}"),
        )
    })?;
    let prefix = strip_prefix
        .map(|p| p.trim_matches('/').to_string())
        .filter(|p| !p.is_empty());

    // 1. Alle Einträge prüfen, bevor irgendetwas geschrieben wird.
    let mut plan: Vec<(usize, String, bool)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for i in 0..zip.len() {
        let entry = zip
            .by_index_raw(i)
            .map_err(|e| Error::new("bad_archive", format!("Archiv beschädigt: {e}")))?;
        let raw = entry
            .name()
            .map_err(|e| Error::new("bad_archive", format!("Ungültiger Name im Archiv: {e}")))?
            .to_string();
        if raw.contains('\\') {
            return Err(unsafe_entry(&raw, "`\\` ist nicht erlaubt"));
        }
        let trimmed = raw.trim_end_matches('/');
        if trimmed.is_empty() {
            return Err(unsafe_entry(&raw, "leerer oder absoluter Pfad"));
        }
        safe_relative_path(trimmed).map_err(|e| unsafe_entry(&raw, e))?;
        if entry.is_symlink() {
            return Err(unsafe_entry(&raw, "symbolische Links sind nicht erlaubt"));
        }
        if entry.encrypted() {
            return Err(Error::new(
                "bad_archive",
                "Verschlüsselte Archive werden nicht unterstützt",
            ));
        }
        let rel = match &prefix {
            Some(p) => {
                if trimmed == p {
                    continue;
                }
                match trimmed
                    .strip_prefix(p.as_str())
                    .and_then(|r| r.strip_prefix('/'))
                {
                    Some(r) => r.to_string(),
                    None => continue, // außerhalb des Präfixes → wird nicht installiert
                }
            }
            None => trimmed.to_string(),
        };
        if entry.is_dir() || raw.ends_with('/') {
            continue;
        }
        if !seen.insert(rel.to_lowercase()) {
            return Err(unsafe_entry(&raw, "doppelter Eintrag"));
        }
        let exec = entry.unix_mode().is_some_and(|m| m & 0o111 != 0);
        plan.push((i, rel, exec));
    }

    // 2. Entpacken mit Größenlimit und Prüfsummen.
    std::fs::create_dir_all(out)?;
    let mut total: u64 = 0;
    let mut files = Vec::with_capacity(plan.len());
    let mut buf = vec![0u8; 1 << 20];
    for (i, rel, exec) in plan {
        if cancel.is_cancelled() {
            return Err(Error::Interrupted);
        }
        let mut entry = zip
            .by_index(i)
            .map_err(|e| Error::new("bad_archive", format!("Archiv beschädigt: {e}")))?;
        let target = join_safe(out, &rel)?;
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut w = std::io::BufWriter::new(std::fs::File::create(&target)?);
        let mut hasher = Sha256::new();
        let mut size: u64 = 0;
        loop {
            let n = entry
                .read(&mut buf)
                .map_err(|e| Error::new("bad_archive", format!("Archiv beschädigt: {e}")))?;
            if n == 0 {
                break;
            }
            size += n as u64;
            total += n as u64;
            if total > max_total {
                return Err(Error::new(
                    "bad_archive",
                    "Das Archiv ist entpackt größer als angegeben",
                ));
            }
            hasher.update(&buf[..n]);
            w.write_all(&buf[..n])?;
            on_bytes(n as u64);
            if cancel.is_cancelled() {
                return Err(Error::Interrupted);
            }
        }
        w.flush()?;
        files.push(ManagedFile {
            path: rel,
            size,
            sha256: hex::encode(hasher.finalize()),
            executable: exec,
        });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}
