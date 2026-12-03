//! Datenordner, Einstellungen und Default-Sources.
//!
//! * Datenordner: App-Datenordner des Systems (`%APPDATA%\eu.vibecraft.games` unter Windows),
//!   überschreibbar per Env `VIBE_GAMES_DATA_DIR`.
//! * Default-Sources: `defaults.json` (zur Compile-Zeit eingebettet), beim Build überschreibbar
//!   per Env `VIBE_GAMES_DEFAULT_SOURCE`, zur Laufzeit ebenfalls per `VIBE_GAMES_DEFAULT_SOURCE`
//!   (kommagetrennt, z. B. für E2E-Tests gegen `http://127.0.0.1:8787`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use url::Url;
use vibe_source_protocol::normalize_base_url;

use crate::error::Result;
use crate::store;

pub const ENV_DATA_DIR: &str = "VIBE_GAMES_DATA_DIR";
pub const ENV_DEFAULT_SOURCE: &str = "VIBE_GAMES_DEFAULT_SOURCE";

/// Eingebettete Standardkonfiguration.
const DEFAULTS_JSON: &str = include_str!("../defaults.json");
/// Build-Zeit-Override.
const BUILD_DEFAULT_SOURCE: Option<&str> = option_env!("VIBE_GAMES_DEFAULT_SOURCE");

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DefaultsFile {
    #[serde(default)]
    default_sources: Vec<String>,
}

fn parse_list(s: &str) -> Vec<String> {
    s.split([',', ';', ' ', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

fn normalize_all(list: Vec<String>) -> Vec<Url> {
    let mut out: Vec<Url> = Vec::new();
    for s in list {
        match normalize_base_url(&s, false) {
            Ok(u) if !out.contains(&u) => out.push(u),
            Ok(_) => {}
            Err(e) => tracing::warn!("Default-Source `{s}` ignoriert: {e}"),
        }
    }
    out
}

/// Default-Sources nach Priorität: Laufzeit-Env > Build-Env > `defaults.json`.
pub fn default_sources() -> Vec<Url> {
    if let Ok(v) = std::env::var(ENV_DEFAULT_SOURCE) {
        if !v.trim().is_empty() {
            return normalize_all(parse_list(&v));
        }
    }
    default_sources_compiled()
}

/// Default-Sources ohne Laufzeit-Override.
pub fn default_sources_compiled() -> Vec<Url> {
    if let Some(v) = BUILD_DEFAULT_SOURCE {
        if !v.trim().is_empty() {
            return normalize_all(parse_list(v));
        }
    }
    let file: DefaultsFile =
        serde_json::from_str(DEFAULTS_JSON).expect("defaults.json ist ungültig");
    normalize_all(file.default_sources)
}

/// Wurzel des Datenordners: `VIBE_GAMES_DATA_DIR` oder der übergebene System-Standard.
pub fn resolve_data_root(system_default: PathBuf) -> PathBuf {
    match std::env::var_os(ENV_DATA_DIR) {
        // `components().collect()` vereinheitlicht Trenner (z. B. `C:/a/b` → `C:\a\b` unter Windows).
        Some(v) if !v.is_empty() => PathBuf::from(v).components().collect(),
        _ => system_default,
    }
}

/// Alle Pfade im Datenordner.
#[derive(Debug, Clone)]
pub struct DataDirs {
    pub root: PathBuf,
}

impl DataDirs {
    pub fn new(root: impl Into<PathBuf>) -> Result<Self> {
        let d = DataDirs { root: root.into() };
        std::fs::create_dir_all(&d.root)?;
        std::fs::create_dir_all(d.source_cache())?;
        std::fs::create_dir_all(d.media_cache())?;
        Ok(d)
    }
    pub fn settings_file(&self) -> PathBuf {
        self.root.join("settings.json")
    }
    pub fn installs_file(&self) -> PathBuf {
        self.root.join("installed.json")
    }
    pub fn queue_file(&self) -> PathBuf {
        self.root.join("queue.json")
    }
    pub fn accounts_file(&self) -> PathBuf {
        self.root.join("accounts.json")
    }
    pub fn secrets_file(&self) -> PathBuf {
        self.root.join("secrets.json")
    }
    pub fn source_cache(&self) -> PathBuf {
        self.root.join("cache").join("sources")
    }
    pub fn media_cache(&self) -> PathBuf {
        self.root.join("cache").join("media")
    }
    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }
    pub fn default_games_dir(&self) -> PathBuf {
        self.root.join("games")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// Eine vom Nutzer hinzugefügte Source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserSource {
    pub url: String,
    pub added_at: String,
}

/// Persistente Einstellungen (`settings.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Zufällige Kennung dieser Installation – trennt Schlüsselbund-Einträge verschiedener Datenordner.
    pub install_id: String,
    /// Vom Nutzer hinzugefügte Sources.
    pub sources: Vec<UserSource>,
    /// Deaktivierte Default-Sources (Basis-URLs).
    pub disabled_defaults: Vec<String>,
    /// Installationsordner für neue Spiele (`None` = `<Datenordner>/games`).
    pub install_dir: Option<PathBuf>,
    pub theme: Theme,
    /// `stable` oder `beta`.
    pub channel: String,
    /// Spiele automatisch aktualisieren.
    pub auto_update: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            install_id: uuid::Uuid::new_v4().simple().to_string()[..12].to_string(),
            sources: Vec::new(),
            disabled_defaults: Vec::new(),
            install_dir: None,
            theme: Theme::System,
            channel: "stable".into(),
            auto_update: true,
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Result<Settings> {
        let mut s: Settings = store::read_json(path)?.unwrap_or_default();
        if s.install_id.is_empty() {
            s.install_id = Settings::default().install_id;
        }
        if s.channel != "stable" && s.channel != "beta" {
            s.channel = "stable".into();
        }
        store::write_json_atomic(path, &s)?;
        Ok(s)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        store::write_json_atomic(path, self)
    }
}

/// Eine wirksame Source (Default oder vom Nutzer).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceRef {
    pub base: Url,
    pub key: String,
    pub is_default: bool,
    pub enabled: bool,
}

/// Lokaler, stabiler Schlüssel einer Source (Hash der Basis-URL).
pub fn source_key(base: &Url) -> String {
    store::short_hash(base.as_str())
}

/// Wirksame Sources: Defaults (auch deaktivierte, mit `enabled = false`) und Nutzer-Sources.
pub fn effective_sources(settings: &Settings, defaults: &[Url]) -> Vec<SourceRef> {
    let mut out: Vec<SourceRef> = Vec::new();
    for d in defaults {
        out.push(SourceRef {
            base: d.clone(),
            key: source_key(d),
            is_default: true,
            enabled: !settings.disabled_defaults.iter().any(|x| x == d.as_str()),
        });
    }
    for s in &settings.sources {
        let Ok(u) = normalize_base_url(&s.url, false) else {
            continue;
        };
        if out.iter().any(|o| o.base == u) {
            continue;
        }
        out.push(SourceRef {
            key: source_key(&u),
            base: u,
            is_default: false,
            enabled: true,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_file_is_valid() {
        let d = default_sources_compiled();
        assert!(!d.is_empty());
        assert!(d[0].as_str().ends_with('/'));
    }

    #[test]
    fn list_parsing() {
        let v = normalize_all(parse_list(
            "http://127.0.0.1:8787, https://a.example/x/source.json;bad://",
        ));
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].as_str(), "http://127.0.0.1:8787/");
        assert_eq!(v[1].as_str(), "https://a.example/x/");
    }

    #[test]
    fn effective_merges_and_dedupes() {
        let defaults = vec![Url::parse("https://games.henny.dev/").unwrap()];
        let mut s = Settings::default();
        s.sources.push(UserSource {
            url: "games.henny.dev".into(),
            added_at: String::new(),
        });
        s.sources.push(UserSource {
            url: "https://other.example".into(),
            added_at: String::new(),
        });
        s.disabled_defaults.push("https://games.henny.dev/".into());
        let e = effective_sources(&s, &defaults);
        assert_eq!(e.len(), 2);
        assert!(e[0].is_default && !e[0].enabled);
        assert!(!e[1].is_default && e[1].enabled);
    }

    #[test]
    fn settings_roundtrip_with_unknown_fields() {
        let s: Settings = serde_json::from_str(r#"{"theme":"dark","future":1}"#).unwrap();
        assert_eq!(s.theme, Theme::Dark);
        assert_eq!(s.channel, "stable");
        assert!(s.auto_update);
    }
}
