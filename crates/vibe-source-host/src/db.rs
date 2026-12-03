//! SQLite (`DATA_DIR/source.db`, WAL) mit eingebetteten Migrationen.

use std::path::Path;
use std::time::Duration;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::SqlitePool;

use crate::config::SourceHostConfig;
use crate::state::SourceSettings;

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

pub async fn open(path: &Path) -> Result<SqlitePool, sqlx::Error> {
    let opts = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(10));
    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(opts)
        .await?;
    MIGRATOR.run(&pool).await?;
    Ok(pool)
}

/// Lädt die Source-Einstellungen; beim ersten Start aus der Konfiguration.
pub async fn load_settings(
    pool: &SqlitePool,
    config: &SourceHostConfig,
) -> Result<SourceSettings, sqlx::Error> {
    let row: Option<(String,)> = sqlx::query_as("SELECT value FROM settings WHERE key = 'source'")
        .fetch_optional(pool)
        .await?;
    if let Some(s) = row.and_then(|(v,)| serde_json::from_str::<SourceSettings>(&v).ok()) {
        return Ok(s);
    }
    let s = SourceSettings {
        id: config.source_id.clone(),
        name: config.source_name.clone(),
        description: config.source_description.clone(),
        homepage: None,
        icon_media: None,
        auth_required: Default::default(),
        multiplayer_url: None,
        updated_at: Some(crate::util::now()),
    };
    save_settings(pool, &s).await?;
    Ok(s)
}

pub async fn save_settings(pool: &SqlitePool, s: &SourceSettings) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO settings (key, value) VALUES ('source', ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(serde_json::to_string(s).unwrap_or_default())
        .execute(pool)
        .await?;
    Ok(())
}
