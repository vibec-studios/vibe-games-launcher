//! Datentransferobjekte für das Frontend (camelCase-JSON).

use serde::{Deserialize, Serialize};
use vibe_source_protocol::{AuthMode, AuthRequired};

use crate::catalog::SourceStatus;
use crate::config::Theme;
use crate::install::queue::Job;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub platform: String,
    pub data_dir: String,
    pub default_sources: Vec<String>,
    /// Beim Start automatisch nach Launcher-Updates suchen (nur Release-Builds).
    pub self_update_check: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryGame {
    pub key: String,
    pub source_key: String,
    pub source_name: String,
    pub game_id: String,
    pub title: String,
    pub summary: Option<String>,
    pub cover: Option<String>,
    pub banner: Option<String>,
    pub icon: Option<String>,
    pub tags: Vec<String>,
    pub installed_version: Option<String>,
    pub target_version: Option<String>,
    pub update_available: bool,
    /// Es gibt einen Build für diese Plattform.
    pub supported: bool,
    /// Spiel steht (noch) im Katalog der Source.
    pub listed: bool,
    /// Spiel im Early Access (nur für freigeschaltete Konten sichtbar).
    pub early_access: bool,
    pub needs_auth: bool,
    pub running: bool,
    /// Beenden wurde angefordert, der Prozess läuft aber noch.
    pub stopping: bool,
    pub job: Option<Job>,
    pub playtime_secs: u64,
    pub last_played: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GalleryItem {
    pub kind: String,
    pub url: String,
    pub thumbnail: String,
    pub caption: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionInfo {
    pub version: String,
    pub title: Option<String>,
    pub released_at: Option<String>,
    pub channel: String,
    pub changelog: Option<String>,
    pub installed: bool,
    pub target: bool,
    pub supported: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilesInfo {
    /// `installed` (Dateien der Installation) oder `target` (Dateien der Zielversion).
    pub origin: String,
    pub version: String,
    pub platform: String,
    /// `files` oder `archive`.
    pub mode: String,
    pub files: Vec<FileInfo>,
    pub total_size: u64,
    /// Downloadgröße (bei Archiven die Archivgröße).
    pub download_size: u64,
    pub install_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkInfo {
    pub label: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDetail {
    #[serde(flatten)]
    pub game: LibraryGame,
    pub description: Option<String>,
    pub developer: Option<String>,
    pub website: Option<String>,
    pub logo: Option<String>,
    pub links: Vec<LinkInfo>,
    pub gallery: Vec<GalleryItem>,
    pub versions: Vec<VersionInfo>,
    pub files: Option<FilesInfo>,
    pub platform: String,
    pub manifest_error: Option<String>,
    pub source_url: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountInfo {
    pub id: String,
    pub username: String,
    pub email: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceAuthInfo {
    pub mode: AuthMode,
    pub required: AuthRequired,
    pub registration: bool,
    pub game_tokens: bool,
    pub account_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceInfo {
    pub key: String,
    pub url: String,
    pub id: Option<String>,
    pub name: String,
    pub description: Option<String>,
    pub homepage: Option<String>,
    pub icon: Option<String>,
    pub is_default: bool,
    pub enabled: bool,
    pub status: SourceStatus,
    pub error: Option<String>,
    pub game_count: usize,
    pub auth: SourceAuthInfo,
    pub account: Option<AccountInfo>,
    pub has_key: bool,
    /// Manifeste/Downloads verlangen eine Anmeldung, die fehlt.
    pub needs_auth: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsDto {
    pub theme: Theme,
    pub channel: String,
    pub auto_update: bool,
    pub install_dir: String,
    pub install_dir_is_default: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    pub theme: Option<Theme>,
    pub channel: Option<String>,
    pub auto_update: Option<bool>,
}

/// Ergebnis von „Nach Updates suchen“ für ein Spiel.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheck {
    pub update_available: bool,
    pub installed_version: Option<String>,
    pub target_version: Option<String>,
    /// Das Update wird automatisch heruntergeladen (Einstellung „automatisch aktualisieren“).
    pub auto_update: bool,
}
