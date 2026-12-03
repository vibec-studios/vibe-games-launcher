//! Installierte Spiele (`installed.json`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use vibe_source_protocol::LaunchConfig;

use crate::error::Result;
use crate::store;

/// Eine vom Launcher verwaltete Datei. Nur diese Dateien werden bei Updates ersetzt/gelöscht und beim
/// Deinstallieren entfernt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedFile {
    pub path: String,
    pub size: u64,
    pub sha256: String,
    #[serde(default)]
    pub executable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallMode {
    Files,
    Archive,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledGame {
    /// Basis-URL der Source.
    pub source: String,
    pub game_id: String,
    /// Titel zum Zeitpunkt der Installation (Anzeige, falls die Source offline ist).
    pub title: String,
    pub version: String,
    pub platform: String,
    pub install_dir: PathBuf,
    pub mode: InstallMode,
    pub files: Vec<ManagedFile>,
    pub launch: LaunchConfig,
    pub installed_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub playtime_secs: u64,
    #[serde(default)]
    pub last_played: Option<String>,
}

impl InstalledGame {
    pub fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

/// Spiel-Schlüssel: `<sourceKey>:<gameId>`.
pub fn game_key(source_key: &str, game_id: &str) -> String {
    format!("{source_key}:{game_id}")
}

pub fn split_key(key: &str) -> Option<(&str, &str)> {
    key.split_once(':')
}

#[derive(Debug, Default)]
pub struct InstallDb {
    path: PathBuf,
    pub games: BTreeMap<String, InstalledGame>,
}

impl InstallDb {
    pub fn load(path: &Path) -> Result<Self> {
        let games = store::read_json(path)?.unwrap_or_default();
        Ok(InstallDb {
            path: path.to_path_buf(),
            games,
        })
    }

    pub fn save(&self) -> Result<()> {
        store::write_json_atomic(&self.path, &self.games)
    }

    pub fn get(&self, key: &str) -> Option<&InstalledGame> {
        self.games.get(key)
    }

    pub fn put(&mut self, key: String, game: InstalledGame) -> Result<()> {
        self.games.insert(key, game);
        self.save()
    }

    pub fn remove(&mut self, key: &str) -> Result<Option<InstalledGame>> {
        let g = self.games.remove(key);
        self.save()?;
        Ok(g)
    }

    /// Wird `dir` bereits von einem anderen Spiel genutzt?
    pub fn dir_in_use(&self, dir: &Path, except_key: &str) -> bool {
        self.games.iter().any(|(k, g)| {
            k != except_key && (g.install_dir.starts_with(dir) || dir.starts_with(&g.install_dir))
        })
    }
}
