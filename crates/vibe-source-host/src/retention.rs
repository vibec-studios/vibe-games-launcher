//! Automatisches Entfernen alter Versionen: je Spiel, Kanal und Plattform bleiben die neuesten Builds.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;

use crate::error::AppResult;
use crate::model::{effective_latest, VERSION_ORDER};
use crate::state::AppState;
use crate::util;

pub const MAX_KEEP: u32 = 100;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Retention {
    pub enabled: bool,
    pub keep_versions: u32,
}

impl Default for Retention {
    fn default() -> Self {
        Retention {
            enabled: false,
            keep_versions: 3,
        }
    }
}

pub async fn load(state: &AppState) -> AppResult<Retention> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT value FROM settings WHERE key = 'retention'")
            .fetch_optional(&state.db)
            .await?;
    // Unlesbar = aus: im Zweifel nichts löschen.
    Ok(row
        .and_then(|(v,)| serde_json::from_str(&v).ok())
        .unwrap_or_default())
}

pub async fn save(state: &AppState, r: Retention) -> AppResult<()> {
    sqlx::query("INSERT INTO settings (key, value) VALUES ('retention', ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(serde_json::to_string(&r)?)
        .execute(&state.db)
        .await?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct OldBuild {
    #[serde(skip)]
    pub build_id: i64,
    #[serde(skip)]
    pub version_id: i64,
    pub game_id: String,
    pub title: String,
    pub version: String,
    pub channel: String,
    pub platform: String,
    #[serde(skip)]
    created_at: String,
    #[serde(skip)]
    latest_override: Option<String>,
}

/// Builds, die bei `keep` wegfallen. Es zählen nur veröffentlichte Versionen, Entwürfe bleiben immer. Ein Build
/// fällt erst weg, wenn `keep` neuere seit mindestens `gc_grace_hours` da sind – so reißt ein frisches Update
/// niemandem den laufenden Download weg. Die aktuelle Version bleibt immer, auch wenn sie fest gewählt ist.
pub async fn old_builds(
    state: &AppState,
    db: &mut SqliteConnection,
    keep: u32,
) -> AppResult<Vec<OldBuild>> {
    let settled = util::fmt_time(
        chrono::Utc::now() - chrono::Duration::hours(state.config.gc_grace_hours as i64),
    );
    let order = VERSION_ORDER
        .replace("released_at", "v.released_at")
        .replace("created_at", "v.created_at")
        .replace("id DESC", "v.id DESC");
    let rows: Vec<OldBuild> = sqlx::query_as(&format!(
        "SELECT b.id AS build_id, v.id AS version_id, v.game_id, g.title, v.version, v.channel, b.platform, b.created_at, \
         g.latest_override FROM builds b JOIN versions v ON v.id = b.version_id JOIN games g ON g.id = v.game_id \
         WHERE v.published = 1 {order}, b.id DESC"
    ))
    .fetch_all(db)
    .await?;

    let mut by_game: HashMap<&str, Vec<&OldBuild>> = HashMap::new();
    for r in &rows {
        by_game.entry(&r.game_id).or_default().push(r);
    }
    let latest: HashMap<&str, Option<String>> = by_game
        .iter()
        .map(|(g, list)| {
            let versions = list
                .iter()
                .map(|r| (r.version.as_str(), r.channel.as_str()));
            (
                *g,
                effective_latest(list[0].latest_override.as_deref(), versions),
            )
        })
        .collect();

    let mut newer: HashMap<(&str, &str, &str), u32> = HashMap::new();
    let mut out = Vec::new();
    for r in &rows {
        let n = newer
            .entry((&r.game_id, &r.channel, &r.platform))
            .or_default();
        let current = latest[r.game_id.as_str()].as_deref() == Some(r.version.as_str());
        if *n >= keep.max(1) && !current {
            out.push(r.clone());
        }
        if r.created_at < settled {
            *n += 1;
        }
    }
    Ok(out)
}

fn id_list(builds: &[OldBuild]) -> String {
    let ids: Vec<String> = builds.iter().map(|b| b.build_id.to_string()).collect();
    ids.join(",")
}

/// Bytes, die nur diese Builds belegen (mit anderen Versionen geteilte Dateien zählen nicht).
pub async fn exclusive_bytes(db: &mut SqliteConnection, builds: &[OldBuild]) -> AppResult<i64> {
    let ids = id_list(builds);
    let (bytes,): (Option<i64>,) = sqlx::query_as(&format!(
        "SELECT SUM(size) FROM blobs WHERE sha256 IN (SELECT sha256 FROM build_files WHERE build_id IN ({ids})) \
         AND sha256 NOT IN (SELECT sha256 FROM build_files WHERE build_id NOT IN ({ids})) \
         AND sha256 NOT IN (SELECT sha256 FROM media) \
         AND sha256 NOT IN (SELECT thumb_sha256 FROM media WHERE thumb_sha256 IS NOT NULL)"
    ))
    .fetch_one(db)
    .await?;
    Ok(bytes.unwrap_or(0))
}

/// Entfernt alte Builds laut Einstellung. `None`: übersprungen, weil gerade ein Import läuft (er könnte auf
/// einem alten Build aufbauen).
pub async fn prune(state: &AppState) -> AppResult<Option<Vec<OldBuild>>> {
    let r = load(state).await?;
    if !r.enabled {
        return Ok(Some(vec![]));
    }
    let mut tx = state.db.begin_with("BEGIN IMMEDIATE").await?;
    let (busy,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM jobs WHERE status IN ('queued','running')")
            .fetch_one(&mut *tx)
            .await?;
    if busy > 0 {
        return Ok(None);
    }
    let old = old_builds(state, &mut tx, r.keep_versions).await?;
    if old.is_empty() {
        return Ok(Some(old));
    }
    let now = util::now();
    let ids = id_list(&old);
    for sql in [
        format!("UPDATE games SET updated_at = ?1 WHERE id IN (SELECT v.game_id FROM versions v JOIN builds b ON b.version_id = v.id WHERE b.id IN ({ids}))"),
        format!("UPDATE versions SET pruned_at = ?1 WHERE id IN (SELECT version_id FROM builds WHERE id IN ({ids}))"),
    ] {
        sqlx::query(&sql).bind(&now).execute(&mut *tx).await?;
    }
    sqlx::query(&format!("DELETE FROM builds WHERE id IN ({ids})"))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    state.invalidate_catalog();
    let names: Vec<String> = old
        .iter()
        .map(|b| format!("{}@{} ({})", b.game_id, b.version, b.platform))
        .collect();
    tracing::info!("Alte Versionen bereinigt: {}", names.join(", "));
    state
        .audit(
            None,
            "storage.prune",
            None,
            serde_json::json!({ "keepVersions": r.keep_versions, "builds": names }),
            None,
        )
        .await;
    Ok(Some(old))
}
