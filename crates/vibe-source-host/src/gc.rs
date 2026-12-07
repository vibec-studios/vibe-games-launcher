//! Speicherbereinigung: entfernt unreferenzierte Medien und Blobs (mit Schonfrist für laufende Uploads/Jobs).

use serde::{Deserialize, Serialize};

use crate::error::AppResult;
use crate::state::AppState;
use crate::util;

static GC_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GcResult {
    pub deleted_blobs: u64,
    pub freed_bytes: u64,
    pub deleted_media: u64,
    /// Von der automatischen Bereinigung alter Versionen entfernte Versionen (siehe `retention`).
    pub pruned_versions: u64,
    /// Alte Versionen blieben stehen, weil gerade ein Import lief.
    pub prune_skipped: bool,
}

const REFERENCED: &str = "SELECT sha256 FROM build_files UNION SELECT sha256 FROM media \
     UNION SELECT thumb_sha256 FROM media WHERE thumb_sha256 IS NOT NULL";

/// Führt die Bereinigung aus. Gelöscht wird nur, was älter als `gc_grace_hours` ist und nirgends
/// referenziert wird; läuft ein Job, gilt dessen Startzeit als zusätzliche Grenze.
pub async fn run_gc(state: &AppState) -> AppResult<GcResult> {
    let _guard = GC_LOCK.lock().await;
    // 0. Alte Versionen (falls eingeschaltet); ihre Dateien räumt Schritt 2 gleich mit weg
    let pruned = crate::retention::prune(state).await?;
    let mut cutoff =
        chrono::Utc::now() - chrono::Duration::hours(state.config.gc_grace_hours as i64);
    let (running,): (Option<String>,) =
        sqlx::query_as("SELECT MIN(COALESCE(started_at, created_at)) FROM jobs WHERE status IN ('queued','running')")
            .fetch_one(&state.db)
            .await?;
    if let Some(t) = running.as_deref().and_then(util::parse_time) {
        cutoff = cutoff.min(t - chrono::Duration::minutes(5));
    }
    let cutoff_s = util::fmt_time(cutoff);
    let mut res = GcResult {
        prune_skipped: pruned.is_none(),
        pruned_versions: pruned
            .iter()
            .flatten()
            .map(|b| b.version_id)
            .collect::<std::collections::HashSet<_>>()
            .len() as u64,
        ..Default::default()
    };

    // 1. Unbenutzte Medien
    let icon = state.settings().icon_media;
    let r = sqlx::query(
        "DELETE FROM media WHERE created_at < ?1 AND (?2 IS NULL OR id != ?2) \
         AND id NOT IN (SELECT icon_media FROM games WHERE icon_media IS NOT NULL) \
         AND id NOT IN (SELECT banner_media FROM games WHERE banner_media IS NOT NULL) \
         AND id NOT IN (SELECT cover_media FROM games WHERE cover_media IS NOT NULL) \
         AND id NOT IN (SELECT logo_media FROM games WHERE logo_media IS NOT NULL) \
         AND id NOT IN (SELECT media_id FROM gallery) \
         AND id NOT IN (SELECT media_id FROM uploads WHERE media_id IS NOT NULL)",
    )
    .bind(&cutoff_s)
    .bind(&icon)
    .execute(&state.db)
    .await?;
    res.deleted_media = r.rows_affected();

    // 2. Unreferenzierte Blobs aus der Registry
    let candidates: Vec<(String, i64)> = sqlx::query_as(&format!(
        "SELECT sha256, size FROM blobs WHERE touched_at < ? AND sha256 NOT IN ({REFERENCED})"
    ))
    .bind(&cutoff_s)
    .fetch_all(&state.db)
    .await?;
    for (sha, size) in candidates {
        match state.store.delete(&sha).await {
            Ok(()) => {
                sqlx::query("DELETE FROM blobs WHERE sha256 = ?")
                    .bind(&sha)
                    .execute(&state.db)
                    .await?;
                res.deleted_blobs += 1;
                res.freed_bytes += size as u64;
            }
            Err(e) => tracing::warn!("GC: {sha} nicht gelöscht: {e}"),
        }
    }

    // 3. Verwaiste Objekte im Speicher (ohne Registry-Eintrag, z. B. nach Absturz)
    match state.store.list().await {
        Ok(objects) => {
            let known: Vec<(String,)> = sqlx::query_as("SELECT sha256 FROM blobs")
                .fetch_all(&state.db)
                .await?;
            let known: std::collections::HashSet<String> = known.into_iter().map(|k| k.0).collect();
            let referenced: Vec<(String,)> =
                sqlx::query_as(REFERENCED).fetch_all(&state.db).await?;
            let referenced: std::collections::HashSet<String> =
                referenced.into_iter().map(|k| k.0).collect();
            for o in objects {
                let orphan = !known.contains(&o.sha256)
                    && !referenced.contains(&o.sha256)
                    && o.last_modified < cutoff;
                if orphan && state.store.delete(&o.sha256).await.is_ok() {
                    res.deleted_blobs += 1;
                    res.freed_bytes += o.size;
                }
            }
        }
        Err(e) => tracing::warn!("GC: Speicher nicht auflistbar: {e}"),
    }

    let record = serde_json::json!({ "at": util::now(), "deletedBlobs": res.deleted_blobs, "freedBytes": res.freed_bytes, "deletedMedia": res.deleted_media, "prunedVersions": res.pruned_versions });
    sqlx::query("INSERT INTO settings (key, value) VALUES ('last_gc', ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(record.to_string())
        .execute(&state.db)
        .await?;
    if res.deleted_blobs > 0 || res.deleted_media > 0 {
        tracing::info!(
            "GC: {} Blobs ({} Bytes) und {} Medien entfernt",
            res.deleted_blobs,
            res.freed_bytes,
            res.deleted_media
        );
    }
    Ok(res)
}
