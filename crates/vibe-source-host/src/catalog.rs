//! Erzeugt `source.json` und Manifeste aus der Datenbank (mit Cache und ETag).

use std::collections::{BTreeSet, HashMap};

use bytes::Bytes;
use vibe_source_protocol::{
    Channel, GameManifest, GameSummary, GameVersion, MediaItem, MediaKind, Services, SourceIndex,
    PROTOCOL_VERSION,
};

use crate::error::AppError;
use crate::model::*;
use crate::state::{AppState, CachedDoc};

fn channel(s: &str) -> Channel {
    match s {
        "stable" => Channel::Stable,
        "beta" => Channel::Beta,
        other => Channel::Other(other.to_string()),
    }
}

fn max_time(a: Option<String>, b: &str) -> Option<String> {
    match a {
        Some(a) if a.as_str() >= b => Some(a),
        _ => Some(b.to_string()),
    }
}

async fn media_map(state: &AppState) -> Result<HashMap<String, MediaRow>, sqlx::Error> {
    let rows: Vec<MediaRow> = sqlx::query_as(&format!("SELECT {MEDIA_COLS} FROM media"))
        .fetch_all(&state.db)
        .await?;
    Ok(rows.into_iter().map(|m| (m.id.clone(), m)).collect())
}

/// Baut `source.json`: öffentliche Spiele plus die Early-Access-Spiele in `extra`
/// (persönliches `source.json` eines freigeschalteten Mitglieds).
pub async fn build_source_index(
    state: &AppState,
    extra: &[String],
) -> Result<SourceIndex, AppError> {
    let settings = state.settings();
    let media = media_map(state).await?;
    let url_of = |id: &Option<String>| id.as_ref().and_then(|i| media.get(i)).map(|m| m.rel_url());
    let games: Vec<GameRow> = sqlx::query_as(&format!(
        "SELECT {GAME_COLS} FROM games WHERE visibility = 'public' \
         OR (visibility = 'early_access' AND id IN (SELECT value FROM json_each(?))) \
         ORDER BY sort_order, title COLLATE NOCASE"
    ))
    .bind(serde_json::to_string(extra)?)
    .fetch_all(&state.db)
    .await?;

    // Plattformen und letzte Änderung je Spiel (nur veröffentlichte Versionen mit Builds)
    let plat_rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT DISTINCT v.game_id, b.platform FROM builds b JOIN versions v ON v.id = b.version_id WHERE v.published = 1",
    )
    .fetch_all(&state.db)
    .await?;
    let ver_updates: Vec<(String, String)> = sqlx::query_as(
        "SELECT game_id, MAX(updated_at) FROM versions WHERE published = 1 GROUP BY game_id",
    )
    .fetch_all(&state.db)
    .await?;
    let ver_updates: HashMap<String, String> = ver_updates.into_iter().collect();

    let mut updated_at = settings.updated_at.clone();
    let mut out = Vec::with_capacity(games.len());
    for g in games {
        let latest = latest_for_game(&state.db, &g.id, g.latest_override.as_deref()).await?;
        let platforms: BTreeSet<String> = plat_rows
            .iter()
            .filter(|(gid, _)| *gid == g.id)
            .map(|(_, p)| p.clone())
            .collect();
        let mut g_updated = Some(g.updated_at.clone());
        if let Some(v) = ver_updates.get(&g.id) {
            g_updated = max_time(g_updated, v);
        }
        if let Some(u) = &g_updated {
            updated_at = max_time(updated_at, u);
        }
        out.push(GameSummary {
            id: g.id.clone(),
            title: g.title.clone(),
            summary: g.summary.clone(),
            icon: url_of(&g.icon_media),
            banner: url_of(&g.banner_media),
            cover: url_of(&g.cover_media),
            latest_version: latest,
            updated_at: g_updated,
            tags: g.tags(),
            platforms: platforms.into_iter().collect(),
            manifest: vibe_source_protocol::manifest_path(&g.id),
            early_access: g.visibility == crate::early_access::VISIBILITY,
        });
    }

    let index = SourceIndex {
        protocol: PROTOCOL_VERSION,
        id: settings.id.clone(),
        name: settings.name.clone(),
        description: settings.description.clone(),
        icon: url_of(&settings.icon_media),
        homepage: settings.homepage.clone(),
        auth: state.effective_auth(),
        services: Services {
            multiplayer: state.effective_multiplayer(),
        },
        updated_at,
        games: out,
    };
    if let Err(e) = index.validate() {
        tracing::warn!("source.json ist ungültig: {e}");
    }
    Ok(index)
}

/// Baut das Manifest eines Spiels (`None`, wenn es nicht existiert oder ein Entwurf ist).
pub async fn build_manifest(
    state: &AppState,
    game_id: &str,
) -> Result<Option<GameManifest>, AppError> {
    let Some(g) = sqlx::query_as::<_, GameRow>(&format!(
        "SELECT {GAME_COLS} FROM games WHERE id = ? AND visibility != 'draft'"
    ))
    .bind(game_id)
    .fetch_optional(&state.db)
    .await?
    else {
        return Ok(None);
    };
    let media = media_map(state).await?;
    let url_of = |id: &Option<String>| id.as_ref().and_then(|i| media.get(i)).map(|m| m.rel_url());

    let gallery_rows: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT media_id, caption FROM gallery WHERE game_id = ? ORDER BY position, created_at",
    )
    .bind(game_id)
    .fetch_all(&state.db)
    .await?;
    let gallery = gallery_rows
        .into_iter()
        .filter_map(|(mid, caption)| {
            let m = media.get(&mid)?;
            Some(MediaItem {
                kind: MediaKind::Image,
                url: m.rel_url(),
                thumbnail: m.rel_thumb(),
                caption,
                width: Some(m.width as u32),
                height: Some(m.height as u32),
            })
        })
        .collect();

    let versions: Vec<VersionRow> = sqlx::query_as(&format!(
        "SELECT {VERSION_COLS} FROM versions WHERE game_id = ? AND published = 1 {VERSION_ORDER}"
    ))
    .bind(game_id)
    .fetch_all(&state.db)
    .await?;
    let builds: Vec<BuildRow> = sqlx::query_as(&format!(
        "SELECT {BUILD_COLS} FROM builds WHERE version_id IN (SELECT id FROM versions WHERE game_id = ? AND published = 1) ORDER BY platform"
    ))
    .bind(game_id)
    .fetch_all(&state.db)
    .await?;
    let files: Vec<FileRow> = sqlx::query_as(
        "SELECT f.build_id, f.path, f.size, f.sha256, f.executable FROM build_files f \
         JOIN builds b ON b.id = f.build_id JOIN versions v ON v.id = b.version_id \
         WHERE v.game_id = ? AND v.published = 1 ORDER BY f.path",
    )
    .bind(game_id)
    .fetch_all(&state.db)
    .await?;
    let mut files_by_build: HashMap<i64, Vec<vibe_source_protocol::FileEntry>> = HashMap::new();
    for f in &files {
        files_by_build
            .entry(f.build_id)
            .or_default()
            .push(f.to_protocol());
    }

    let mut updated_at = Some(g.updated_at.clone());
    let mut out_versions = Vec::new();
    for v in &versions {
        let mut vb = Vec::new();
        for b in builds.iter().filter(|b| b.version_id == v.id) {
            let build = b.to_protocol(files_by_build.remove(&b.id).unwrap_or_default());
            match build.validate() {
                Ok(()) => vb.push(build),
                Err(e) => tracing::warn!(
                    "Build {} ({}/{}) ausgelassen: {e}",
                    b.id,
                    game_id,
                    v.version
                ),
            }
        }
        if vb.is_empty() {
            continue; // Versionen ohne installierbaren Build erscheinen nicht
        }
        updated_at = max_time(updated_at, &v.updated_at);
        out_versions.push(GameVersion {
            version: v.version.clone(),
            title: v.title.clone(),
            released_at: v.released_at.clone().or_else(|| Some(v.created_at.clone())),
            channel: channel(&v.channel),
            changelog: v.changelog.clone(),
            builds: vb,
        });
    }
    let latest = effective_latest(
        g.latest_override.as_deref(),
        out_versions
            .iter()
            .map(|v| (v.version.as_str(), v.channel.as_str())),
    );

    let manifest = GameManifest {
        protocol: PROTOCOL_VERSION,
        id: g.id.clone(),
        title: g.title.clone(),
        summary: g.summary.clone(),
        description: g.description.clone(),
        developer: g.developer.clone(),
        website: g.website.clone(),
        icon: url_of(&g.icon_media),
        banner: url_of(&g.banner_media),
        cover: url_of(&g.cover_media),
        logo: url_of(&g.logo_media),
        gallery,
        tags: g.tags(),
        links: g.links(),
        latest,
        updated_at,
        versions: out_versions,
        early_access: g.visibility == crate::early_access::VISIBILITY,
    };
    if let Err(e) = manifest.validate() {
        tracing::warn!("Manifest {game_id} ist ungültig: {e}");
    }
    Ok(Some(manifest))
}

fn etag_for(body: &[u8]) -> String {
    format!("\"{}\"", &crate::util::sha256_hex(body)[..32])
}

/// Liefert ein Katalog-Dokument aus dem Cache oder baut es neu.
pub async fn cached<F, Fut, T>(
    state: &AppState,
    key: &str,
    build: F,
) -> Result<Option<CachedDoc>, AppError>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<Option<T>, AppError>>,
    T: serde::Serialize,
{
    let generation = state.generation();
    if let Some(doc) = state.catalog_cache.lock().expect("cache lock").get(key) {
        if doc.generation == generation {
            return Ok(Some(doc.clone()));
        }
    }
    let Some(value) = build().await? else {
        return Ok(None);
    };
    let body = Bytes::from(serde_json::to_vec_pretty(&value)?);
    let doc = CachedDoc {
        generation,
        etag: etag_for(&body),
        body,
    };
    let mut cache = state.catalog_cache.lock().expect("cache lock");
    if cache.len() > 1000 {
        cache.clear();
    }
    cache.insert(key.to_string(), doc.clone());
    Ok(Some(doc))
}
