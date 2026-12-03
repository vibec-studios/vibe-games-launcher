//! Sichere relative Pfade.
//!
//! Dateipfade aus Manifesten (Dateilisten, Startbefehl, Arbeitsverzeichnis, Archiv-Einträge)
//! kommen aus dem Netz und dürfen **nie** aus dem Installationsordner herausführen. Regeln:
//!
//! * `/` als Trenner, kein `\`, keine NUL-/Steuerzeichen, max. 512 Bytes, max. 32 Ebenen
//! * nicht absolut, kein Laufwerksbuchstabe (`C:`), keine UNC-Pfade
//! * keine leeren Segmente, kein `.` oder `..`
//! * keine Segmente mit `:` (NTFS-Streams) und keine, die auf `.` oder Leerzeichen enden
//! * keine reservierten Windows-Gerätenamen (`CON`, `NUL`, `COM1`, … – auch mit Endung)

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PathError {
    #[error("leerer Pfad")]
    Empty,
    #[error("Pfad zu lang")]
    TooLong,
    #[error("Pfad ist absolut")]
    Absolute,
    #[error("ungültiges Zeichen im Pfad")]
    InvalidChar,
    #[error("ungültiges Pfadsegment `{0}`")]
    InvalidSegment(String),
    #[error("reservierter Gerätename `{0}`")]
    Reserved(String),
}

const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9", "CONIN$",
    "CONOUT$",
];

/// Prüft einen relativen Pfad und gibt seine Segmente zurück.
pub fn safe_relative_path(path: &str) -> Result<Vec<&str>, PathError> {
    if path.is_empty() {
        return Err(PathError::Empty);
    }
    if path.len() > 512 {
        return Err(PathError::TooLong);
    }
    if path.chars().any(|c| c == '\\' || c.is_control()) {
        return Err(PathError::InvalidChar);
    }
    if path.starts_with('/') {
        return Err(PathError::Absolute);
    }
    let segments: Vec<&str> = path.split('/').collect();
    if segments.len() > 32 {
        return Err(PathError::TooLong);
    }
    for seg in &segments {
        if seg.is_empty() || *seg == "." || *seg == ".." {
            return Err(PathError::InvalidSegment((*seg).to_string()));
        }
        if seg.contains(':') {
            // Laufwerksbuchstaben (`C:`) und NTFS-Alternate-Data-Streams
            return Err(PathError::Absolute);
        }
        if seg
            .chars()
            .any(|c| matches!(c, '<' | '>' | '"' | '|' | '?' | '*'))
        {
            return Err(PathError::InvalidChar);
        }
        if seg.ends_with('.') || seg.ends_with(' ') {
            return Err(PathError::InvalidSegment((*seg).to_string()));
        }
        let stem = seg.split('.').next().unwrap_or(seg).trim_end();
        if RESERVED.iter().any(|r| r.eq_ignore_ascii_case(stem)) {
            return Err(PathError::Reserved((*seg).to_string()));
        }
    }
    Ok(segments)
}

/// Hängt einen geprüften relativen Pfad an `base` an.
pub fn join_safe(base: &Path, path: &str) -> Result<PathBuf, PathError> {
    let mut out = base.to_path_buf();
    for seg in safe_relative_path(path)? {
        out.push(seg);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_normal_paths() {
        assert_eq!(
            safe_relative_path("Salzwind.exe").unwrap(),
            vec!["Salzwind.exe"]
        );
        assert_eq!(safe_relative_path("data/levels/a b.pck").unwrap().len(), 3);
        assert!(safe_relative_path(".hidden/config").is_ok());
        assert!(safe_relative_path("console.log").is_ok());
        assert!(safe_relative_path("connect/file").is_ok());
    }

    #[test]
    fn rejects_traversal_and_absolute() {
        for bad in [
            "",
            "/etc/passwd",
            "../x",
            "a/../../x",
            "a/./b",
            "a//b",
            "a/",
            "C:/Windows",
            "C:x",
            "\\\\server\\share",
            "a\\b",
            "file.txt:stream",
            "nul",
            "NUL.txt",
            "dir/COM1.log",
            "a/b.",
            "a/b ",
            "a\0b",
            "a/*",
            "a?",
        ] {
            assert!(
                safe_relative_path(bad).is_err(),
                "{bad:?} sollte abgelehnt werden"
            );
        }
        assert!(safe_relative_path(&"a/".repeat(40)).is_err());
    }

    #[test]
    fn join_stays_inside_base() {
        let base = Path::new("/games/salzwind");
        assert_eq!(
            join_safe(base, "a/b.txt").unwrap(),
            base.join("a").join("b.txt")
        );
        assert!(join_safe(base, "../escape").is_err());
    }
}
