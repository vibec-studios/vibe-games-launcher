//! Plausibilitätsprüfung von `source.json` und Manifesten. Server prüfen vor dem Ausliefern,
//! der Launcher vor dem Installieren (ein ungültiger Build wird nicht installiert).

use std::collections::HashSet;

use crate::catalog::{Build, GameManifest, SourceIndex};
use crate::paths::safe_relative_path;
use crate::platform::is_known_platform;

/// Ein einzelner Befund mit JSON-Pfad, z. B. `versions[0].builds[1].files[3].sha256`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationIssue {
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{} Fehler: {}", issues.len(), issues.iter().map(|i| format!("{}: {}", i.path, i.message)).collect::<Vec<_>>().join("; "))]
pub struct ValidationError {
    pub issues: Vec<ValidationIssue>,
}

struct Collector(Vec<ValidationIssue>);

impl Collector {
    fn push(&mut self, path: impl Into<String>, message: impl Into<String>) {
        self.0.push(ValidationIssue {
            path: path.into(),
            message: message.into(),
        });
    }
    fn finish(self) -> Result<(), ValidationError> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(ValidationError { issues: self.0 })
        }
    }
}

/// Gültige ID: `[a-z0-9][a-z0-9._-]{0,63}`.
pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'))
}

/// Gültige Versionskennung: 1–64 Zeichen `[A-Za-z0-9._+-]`, beginnt mit Buchstabe/Ziffer.
pub fn is_valid_version(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 64
        && v.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'))
}

/// 64 Hex-Zeichen, klein.
pub fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl SourceIndex {
    pub fn validate(&self) -> Result<(), ValidationError> {
        let mut c = Collector(Vec::new());
        if self.protocol == 0 {
            c.push("protocol", "muss ≥ 1 sein");
        }
        if !is_valid_id(&self.id) {
            c.push("id", "ungültige ID");
        }
        if self.name.trim().is_empty() {
            c.push("name", "fehlt");
        }
        let mut seen = HashSet::new();
        for (i, g) in self.games.iter().enumerate() {
            if !is_valid_id(&g.id) {
                c.push(format!("games[{i}].id"), "ungültige ID");
            }
            if !seen.insert(g.id.as_str()) {
                c.push(format!("games[{i}].id"), "doppelt");
            }
            if g.title.trim().is_empty() {
                c.push(format!("games[{i}].title"), "fehlt");
            }
            if g.manifest.trim().is_empty() {
                c.push(format!("games[{i}].manifest"), "fehlt");
            }
        }
        c.finish()
    }
}

impl GameManifest {
    pub fn validate(&self) -> Result<(), ValidationError> {
        let mut c = Collector(Vec::new());
        if self.protocol == 0 {
            c.push("protocol", "muss ≥ 1 sein");
        }
        if !is_valid_id(&self.id) {
            c.push("id", "ungültige ID");
        }
        if self.title.trim().is_empty() {
            c.push("title", "fehlt");
        }
        let mut versions = HashSet::new();
        for (vi, v) in self.versions.iter().enumerate() {
            let vp = format!("versions[{vi}]");
            if !is_valid_version(&v.version) {
                c.push(format!("{vp}.version"), "ungültige Versionskennung");
            }
            if !versions.insert(v.version.as_str()) {
                c.push(format!("{vp}.version"), "doppelt");
            }
            let mut platforms = HashSet::new();
            for (bi, b) in v.builds.iter().enumerate() {
                let bp = format!("{vp}.builds[{bi}]");
                if !platforms.insert(b.platform.as_str()) {
                    c.push(format!("{bp}.platform"), "doppelt in dieser Version");
                }
                validate_build(&mut c, &bp, b);
            }
        }
        if let Some(latest) = &self.latest {
            if !versions.contains(latest.as_str()) {
                c.push("latest", "Version existiert nicht in `versions`");
            }
        }
        c.finish()
    }
}

impl Build {
    pub fn validate(&self) -> Result<(), ValidationError> {
        let mut c = Collector(Vec::new());
        validate_build(&mut c, "build", self);
        c.finish()
    }
}

fn validate_build(c: &mut Collector, bp: &str, b: &Build) {
    if !is_known_platform(&b.platform) {
        c.push(
            format!("{bp}.platform"),
            format!("unbekannte Plattform `{}`", b.platform),
        );
    }
    if b.files.is_empty() && b.archive.is_none() {
        c.push(bp.to_string(), "weder `files` noch `archive`");
    }
    let mut paths: HashSet<String> = HashSet::new();
    let mut total: u64 = 0;
    for (fi, f) in b.files.iter().enumerate() {
        let fp = format!("{bp}.files[{fi}]");
        if let Err(e) = safe_relative_path(&f.path) {
            c.push(format!("{fp}.path"), e.to_string());
        }
        // Windows/macOS: Groß-/Kleinschreibung egal → Kollisionen vermeiden
        if !paths.insert(f.path.to_lowercase()) {
            c.push(format!("{fp}.path"), "doppelt (ohne Groß-/Kleinschreibung)");
        }
        if !is_sha256_hex(&f.sha256) {
            c.push(
                format!("{fp}.sha256"),
                "kein SHA-256 (64 Hex-Zeichen klein)",
            );
        }
        total = total.saturating_add(f.size);
    }
    // Kein Datei-Pfad darf gleichzeitig Ordner eines anderen sein (`a` und `a/b`)
    for p in &paths {
        let mut prefix = String::new();
        for seg in p.split('/').collect::<Vec<_>>().iter().rev().skip(1).rev() {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(seg);
            if paths.contains(&prefix) {
                c.push(
                    format!("{bp}.files"),
                    format!("`{prefix}` ist Datei und Ordner zugleich"),
                );
            }
        }
    }
    if !b.files.is_empty() && total != b.size {
        c.push(
            format!("{bp}.size"),
            format!("Summe der Dateien ist {total}, angegeben {}", b.size),
        );
    }
    if let Some(a) = &b.archive {
        if !is_sha256_hex(&a.sha256) {
            c.push(
                format!("{bp}.archive.sha256"),
                "kein SHA-256 (64 Hex-Zeichen klein)",
            );
        }
        if a.url.trim().is_empty() {
            c.push(format!("{bp}.archive.url"), "fehlt");
        }
        if let Some(prefix) = &a.strip_prefix {
            let p = prefix.trim_end_matches('/');
            if !p.is_empty() {
                if let Err(e) = safe_relative_path(p) {
                    c.push(format!("{bp}.archive.stripPrefix"), e.to_string());
                }
            }
        }
    }
    match safe_relative_path(&b.launch.executable) {
        Err(e) => c.push(format!("{bp}.launch.executable"), e.to_string()),
        Ok(_) => {
            if !b.files.is_empty() && !paths.contains(&b.launch.executable.to_lowercase()) {
                c.push(
                    format!("{bp}.launch.executable"),
                    "nicht in `files` enthalten",
                );
            }
        }
    }
    if let Some(wd) = &b.launch.working_dir {
        if !wd.is_empty() && wd != "." {
            if let Err(e) = safe_relative_path(wd) {
                c.push(format!("{bp}.launch.workingDir"), e.to_string());
            }
        }
    }
    for k in b.launch.env.keys() {
        if k.is_empty() || k.contains('=') || k.contains('\0') {
            c.push(
                format!("{bp}.launch.env"),
                format!("ungültiger Variablenname `{k}`"),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::*;

    fn sha(c: char) -> String {
        std::iter::repeat_n(c, 64).collect()
    }

    fn build() -> Build {
        Build {
            platform: "windows-x86_64".into(),
            size: 30,
            files: vec![
                FileEntry {
                    path: "Salzwind.exe".into(),
                    size: 10,
                    sha256: sha('a'),
                    url: None,
                    executable: false,
                },
                FileEntry {
                    path: "data/Salzwind.pck".into(),
                    size: 20,
                    sha256: sha('b'),
                    url: None,
                    executable: false,
                },
            ],
            archive: None,
            launch: LaunchConfig {
                executable: "Salzwind.exe".into(),
                ..Default::default()
            },
        }
    }

    fn manifest() -> GameManifest {
        serde_json::from_value(serde_json::json!({
            "protocol": 1, "id": "salzwind", "title": "Salzwind", "latest": "0.3.0",
            "versions": [{ "version": "0.3.0", "builds": [serde_json::to_value(build()).unwrap()] }]
        }))
        .unwrap()
    }

    #[test]
    fn valid_manifest_passes() {
        manifest().validate().unwrap();
    }

    #[test]
    fn catches_problems() {
        let mut m = manifest();
        m.latest = Some("9.9.9".into());
        let b = &mut m.versions[0].builds[0];
        b.files[0].path = "../evil.exe".into();
        b.files[1].sha256 = "XYZ".into();
        b.size = 1;
        b.launch.executable = "missing.exe".into();
        let err = m.validate().unwrap_err();
        let paths: Vec<_> = err.issues.iter().map(|i| i.path.as_str()).collect();
        assert!(paths.contains(&"latest"));
        assert!(paths.contains(&"versions[0].builds[0].files[0].path"));
        assert!(paths.contains(&"versions[0].builds[0].files[1].sha256"));
        assert!(paths.contains(&"versions[0].builds[0].size"));
        assert!(paths.contains(&"versions[0].builds[0].launch.executable"));
    }

    #[test]
    fn file_and_dir_collision() {
        let mut b = build();
        b.files.push(FileEntry {
            path: "Salzwind.exe/x".into(),
            size: 0,
            sha256: sha('c'),
            url: None,
            executable: false,
        });
        assert!(b.validate().is_err());
    }

    #[test]
    fn ids() {
        assert!(is_valid_id("salzwind"));
        assert!(is_valid_id("my-game.2"));
        assert!(!is_valid_id("Salzwind"));
        assert!(!is_valid_id("-x"));
        assert!(!is_valid_id(""));
        assert!(is_valid_version("0.3.0"));
        assert!(is_valid_version("1.0.0-beta.1+build5"));
        assert!(!is_valid_version("v 1"));
    }
}
