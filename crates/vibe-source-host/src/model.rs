//! Datenbankzeilen und gemeinsame Abfragen.

use serde::Serialize;
use sqlx::{FromRow, SqlitePool};
use vibe_source_protocol::{Build, FileEntry, LaunchConfig, Link};

#[derive(Debug, Clone, FromRow)]
pub struct GameRow {
    pub id: String,
    pub title: String,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub developer: Option<String>,
    pub website: Option<String>,
    pub tags: String,
    pub links: String,
    pub icon_media: Option<String>,
    pub banner_media: Option<String>,
    pub cover_media: Option<String>,
    pub logo_media: Option<String>,
    pub visibility: String,
    pub sort_order: i64,
    pub latest_override: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl GameRow {
    pub fn tags(&self) -> Vec<String> {
        serde_json::from_str(&self.tags).unwrap_or_default()
    }
    pub fn links(&self) -> Vec<Link> {
        serde_json::from_str(&self.links).unwrap_or_default()
    }
}

pub const GAME_COLS: &str =
    "id, title, summary, description, developer, website, tags, links, icon_media, banner_media, \
     cover_media, logo_media, visibility, sort_order, latest_override, created_at, updated_at";

#[derive(Debug, Clone, FromRow)]
pub struct MediaRow {
    pub id: String,
    pub sha256: String,
    pub ext: String,
    pub mime: String,
    pub size: i64,
    pub width: i64,
    pub height: i64,
    pub thumb_sha256: Option<String>,
    pub thumb_ext: Option<String>,
    pub created_at: String,
}

pub const MEDIA_COLS: &str =
    "id, sha256, ext, mime, size, width, height, thumb_sha256, thumb_ext, created_at";

impl MediaRow {
    /// Relativer Pfad (`media/<sha>.<ext>`), wie er im Katalog steht.
    pub fn rel_url(&self) -> String {
        format!("media/{}.{}", self.sha256, self.ext)
    }
    pub fn rel_thumb(&self) -> Option<String> {
        Some(format!(
            "media/{}.{}",
            self.thumb_sha256.as_ref()?,
            self.thumb_ext.as_ref()?
        ))
    }
}

/// Medium in der Admin-API.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaDto {
    pub id: String,
    pub url: String,
    pub thumbnail_url: Option<String>,
    pub mime: String,
    pub size: i64,
    pub width: i64,
    pub height: i64,
    pub created_at: String,
}

impl From<&MediaRow> for MediaDto {
    fn from(m: &MediaRow) -> Self {
        MediaDto {
            id: m.id.clone(),
            url: format!("/{}", m.rel_url()),
            thumbnail_url: m.rel_thumb().map(|t| format!("/{t}")),
            mime: m.mime.clone(),
            size: m.size,
            width: m.width,
            height: m.height,
            created_at: m.created_at.clone(),
        }
    }
}

pub async fn get_media(db: &SqlitePool, id: &str) -> Result<Option<MediaRow>, sqlx::Error> {
    sqlx::query_as::<_, MediaRow>(&format!("SELECT {MEDIA_COLS} FROM media WHERE id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await
}

pub async fn get_media_opt(
    db: &SqlitePool,
    id: Option<&str>,
) -> Result<Option<MediaRow>, sqlx::Error> {
    match id {
        Some(id) => get_media(db, id).await,
        None => Ok(None),
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct VersionRow {
    pub id: i64,
    pub game_id: String,
    pub version: String,
    pub title: Option<String>,
    pub channel: String,
    pub changelog: Option<String>,
    pub released_at: Option<String>,
    pub published: bool,
    pub origin: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub pruned_at: Option<String>,
}

pub const VERSION_COLS: &str =
    "id, game_id, version, title, channel, changelog, released_at, published, origin, created_at, updated_at, pruned_at";
/// Reihenfolge „neueste zuerst“.
pub const VERSION_ORDER: &str = "ORDER BY COALESCE(released_at, created_at) DESC, id DESC";

#[derive(Debug, Clone, FromRow)]
pub struct BuildRow {
    pub id: i64,
    pub version_id: i64,
    pub platform: String,
    pub size: i64,
    pub launch_executable: String,
    pub launch_args: String,
    pub launch_working_dir: Option<String>,
    pub launch_env: String,
    pub origin: Option<String>,
    pub created_at: String,
}

pub const BUILD_COLS: &str =
    "id, version_id, platform, size, launch_executable, launch_args, launch_working_dir, launch_env, origin, created_at";

impl BuildRow {
    pub fn launch(&self) -> LaunchConfig {
        LaunchConfig {
            executable: self.launch_executable.clone(),
            args: serde_json::from_str(&self.launch_args).unwrap_or_default(),
            working_dir: self.launch_working_dir.clone(),
            env: serde_json::from_str(&self.launch_env).unwrap_or_default(),
        }
    }

    pub fn to_protocol(&self, files: Vec<FileEntry>) -> Build {
        Build {
            platform: self.platform.clone(),
            size: self.size as u64,
            files,
            archive: None,
            launch: self.launch(),
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct FileRow {
    pub build_id: i64,
    pub path: String,
    pub size: i64,
    pub sha256: String,
    pub executable: bool,
}

impl FileRow {
    pub fn to_protocol(&self) -> FileEntry {
        FileEntry {
            path: self.path.clone(),
            size: self.size as u64,
            sha256: self.sha256.clone(),
            url: None,
            executable: self.executable,
        }
    }
}

/// Effektive „latest“-Version: manueller Override (falls veröffentlicht und mit Build), sonst die
/// neueste veröffentlichte stabile Version mit mindestens einem Build. `versions` ist „neueste zuerst“.
pub fn effective_latest<'a>(
    override_: Option<&str>,
    versions: impl IntoIterator<Item = (&'a str, &'a str)> + Clone,
) -> Option<String> {
    if let Some(o) = override_ {
        if versions.clone().into_iter().any(|(v, _)| v == o) {
            return Some(o.to_string());
        }
    }
    versions
        .into_iter()
        .find(|(_, ch)| *ch == "stable")
        .map(|(v, _)| v.to_string())
}

/// Veröffentlichte Versionen mit mindestens einem Build (neueste zuerst): `(version, channel)`.
pub async fn eligible_versions(
    db: &SqlitePool,
    game_id: &str,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT version, channel FROM versions WHERE game_id = ? AND published = 1 \
         AND EXISTS (SELECT 1 FROM builds b WHERE b.version_id = versions.id) {VERSION_ORDER}"
    ))
    .bind(game_id)
    .fetch_all(db)
    .await
}

pub async fn latest_for_game(
    db: &SqlitePool,
    game_id: &str,
    override_: Option<&str>,
) -> Result<Option<String>, sqlx::Error> {
    let v = eligible_versions(db, game_id).await?;
    Ok(effective_latest(
        override_,
        v.iter().map(|(a, b)| (a.as_str(), b.as_str())),
    ))
}
