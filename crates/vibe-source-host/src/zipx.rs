//! ZIP → Build: sicheres, streamendes Entpacken in den Blob-Speicher.
//!
//! * Jeder Eintrag wird mit [`vibe_source_protocol::safe_relative_path`] geprüft (Pfad-Traversal,
//!   absolute Pfade, reservierte Namen …); Backslashes aus Windows-ZIPs werden zu `/`.
//! * Symlinks werden abgelehnt.
//! * Zip-Bomb-Schutz: maximale Anzahl Einträge, maximale entpackte Gesamtgröße (deklariert **und**
//!   tatsächlich gezählt) und maximales Kompressionsverhältnis.
//! * Ein gemeinsamer Wurzelordner (`Salzwind/…`) wird abgeschnitten.

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use vibe_source_protocol::safe_relative_path;

use crate::config::ZipLimits;

/// Eine entpackte Datei (Pfad noch vor dem Abschneiden des Wurzelordners).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedEntry {
    pub path: String,
    pub size: u64,
    pub sha256: String,
    pub executable: bool,
}

/// Fehler beim Entpacken (Meldung für Menschen).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ZipError(pub String);

fn err(msg: impl Into<String>) -> ZipError {
    ZipError(msg.into())
}

struct Planned {
    index: usize,
    path: String,
    size: u64,
    executable: bool,
}

/// Prüft das Archiv (ohne zu entpacken) und liefert die geplanten Dateien.
fn plan<R: Read + std::io::Seek>(
    zip: &mut zip::ZipArchive<R>,
    archive_size: u64,
    limits: &ZipLimits,
) -> Result<Vec<Planned>, ZipError> {
    if zip.len() > limits.max_entries {
        return Err(err(format!(
            "Zu viele Einträge im ZIP ({} > {})",
            zip.len(),
            limits.max_entries
        )));
    }
    let mut planned = Vec::new();
    let mut seen = HashSet::new();
    let mut total: u64 = 0;
    for i in 0..zip.len() {
        let f = zip
            .by_index_raw(i)
            .map_err(|e| err(format!("ZIP beschädigt: {e}")))?;
        let name = f.name().replace('\\', "/");
        if f.is_dir() || name.ends_with('/') {
            continue;
        }
        if let Some(mode) = f.unix_mode() {
            if mode & 0o170000 == 0o120000 {
                return Err(err(format!("Symlinks sind nicht erlaubt: {name}")));
            }
        }
        if let Err(e) = safe_relative_path(&name) {
            return Err(err(format!("Unsicherer Pfad im ZIP `{name}`: {e}")));
        }
        if !seen.insert(name.to_lowercase()) {
            return Err(err(format!(
                "Pfad doppelt im ZIP (ohne Groß-/Kleinschreibung): {name}"
            )));
        }
        total = total.saturating_add(f.size());
        if total > limits.max_total_bytes {
            return Err(err(format!(
                "Entpackte Größe überschreitet das Limit von {} MB",
                limits.max_total_bytes >> 20
            )));
        }
        let executable = f.unix_mode().is_some_and(|m| m & 0o111 != 0);
        planned.push(Planned {
            index: i,
            path: name,
            size: f.size(),
            executable,
        });
    }
    if planned.is_empty() {
        return Err(err("Das ZIP enthält keine Dateien"));
    }
    if total >= limits.ratio_min_bytes && total / archive_size.max(1) > limits.max_ratio {
        return Err(err(format!(
            "Verdächtiges Kompressionsverhältnis ({}:1) – mögliche Zip-Bombe",
            total / archive_size.max(1)
        )));
    }
    Ok(planned)
}

/// Entpackt `archive` Datei für Datei nach `work_dir`, hasht jede Datei und übergibt sie an `store`
/// (`sha256`, temporärer Pfad, Größe). `progress(done, total)` meldet entpackte Bytes.
pub fn extract_zip(
    archive: &Path,
    work_dir: &Path,
    limits: &ZipLimits,
    mut store: impl FnMut(&str, &Path, u64) -> Result<(), String>,
    mut progress: impl FnMut(u64, u64),
) -> Result<Vec<ExtractedEntry>, ZipError> {
    let file = File::open(archive).map_err(|e| err(format!("Archiv nicht lesbar: {e}")))?;
    let archive_size = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file))
        .map_err(|e| err(format!("Kein gültiges ZIP: {e}")))?;
    let planned = plan(&mut zip, archive_size, limits)?;
    let total: u64 = planned.iter().map(|p| p.size).sum();
    std::fs::create_dir_all(work_dir).map_err(|e| err(e.to_string()))?;

    let mut done: u64 = 0;
    let mut out = Vec::with_capacity(planned.len());
    let mut buf = vec![0u8; 1 << 20];
    for p in planned {
        let mut entry = zip
            .by_index(p.index)
            .map_err(|e| err(format!("ZIP-Eintrag `{}`: {e}", p.path)))?;
        let tmp: PathBuf = work_dir.join(format!("entry-{}", p.index));
        let mut w = BufWriter::new(File::create(&tmp).map_err(|e| err(e.to_string()))?);
        let mut hasher = Sha256::new();
        let mut written: u64 = 0;
        loop {
            let n = entry
                .read(&mut buf)
                .map_err(|e| err(format!("ZIP-Eintrag `{}` beschädigt: {e}", p.path)))?;
            if n == 0 {
                break;
            }
            written += n as u64;
            // Deklarierte Größe darf nicht überschritten werden (lügende Header)
            if written > p.size || done + written > limits.max_total_bytes {
                drop(w);
                let _ = std::fs::remove_file(&tmp);
                return Err(err(format!(
                    "ZIP-Eintrag `{}` ist größer als angegeben – mögliche Zip-Bombe",
                    p.path
                )));
            }
            hasher.update(&buf[..n]);
            w.write_all(&buf[..n]).map_err(|e| err(e.to_string()))?;
            if written % (8 << 20) < n as u64 {
                progress(done + written, total);
            }
        }
        w.flush().map_err(|e| err(e.to_string()))?;
        drop(w);
        drop(entry);
        if written != p.size {
            let _ = std::fs::remove_file(&tmp);
            return Err(err(format!("ZIP-Eintrag `{}` ist unvollständig", p.path)));
        }
        let sha = hex::encode(hasher.finalize());
        store(&sha, &tmp, written)
            .map_err(|e| err(format!("Speichern von `{}` fehlgeschlagen: {e}", p.path)))?;
        done += written;
        progress(done, total);
        out.push(ExtractedEntry {
            path: p.path,
            size: written,
            sha256: sha,
            executable: p.executable,
        });
    }
    Ok(out)
}

/// Schneidet gemeinsame Wurzelordner ab (`Salzwind/a.exe`, `Salzwind/b.pck` → `a.exe`, `b.pck`).
/// Liefert das abgeschnittene Präfix (ohne abschließenden `/`).
pub fn strip_common_root(entries: &mut [ExtractedEntry]) -> Option<String> {
    let mut stripped: Vec<String> = Vec::new();
    while let Some(first) = entries
        .first()
        .and_then(|e| e.path.split_once('/'))
        .map(|(h, _)| h.to_string())
    {
        let all = entries.iter().all(|e| {
            e.path
                .split_once('/')
                .is_some_and(|(head, _)| head == first)
        });
        if !all {
            break;
        }
        for e in entries.iter_mut() {
            e.path = e
                .path
                .split_once('/')
                .map(|(_, rest)| rest.to_string())
                .unwrap_or_default();
        }
        stripped.push(first);
    }
    (!stripped.is_empty()).then(|| stripped.join("/"))
}

/// Teil-Update: schneidet so viele Wurzelordner ab, bis mindestens eine Datei zu `base` passt. Passt
/// nichts, bleiben die Pfade, wie sie sind.
pub fn strip_to_match(entries: &mut [ExtractedEntry], base: &[ExtractedEntry]) {
    let known: HashSet<String> = base.iter().map(|e| e.path.to_lowercase()).collect();
    let mut paths: Vec<String> = entries.iter().map(|e| e.path.clone()).collect();
    loop {
        if paths.iter().any(|p| known.contains(&p.to_lowercase())) {
            for (e, p) in entries.iter_mut().zip(paths) {
                e.path = p;
            }
            return;
        }
        let Some(root) = paths
            .first()
            .and_then(|p| p.split_once('/'))
            .map(|(r, _)| format!("{r}/"))
        else {
            return;
        };
        let next: Option<Vec<String>> = paths
            .iter()
            .map(|p| p.strip_prefix(&root).map(str::to_string))
            .collect();
        match next {
            Some(n) => paths = n,
            None => return,
        }
    }
}

/// Sieht der Pfad nach einem Programm aus (Linux/macOS, wenn kein Ausführbar-Bit bekannt ist)?
pub fn looks_executable(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    match name.rsplit_once('.') {
        None => true,
        Some((_, ext)) => matches!(
            ext,
            "x86_64" | "x86_32" | "arm64" | "aarch64" | "sh" | "appimage" | "command" | "run"
        ),
    }
}

fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase()
}

const HELPER_HINTS: &[&str] = &[
    "crash", "unins", "redist", "vcredist", "setup", "install", "update", "helper", "dxsetup",
];

fn is_helper(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    HELPER_HINTS.iter().any(|h| n.contains(h))
}

/// Schlägt die Startdatei vor (z. B. die einzige `.exe` im Wurzelordner eines Windows-Builds).
/// `hints`: Namen, die bei mehreren Kandidaten bevorzugt werden (Spiel-ID, Titel, Archivname).
pub fn suggest_launch(platform: &str, files: &[ExtractedEntry], hints: &[&str]) -> Option<String> {
    let depth = |p: &str| p.matches('/').count();
    let stem = |p: &str| {
        let name = p.rsplit('/').next().unwrap_or(p);
        name.rsplit_once('.')
            .map(|(s, _)| s.to_string())
            .unwrap_or_else(|| name.to_string())
    };
    let pick = |mut cands: Vec<&ExtractedEntry>| -> Option<String> {
        cands.retain(|f| !is_helper(&stem(&f.path)));
        if cands.is_empty() {
            return None;
        }
        cands.sort_by_key(|f| depth(&f.path));
        let min_depth = depth(&cands[0].path);
        cands.retain(|f| depth(&f.path) == min_depth);
        if cands.len() == 1 {
            return Some(cands[0].path.clone());
        }
        let hints: Vec<String> = hints
            .iter()
            .map(|h| norm(h))
            .filter(|h| !h.is_empty())
            .collect();
        for h in &hints {
            if let Some(f) = cands.iter().find(|f| norm(&stem(&f.path)) == *h) {
                return Some(f.path.clone());
            }
        }
        for h in &hints {
            if let Some(f) = cands.iter().find(|f| {
                let s = norm(&stem(&f.path));
                !s.is_empty() && (h.contains(&s) || s.contains(h.as_str()))
            }) {
                return Some(f.path.clone());
            }
        }
        cands.iter().max_by_key(|f| f.size).map(|f| f.path.clone())
    };
    let lower = |f: &ExtractedEntry| f.path.to_ascii_lowercase();
    if platform.starts_with("windows-") {
        return pick(
            files
                .iter()
                .filter(|f| lower(f).ends_with(".exe") && depth(&f.path) <= 1)
                .collect(),
        );
    }
    if platform.starts_with("macos-") {
        let app: Vec<&ExtractedEntry> = files
            .iter()
            .filter(|f| {
                let parts: Vec<&str> = f.path.split('/').collect();
                parts.len() == 4
                    && parts[0].ends_with(".app")
                    && parts[1] == "Contents"
                    && parts[2] == "MacOS"
            })
            .collect();
        if !app.is_empty() {
            return pick(app);
        }
        return pick(
            files
                .iter()
                .filter(|f| f.executable && depth(&f.path) == 0)
                .collect(),
        );
    }
    if platform.starts_with("linux-") {
        let c: Vec<&ExtractedEntry> = files
            .iter()
            .filter(|f| {
                let l = lower(f);
                depth(&f.path) == 0
                    && (f.executable
                        || l.ends_with(".x86_64")
                        || l.ends_with(".arm64")
                        || l.ends_with(".appimage")
                        || l.ends_with(".sh"))
            })
            .collect();
        return pick(c);
    }
    // any: Java/Skripte
    pick(
        files
            .iter()
            .filter(|f| depth(&f.path) == 0 && (lower(f).ends_with(".jar") || f.executable))
            .collect(),
    )
}

/// Macht aus einem beliebigen Dateinamen einen gültigen relativen Pfad (ein Segment).
pub fn sanitize_filename(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let mut s: String = base
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, ':' | '<' | '>' | '"' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    while s.ends_with('.') || s.ends_with(' ') {
        s.pop();
    }
    if s.is_empty() || s == "." || s == ".." {
        s = "download.bin".into();
    }
    if safe_relative_path(&s).is_err() {
        s = format!("_{s}");
    }
    if safe_relative_path(&s).is_err() {
        s = "download.bin".into();
    }
    s
}

/// Ist die Datei ein ZIP (Magic-Bytes)?
pub fn looks_like_zip(path: &Path) -> bool {
    let mut b = [0u8; 4];
    File::open(path)
        .and_then(|mut f| f.read_exact(&mut b))
        .is_ok()
        && (b == *b"PK\x03\x04" || b == *b"PK\x05\x06")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(path: &str, size: u64, exec: bool) -> ExtractedEntry {
        ExtractedEntry {
            path: path.into(),
            size,
            sha256: "0".repeat(64),
            executable: exec,
        }
    }

    #[test]
    fn strips_root() {
        let mut v = vec![
            e("Salzwind/Salzwind.exe", 1, false),
            e("Salzwind/data/x.pck", 1, false),
        ];
        assert_eq!(strip_common_root(&mut v).as_deref(), Some("Salzwind"));
        assert_eq!(v[0].path, "Salzwind.exe");
        let mut v = vec![e("a/b/c.exe", 1, false), e("a/b/d/e", 1, false)];
        assert_eq!(strip_common_root(&mut v).as_deref(), Some("a/b"));
        let mut v = vec![e("x.exe", 1, false), e("data/y", 1, false)];
        assert_eq!(strip_common_root(&mut v), None);
        // Einzelne Datei in einem Ordner: Ordner wird entfernt, Datei bleibt
        let mut v = vec![e("dir/only.exe", 1, false)];
        assert_eq!(strip_common_root(&mut v).as_deref(), Some("dir"));
        assert_eq!(v[0].path, "only.exe");
    }

    #[test]
    fn strips_to_match_base() {
        let base = [e("Spiel.exe", 1, false), e("data/a.pck", 1, false)];
        let run = |paths: &[&str]| {
            let mut v: Vec<_> = paths.iter().map(|p| e(p, 1, false)).collect();
            strip_to_match(&mut v, &base);
            v.into_iter().map(|x| x.path).collect::<Vec<_>>()
        };
        assert_eq!(run(&["data/a.pck"]), ["data/a.pck"]);
        assert_eq!(run(&["Spiel/data/A.pck"]), ["data/A.pck"]);
        assert_eq!(run(&["x/spiel.exe", "x/neu.txt"]), ["spiel.exe", "neu.txt"]);
        assert_eq!(run(&["mods/neu.pck"]), ["mods/neu.pck"]);
    }

    #[test]
    fn launch_suggestions() {
        let files = vec![
            e("Salzwind.exe", 100, false),
            e("UnityCrashHandler64.exe", 5, false),
            e("data/tool.exe", 5, false),
            e("Salzwind.pck", 1000, false),
        ];
        assert_eq!(
            suggest_launch("windows-x86_64", &files, &["salzwind"]).as_deref(),
            Some("Salzwind.exe")
        );
        let two = vec![e("Editor.exe", 500, false), e("Game.exe", 100, false)];
        assert_eq!(
            suggest_launch("windows-x86_64", &two, &["game"]).as_deref(),
            Some("Game.exe")
        );
        let linux = vec![e("game.x86_64", 10, false), e("game.pck", 10, false)];
        assert_eq!(
            suggest_launch("linux-x86_64", &linux, &[]).as_deref(),
            Some("game.x86_64")
        );
        let mac = vec![
            e("Game.app/Contents/MacOS/Game", 10, true),
            e("Game.app/Contents/Info.plist", 1, false),
        ];
        assert_eq!(
            suggest_launch("macos-universal", &mac, &[]).as_deref(),
            Some("Game.app/Contents/MacOS/Game")
        );
        assert_eq!(
            suggest_launch("windows-x86_64", &[e("readme.txt", 1, false)], &[]),
            None
        );
    }

    #[test]
    fn sanitizes_names() {
        assert_eq!(sanitize_filename("Salzwind.exe"), "Salzwind.exe");
        assert_eq!(sanitize_filename("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_filename("C:\\x\\a:b?.exe"), "a_b_.exe");
        assert_eq!(sanitize_filename("CON.txt"), "_CON.txt");
        assert_eq!(sanitize_filename(".."), "download.bin");
        assert_eq!(sanitize_filename("name. "), "name");
    }
}
