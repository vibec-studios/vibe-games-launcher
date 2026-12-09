//! Spiele, Galerie, Versionen und Builds.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;
use vibe_source_protocol::{is_valid_id, is_valid_version, LaunchConfig, Link};

use crate::admin::session::AdminSession;
use crate::error::{AppError, AppResult};
use crate::jobs::{self, BuildFormat, BuildImportParams, BuildSource, NewVersion};
use crate::model::*;
use crate::state::AppState;
use crate::util::{self, ClientIp, JsonBody, PathParams};

/// `null` → `Some(None)`, fehlend → `None`.
pub(crate) fn double_option<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

fn clean(s: Option<String>) -> Option<String> {
    s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn check_len(field: &str, v: &Option<String>, max: usize) -> AppResult<()> {
    if v.as_ref().is_some_and(|s| s.chars().count() > max) {
        return Err(AppError::validation(format!(
            "{field} ist zu lang (max. {max} Zeichen)"
        )));
    }
    Ok(())
}

pub(crate) fn check_http_url(field: &str, v: &str) -> AppResult<()> {
    match url::Url::parse(v) {
        Ok(u) if matches!(u.scheme(), "http" | "https") => Ok(()),
        _ => Err(AppError::validation(format!(
            "{field}: nur http(s)-URLs erlaubt"
        ))),
    }
}

// ---------------------------------------------------------------------------------------------
// Spiele

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GalleryItemDto {
    id: String,
    media: MediaDto,
    caption: Option<String>,
    position: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GameDto {
    id: String,
    title: String,
    summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    developer: Option<String>,
    website: Option<String>,
    tags: Vec<String>,
    links: Vec<Link>,
    visibility: String,
    sort_order: i64,
    icon: Option<MediaDto>,
    banner: Option<MediaDto>,
    cover: Option<MediaDto>,
    logo: Option<MediaDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    gallery: Option<Vec<GalleryItemDto>>,
    latest_override: Option<String>,
    latest: Option<String>,
    version_count: i64,
    platforms: Vec<String>,
    storage_bytes: i64,
    created_at: String,
    updated_at: String,
}

async fn gallery_items(state: &AppState, game_id: &str) -> AppResult<Vec<GalleryItemDto>> {
    let rows: Vec<(String, String, Option<String>, i64)> =
        sqlx::query_as("SELECT id, media_id, caption, position FROM gallery WHERE game_id = ? ORDER BY position, created_at")
            .bind(game_id)
            .fetch_all(&state.db)
            .await?;
    let mut out = Vec::new();
    for (id, mid, caption, position) in rows {
        if let Some(m) = get_media(&state.db, &mid).await? {
            out.push(GalleryItemDto {
                id,
                media: MediaDto::from(&m),
                caption,
                position,
            });
        }
    }
    Ok(out)
}

async fn game_dto(state: &AppState, g: GameRow, full: bool) -> AppResult<GameDto> {
    let m = |id: Option<String>| async move {
        get_media_opt(&state.db, id.as_deref())
            .await
            .map(|o| o.as_ref().map(MediaDto::from))
    };
    let latest = latest_for_game(&state.db, &g.id, g.latest_override.as_deref()).await?;
    let (version_count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM versions WHERE game_id = ?")
            .bind(&g.id)
            .fetch_one(&state.db)
            .await?;
    let platforms: Vec<(String,)> = sqlx::query_as(
        "SELECT DISTINCT b.platform FROM builds b JOIN versions v ON v.id = b.version_id WHERE v.game_id = ? ORDER BY b.platform",
    )
    .bind(&g.id)
    .fetch_all(&state.db)
    .await?;
    let (storage,): (Option<i64>,) = sqlx::query_as(
        "SELECT SUM(size) FROM (SELECT DISTINCT f.sha256, f.size FROM build_files f JOIN builds b ON b.id = f.build_id \
         JOIN versions v ON v.id = b.version_id WHERE v.game_id = ?)",
    )
    .bind(&g.id)
    .fetch_one(&state.db)
    .await?;
    Ok(GameDto {
        tags: g.tags(),
        links: g.links(),
        icon: m(g.icon_media.clone()).await?,
        banner: m(g.banner_media.clone()).await?,
        cover: m(g.cover_media.clone()).await?,
        logo: m(g.logo_media.clone()).await?,
        gallery: if full {
            Some(gallery_items(state, &g.id).await?)
        } else {
            None
        },
        description: if full {
            Some(g.description.clone().unwrap_or_default())
        } else {
            None
        },
        latest,
        version_count,
        platforms: platforms.into_iter().map(|p| p.0).collect(),
        storage_bytes: storage.unwrap_or(0),
        id: g.id,
        title: g.title,
        summary: g.summary,
        developer: g.developer,
        website: g.website,
        visibility: g.visibility,
        sort_order: g.sort_order,
        latest_override: g.latest_override,
        created_at: g.created_at,
        updated_at: g.updated_at,
    })
}

pub(crate) async fn get_game_row(state: &AppState, id: &str) -> AppResult<GameRow> {
    sqlx::query_as::<_, GameRow>(&format!("SELECT {GAME_COLS} FROM games WHERE id = ?"))
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| AppError::not_found("Spiel nicht gefunden"))
}

pub(crate) async fn list_games(
    State(state): State<AppState>,
    _s: AdminSession,
) -> AppResult<Response> {
    let rows: Vec<GameRow> = sqlx::query_as(&format!(
        "SELECT {GAME_COLS} FROM games ORDER BY sort_order, title COLLATE NOCASE"
    ))
    .fetch_all(&state.db)
    .await?;
    let mut items = Vec::with_capacity(rows.len());
    for r in rows {
        items.push(game_dto(&state, r, false).await?);
    }
    Ok(axum::Json(json!({ "items": items })).into_response())
}

const VISIBILITIES: [&str; 4] = ["draft", "hidden", "public", "early_access"];

#[derive(Deserialize)]
pub(crate) struct CreateGame {
    id: String,
    title: String,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    visibility: Option<String>,
}

pub(crate) async fn create_game(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    JsonBody(b): JsonBody<CreateGame>,
) -> AppResult<Response> {
    let id = b.id.trim().to_string();
    if !is_valid_id(&id) {
        return Err(AppError::validation(
            "ID: 1–64 Zeichen a–z, 0–9, . _ - (beginnt mit Buchstabe/Ziffer)",
        ));
    }
    let title = b.title.trim().to_string();
    if title.is_empty() || title.chars().count() > 200 {
        return Err(AppError::validation("Titel fehlt oder ist zu lang"));
    }
    let visibility = b.visibility.unwrap_or_else(|| "draft".into());
    if !VISIBILITIES.contains(&visibility.as_str()) {
        return Err(AppError::validation(
            "Sichtbarkeit: draft, hidden oder public",
        ));
    }
    let summary = clean(b.summary);
    check_len("Kurzbeschreibung", &summary, 500)?;
    let (max_order,): (Option<i64>,) = sqlx::query_as("SELECT MAX(sort_order) FROM games")
        .fetch_one(&state.db)
        .await?;
    let now = util::now();
    sqlx::query(
        "INSERT INTO games (id, title, summary, visibility, sort_order, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&title)
    .bind(&summary)
    .bind(&visibility)
    .bind(max_order.unwrap_or(-1) + 1)
    .bind(&now)
    .bind(&now)
    .execute(&state.db)
    .await
    .map_err(|e| match AppError::from(e) {
        e if e.code == "conflict" => AppError::conflict("Ein Spiel mit dieser ID existiert bereits"),
        e => e,
    })?;
    state
        .audit(
            s.actor(),
            "game.create",
            Some(&id),
            json!({ "title": title }),
            ip.to_opt_string(),
        )
        .await;
    let g = get_game_row(&state, &id).await?;
    Ok((
        StatusCode::CREATED,
        axum::Json(game_dto(&state, g, true).await?),
    )
        .into_response())
}

pub(crate) async fn get_game(
    State(state): State<AppState>,
    _s: AdminSession,
    PathParams(id): PathParams<String>,
) -> AppResult<Response> {
    let g = get_game_row(&state, &id).await?;
    Ok(axum::Json(game_dto(&state, g, true).await?).into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GamePatch {
    title: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    summary: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    description: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    developer: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    website: Option<Option<String>>,
    tags: Option<Vec<String>>,
    links: Option<Vec<Link>>,
    visibility: Option<String>,
    sort_order: Option<i64>,
    #[serde(default, deserialize_with = "double_option")]
    icon_media_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    banner_media_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    cover_media_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    logo_media_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    latest_override: Option<Option<String>>,
}

async fn check_media(state: &AppState, v: &Option<Option<String>>) -> AppResult<()> {
    if let Some(Some(id)) = v {
        if get_media(&state.db, id).await?.is_none() {
            return Err(AppError::validation("Medium nicht gefunden"));
        }
    }
    Ok(())
}

pub(crate) async fn patch_game(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    PathParams(id): PathParams<String>,
    JsonBody(p): JsonBody<GamePatch>,
) -> AppResult<Response> {
    let mut g = get_game_row(&state, &id).await?;
    if let Some(t) = p.title {
        let t = t.trim().to_string();
        if t.is_empty() || t.chars().count() > 200 {
            return Err(AppError::validation("Titel fehlt oder ist zu lang"));
        }
        g.title = t;
    }
    if let Some(v) = p.summary {
        g.summary = clean(v);
        check_len("Kurzbeschreibung", &g.summary, 500)?;
    }
    if let Some(v) = p.description {
        g.description = clean(v);
        check_len("Beschreibung", &g.description, 100_000)?;
    }
    if let Some(v) = p.developer {
        g.developer = clean(v);
        check_len("Entwickler", &g.developer, 200)?;
    }
    if let Some(v) = p.website {
        g.website = clean(v);
        if let Some(w) = &g.website {
            check_http_url("Website", w)?;
        }
    }
    if let Some(tags) = p.tags {
        let mut seen = BTreeSet::new();
        let tags: Vec<String> = tags
            .into_iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty() && seen.insert(t.to_lowercase()))
            .collect();
        if tags.len() > 20 || tags.iter().any(|t| t.chars().count() > 40) {
            return Err(AppError::validation(
                "Höchstens 20 Tags mit je max. 40 Zeichen",
            ));
        }
        g.tags = serde_json::to_string(&tags)?;
    }
    if let Some(links) = p.links {
        if links.len() > 20 {
            return Err(AppError::validation("Höchstens 20 Links"));
        }
        let mut out = Vec::new();
        for l in links {
            let label = l.label.trim().to_string();
            let url = l.url.trim().to_string();
            if label.is_empty() || label.chars().count() > 100 {
                return Err(AppError::validation(
                    "Link-Beschriftung fehlt oder ist zu lang",
                ));
            }
            check_http_url("Link", &url)?;
            out.push(Link { label, url });
        }
        g.links = serde_json::to_string(&out)?;
    }
    if let Some(v) = p.visibility {
        if !VISIBILITIES.contains(&v.as_str()) {
            return Err(AppError::validation(
                "Sichtbarkeit: draft, hidden oder public",
            ));
        }
        g.visibility = v;
    }
    if let Some(o) = p.sort_order {
        g.sort_order = o;
    }
    for (field, slot) in [
        (&p.icon_media_id, &mut g.icon_media),
        (&p.banner_media_id, &mut g.banner_media),
        (&p.cover_media_id, &mut g.cover_media),
        (&p.logo_media_id, &mut g.logo_media),
    ] {
        check_media(&state, field).await?;
        if let Some(v) = field {
            *slot = v.clone();
        }
    }
    if let Some(v) = p.latest_override {
        let v = clean(v);
        if let Some(ver) = &v {
            let ok: Option<(i64,)> = sqlx::query_as(
                "SELECT 1 FROM versions WHERE game_id = ? AND version = ? AND published = 1",
            )
            .bind(&id)
            .bind(ver)
            .fetch_optional(&state.db)
            .await?;
            if ok.is_none() {
                return Err(AppError::validation(
                    "latest muss eine veröffentlichte Version sein",
                ));
            }
        }
        g.latest_override = v;
    }
    g.updated_at = util::now();
    sqlx::query(
        "UPDATE games SET title = ?, summary = ?, description = ?, developer = ?, website = ?, tags = ?, links = ?, \
         visibility = ?, sort_order = ?, icon_media = ?, banner_media = ?, cover_media = ?, logo_media = ?, latest_override = ?, updated_at = ? \
         WHERE id = ?",
    )
    .bind(&g.title)
    .bind(&g.summary)
    .bind(&g.description)
    .bind(&g.developer)
    .bind(&g.website)
    .bind(&g.tags)
    .bind(&g.links)
    .bind(&g.visibility)
    .bind(g.sort_order)
    .bind(&g.icon_media)
    .bind(&g.banner_media)
    .bind(&g.cover_media)
    .bind(&g.logo_media)
    .bind(&g.latest_override)
    .bind(&g.updated_at)
    .bind(&id)
    .execute(&state.db)
    .await?;
    state
        .audit(
            s.actor(),
            "game.update",
            Some(&id),
            serde_json::Value::Null,
            ip.to_opt_string(),
        )
        .await;
    let g = get_game_row(&state, &id).await?;
    Ok(axum::Json(game_dto(&state, g, true).await?).into_response())
}

pub(crate) async fn delete_game(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    PathParams(id): PathParams<String>,
) -> AppResult<StatusCode> {
    get_game_row(&state, &id).await?;
    sqlx::query("DELETE FROM games WHERE id = ?")
        .bind(&id)
        .execute(&state.db)
        .await?;
    state
        .audit(
            s.actor(),
            "game.delete",
            Some(&id),
            serde_json::Value::Null,
            ip.to_opt_string(),
        )
        .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub(crate) struct OrderBody {
    ids: Vec<String>,
}

pub(crate) async fn order_games(
    State(state): State<AppState>,
    s: AdminSession,
    JsonBody(b): JsonBody<OrderBody>,
) -> AppResult<Response> {
    let mut tx = state.db.begin_with("BEGIN IMMEDIATE").await?;
    for (i, id) in b.ids.iter().enumerate() {
        sqlx::query("UPDATE games SET sort_order = ? WHERE id = ?")
            .bind(i as i64)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    state
        .audit(
            s.actor(),
            "game.reorder",
            None,
            json!({ "ids": b.ids }),
            None,
        )
        .await;
    list_games(State(state), s).await
}

// ---------------------------------------------------------------------------------------------
// Galerie

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AddGallery {
    media_id: String,
    #[serde(default)]
    caption: Option<String>,
}

pub(crate) async fn add_gallery(
    State(state): State<AppState>,
    s: AdminSession,
    PathParams(id): PathParams<String>,
    JsonBody(b): JsonBody<AddGallery>,
) -> AppResult<Response> {
    get_game_row(&state, &id).await?;
    let m = get_media(&state.db, &b.media_id)
        .await?
        .ok_or_else(|| AppError::validation("Medium nicht gefunden"))?;
    let caption = clean(b.caption);
    check_len("Bildunterschrift", &caption, 300)?;
    let (max,): (Option<i64>,) =
        sqlx::query_as("SELECT MAX(position) FROM gallery WHERE game_id = ?")
            .bind(&id)
            .fetch_one(&state.db)
            .await?;
    let item_id = util::new_id();
    let position = max.unwrap_or(-1) + 1;
    sqlx::query("INSERT INTO gallery (id, game_id, media_id, caption, position, created_at) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(&item_id)
        .bind(&id)
        .bind(&m.id)
        .bind(&caption)
        .bind(position)
        .bind(util::now())
        .execute(&state.db)
        .await?;
    touch_game(&state, &id).await?;
    state
        .audit(
            s.actor(),
            "gallery.add",
            Some(&id),
            json!({ "media": m.id }),
            None,
        )
        .await;
    Ok((
        StatusCode::CREATED,
        axum::Json(GalleryItemDto {
            id: item_id,
            media: MediaDto::from(&m),
            caption,
            position,
        }),
    )
        .into_response())
}

#[derive(Deserialize)]
pub(crate) struct PatchGallery {
    #[serde(default, deserialize_with = "double_option")]
    caption: Option<Option<String>>,
}

pub(crate) async fn patch_gallery(
    State(state): State<AppState>,
    _s: AdminSession,
    PathParams((id, item)): PathParams<(String, String)>,
    JsonBody(b): JsonBody<PatchGallery>,
) -> AppResult<Response> {
    if let Some(c) = b.caption {
        let c = clean(c);
        check_len("Bildunterschrift", &c, 300)?;
        let r = sqlx::query("UPDATE gallery SET caption = ? WHERE id = ? AND game_id = ?")
            .bind(&c)
            .bind(&item)
            .bind(&id)
            .execute(&state.db)
            .await?;
        if r.rows_affected() == 0 {
            return Err(AppError::not_found("Galerie-Eintrag nicht gefunden"));
        }
        touch_game(&state, &id).await?;
    }
    let items = gallery_items(&state, &id).await?;
    let it = items
        .into_iter()
        .find(|i| i.id == item)
        .ok_or_else(|| AppError::not_found("Galerie-Eintrag nicht gefunden"))?;
    Ok(axum::Json(it).into_response())
}

pub(crate) async fn delete_gallery(
    State(state): State<AppState>,
    s: AdminSession,
    PathParams((id, item)): PathParams<(String, String)>,
) -> AppResult<StatusCode> {
    let r = sqlx::query("DELETE FROM gallery WHERE id = ? AND game_id = ?")
        .bind(&item)
        .bind(&id)
        .execute(&state.db)
        .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::not_found("Galerie-Eintrag nicht gefunden"));
    }
    touch_game(&state, &id).await?;
    state
        .audit(
            s.actor(),
            "gallery.delete",
            Some(&id),
            json!({ "item": item }),
            None,
        )
        .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub(crate) struct GalleryOrder {
    order: Vec<String>,
}

pub(crate) async fn order_gallery(
    State(state): State<AppState>,
    _s: AdminSession,
    PathParams(id): PathParams<String>,
    JsonBody(b): JsonBody<GalleryOrder>,
) -> AppResult<Response> {
    get_game_row(&state, &id).await?;
    let mut tx = state.db.begin_with("BEGIN IMMEDIATE").await?;
    for (i, item) in b.order.iter().enumerate() {
        sqlx::query("UPDATE gallery SET position = ? WHERE id = ? AND game_id = ?")
            .bind(i as i64)
            .bind(item)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    touch_game(&state, &id).await?;
    Ok(axum::Json(json!({ "items": gallery_items(&state, &id).await? })).into_response())
}

async fn touch_game(state: &AppState, id: &str) -> AppResult<()> {
    sqlx::query("UPDATE games SET updated_at = ? WHERE id = ?")
        .bind(util::now())
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Versionen

/// [`LaunchConfig`] mit allen Feldern: Im öffentlichen Manifest entfallen leere Werte, die Admin-UI
/// verlässt sich dagegen auf `args` und `env`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LaunchDto {
    executable: String,
    args: Vec<String>,
    working_dir: Option<String>,
    env: BTreeMap<String, String>,
}

impl From<LaunchConfig> for LaunchDto {
    fn from(l: LaunchConfig) -> Self {
        LaunchDto {
            executable: l.executable,
            args: l.args,
            working_dir: l.working_dir,
            env: l.env,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BuildDto {
    id: i64,
    version_id: i64,
    platform: String,
    size: i64,
    file_count: i64,
    launch: LaunchDto,
    origin: Option<String>,
    created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    files: Option<Vec<serde_json::Value>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VersionDto {
    id: i64,
    game_id: String,
    version: String,
    title: Option<String>,
    channel: String,
    changelog: Option<String>,
    released_at: Option<String>,
    published: bool,
    is_latest: bool,
    origin: Option<String>,
    created_at: String,
    updated_at: String,
    pruned_at: Option<String>,
    builds: Vec<BuildDto>,
}

async fn build_dto(state: &AppState, b: BuildRow, with_files: bool) -> AppResult<BuildDto> {
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM build_files WHERE build_id = ?")
        .bind(b.id)
        .fetch_one(&state.db)
        .await?;
    let files = if with_files {
        let rows: Vec<FileRow> =
            sqlx::query_as("SELECT build_id, path, size, sha256, executable FROM build_files WHERE build_id = ? ORDER BY path")
                .bind(b.id)
                .fetch_all(&state.db)
                .await?;
        Some(
            rows.into_iter()
                .map(|f| json!({ "path": f.path, "size": f.size, "sha256": f.sha256, "executable": f.executable }))
                .collect(),
        )
    } else {
        None
    };
    Ok(BuildDto {
        launch: b.launch().into(),
        id: b.id,
        version_id: b.version_id,
        platform: b.platform,
        size: b.size,
        file_count: count,
        origin: b.origin,
        created_at: b.created_at,
        files,
    })
}

async fn version_dto(
    state: &AppState,
    v: VersionRow,
    latest: Option<&str>,
) -> AppResult<VersionDto> {
    let builds: Vec<BuildRow> = sqlx::query_as(&format!(
        "SELECT {BUILD_COLS} FROM builds WHERE version_id = ? ORDER BY platform"
    ))
    .bind(v.id)
    .fetch_all(&state.db)
    .await?;
    let mut bs = Vec::new();
    for b in builds {
        bs.push(build_dto(state, b, false).await?);
    }
    Ok(VersionDto {
        is_latest: latest == Some(v.version.as_str()),
        id: v.id,
        game_id: v.game_id,
        version: v.version,
        title: v.title,
        channel: v.channel,
        changelog: v.changelog,
        released_at: v.released_at,
        published: v.published,
        origin: v.origin,
        created_at: v.created_at,
        updated_at: v.updated_at,
        pruned_at: v.pruned_at,
        builds: bs,
    })
}

async fn get_version_row(state: &AppState, game: &str, version: &str) -> AppResult<VersionRow> {
    sqlx::query_as::<_, VersionRow>(&format!(
        "SELECT {VERSION_COLS} FROM versions WHERE game_id = ? AND version = ?"
    ))
    .bind(game)
    .bind(version)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::not_found("Version nicht gefunden"))
}

pub(crate) async fn list_versions(
    State(state): State<AppState>,
    _s: AdminSession,
    PathParams(id): PathParams<String>,
) -> AppResult<Response> {
    let g = get_game_row(&state, &id).await?;
    let latest = latest_for_game(&state.db, &id, g.latest_override.as_deref()).await?;
    let rows: Vec<VersionRow> = sqlx::query_as(&format!(
        "SELECT {VERSION_COLS} FROM versions WHERE game_id = ? {VERSION_ORDER}"
    ))
    .bind(&id)
    .fetch_all(&state.db)
    .await?;
    let mut items = Vec::new();
    for v in rows {
        items.push(version_dto(&state, v, latest.as_deref()).await?);
    }
    Ok(axum::Json(json!({ "items": items })).into_response())
}

fn check_channel(c: &str) -> AppResult<()> {
    let ok = !c.is_empty()
        && c.len() <= 32
        && c.chars().all(|ch| {
            ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '-' | '_' | '.')
        });
    if ok {
        Ok(())
    } else {
        Err(AppError::validation(
            "Kanal: a–z, 0–9, - _ . (max. 32 Zeichen)",
        ))
    }
}

fn norm_time(field: &str, v: Option<String>) -> AppResult<Option<String>> {
    match clean(v) {
        None => Ok(None),
        Some(t) => util::parse_time(&t)
            .map(|d| Some(util::fmt_time(d)))
            .ok_or_else(|| {
                AppError::validation(format!("{field}: Zeitstempel im Format RFC 3339 erwartet"))
            }),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateVersion {
    version: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    channel: Option<String>,
    #[serde(default)]
    changelog: Option<String>,
    #[serde(default)]
    released_at: Option<String>,
    #[serde(default)]
    published: bool,
}

pub(crate) async fn create_version(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    PathParams(id): PathParams<String>,
    JsonBody(b): JsonBody<CreateVersion>,
) -> AppResult<Response> {
    let g = get_game_row(&state, &id).await?;
    let version = b.version.trim().to_string();
    if !is_valid_version(&version) {
        return Err(AppError::validation(
            "Ungültige Versionskennung (A–Z a–z 0–9 . _ + -, max. 64 Zeichen)",
        ));
    }
    let channel = clean(b.channel).unwrap_or_else(|| "stable".into());
    check_channel(&channel)?;
    let title = clean(b.title);
    check_len("Titel", &title, 200)?;
    let changelog = clean(b.changelog);
    check_len("Update-Log", &changelog, 100_000)?;
    let released_at = norm_time("releasedAt", b.released_at)?;
    let now = util::now();
    sqlx::query(
        "INSERT INTO versions (game_id, version, title, channel, changelog, released_at, published, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&version)
    .bind(&title)
    .bind(&channel)
    .bind(&changelog)
    .bind(&released_at)
    .bind(b.published)
    .bind(&now)
    .bind(&now)
    .execute(&state.db)
    .await
    .map_err(|e| match AppError::from(e) {
        e if e.code == "conflict" => AppError::conflict("Diese Version existiert bereits"),
        e => e,
    })?;
    touch_game(&state, &id).await?;
    state
        .audit(
            s.actor(),
            "version.create",
            Some(&format!("{id}@{version}")),
            json!({ "published": b.published }),
            ip.to_opt_string(),
        )
        .await;
    let latest = latest_for_game(&state.db, &id, g.latest_override.as_deref()).await?;
    let v = get_version_row(&state, &id, &version).await?;
    Ok((
        StatusCode::CREATED,
        axum::Json(version_dto(&state, v, latest.as_deref()).await?),
    )
        .into_response())
}

pub(crate) async fn get_version(
    State(state): State<AppState>,
    _s: AdminSession,
    PathParams((id, version)): PathParams<(String, String)>,
) -> AppResult<Response> {
    let g = get_game_row(&state, &id).await?;
    let v = get_version_row(&state, &id, &version).await?;
    let latest = latest_for_game(&state.db, &id, g.latest_override.as_deref()).await?;
    Ok(axum::Json(version_dto(&state, v, latest.as_deref()).await?).into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PatchVersion {
    version: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    title: Option<Option<String>>,
    channel: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    changelog: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    released_at: Option<Option<String>>,
    published: Option<bool>,
}

pub(crate) async fn patch_version(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    PathParams((id, version)): PathParams<(String, String)>,
    JsonBody(p): JsonBody<PatchVersion>,
) -> AppResult<Response> {
    let g = get_game_row(&state, &id).await?;
    let mut v = get_version_row(&state, &id, &version).await?;
    let old_version = v.version.clone();
    if let Some(nv) = p.version {
        let nv = nv.trim().to_string();
        if !is_valid_version(&nv) {
            return Err(AppError::validation("Ungültige Versionskennung"));
        }
        v.version = nv;
    }
    if let Some(t) = p.title {
        v.title = clean(t);
        check_len("Titel", &v.title, 200)?;
    }
    if let Some(c) = p.channel {
        let c = c.trim().to_string();
        check_channel(&c)?;
        v.channel = c;
    }
    if let Some(c) = p.changelog {
        v.changelog = clean(c);
        check_len("Update-Log", &v.changelog, 100_000)?;
    }
    if let Some(r) = p.released_at {
        v.released_at = norm_time("releasedAt", r)?;
    }
    if let Some(pb) = p.published {
        v.published = pb;
    }
    let now = util::now();
    let mut tx = state.db.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query("UPDATE versions SET version = ?, title = ?, channel = ?, changelog = ?, released_at = ?, published = ?, updated_at = ? WHERE id = ?")
        .bind(&v.version)
        .bind(&v.title)
        .bind(&v.channel)
        .bind(&v.changelog)
        .bind(&v.released_at)
        .bind(v.published)
        .bind(&now)
        .bind(v.id)
        .execute(&mut *tx)
        .await
        .map_err(|e| match AppError::from(e) {
            e if e.code == "conflict" => AppError::conflict("Diese Version existiert bereits"),
            e => e,
        })?;
    // latest-Override mitziehen bzw. lösen
    if g.latest_override.as_deref() == Some(old_version.as_str()) {
        let new = if v.published {
            Some(v.version.clone())
        } else {
            None
        };
        sqlx::query("UPDATE games SET latest_override = ? WHERE id = ?")
            .bind(new)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("UPDATE games SET updated_at = ? WHERE id = ?")
        .bind(&now)
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    state
        .audit(
            s.actor(),
            "version.update",
            Some(&format!("{id}@{old_version}")),
            json!({ "version": v.version, "published": v.published }),
            ip.to_opt_string(),
        )
        .await;
    let g = get_game_row(&state, &id).await?;
    let latest = latest_for_game(&state.db, &id, g.latest_override.as_deref()).await?;
    let v = get_version_row(&state, &id, &v.version).await?;
    Ok(axum::Json(version_dto(&state, v, latest.as_deref()).await?).into_response())
}

pub(crate) async fn delete_version(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    PathParams((id, version)): PathParams<(String, String)>,
) -> AppResult<StatusCode> {
    let v = get_version_row(&state, &id, &version).await?;
    let mut tx = state.db.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query("DELETE FROM versions WHERE id = ?")
        .bind(v.id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE games SET latest_override = NULL WHERE id = ? AND latest_override = ?")
        .bind(&id)
        .bind(&version)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE games SET updated_at = ? WHERE id = ?")
        .bind(util::now())
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    state
        .audit(
            s.actor(),
            "version.delete",
            Some(&format!("{id}@{version}")),
            serde_json::Value::Null,
            ip.to_opt_string(),
        )
        .await;
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------------------------
// Builds

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateBuild {
    platform: String,
    source: BuildSource,
    #[serde(default)]
    format: BuildFormat,
    #[serde(default)]
    launch: Option<LaunchConfig>,
    #[serde(default)]
    replace: bool,
    #[serde(default)]
    base_build_id: Option<i64>,
    /// Version erst mit dem fertigen Build anlegen (sie darf noch nicht existieren).
    #[serde(default)]
    create_version: Option<NewVersion>,
}

pub(crate) async fn create_build(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    PathParams((id, version)): PathParams<(String, String)>,
    JsonBody(b): JsonBody<CreateBuild>,
) -> AppResult<Response> {
    let create_version = match b.create_version {
        None => {
            get_version_row(&state, &id, &version).await?;
            None
        }
        Some(nv) => {
            get_game_row(&state, &id).await?;
            let exists: Option<(i64,)> =
                sqlx::query_as("SELECT id FROM versions WHERE game_id = ? AND version = ?")
                    .bind(&id)
                    .bind(&version)
                    .fetch_optional(&state.db)
                    .await?;
            if exists.is_some() {
                return Err(AppError::conflict("Diese Version existiert bereits"));
            }
            let channel = clean(nv.channel).unwrap_or_else(|| "stable".into());
            check_channel(&channel)?;
            let title = clean(nv.title);
            check_len("Titel", &title, 200)?;
            let changelog = clean(nv.changelog);
            check_len("Update-Log", &changelog, 100_000)?;
            Some(NewVersion {
                title,
                changelog,
                channel: Some(channel),
                released_at: norm_time("releasedAt", nv.released_at)?,
                publish: nv.publish,
            })
        }
    };
    let params = BuildImportParams {
        game_id: id.clone(),
        version: version.clone(),
        platform: b.platform,
        source: b.source,
        format: b.format,
        launch: b.launch,
        replace: b.replace,
        base_build_id: b.base_build_id,
        create_version,
        github_tag: None,
        github_link_id: None,
    };
    let job = jobs::enqueue_build_import(&state, params.clone(), Some(&s.admin_id)).await?;
    state
        .audit(
            s.actor(),
            "build.import",
            Some(&format!("{id}@{version}/{}", params.platform)),
            json!({ "job": job.id, "source": params.source }),
            ip.to_opt_string(),
        )
        .await;
    Ok((StatusCode::ACCEPTED, axum::Json(json!({ "job": job }))).into_response())
}

async fn get_build_row(state: &AppState, id: i64) -> AppResult<BuildRow> {
    sqlx::query_as::<_, BuildRow>(&format!("SELECT {BUILD_COLS} FROM builds WHERE id = ?"))
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| AppError::not_found("Build nicht gefunden"))
}

pub(crate) async fn get_build(
    State(state): State<AppState>,
    _s: AdminSession,
    PathParams(id): PathParams<i64>,
) -> AppResult<Response> {
    let b = get_build_row(&state, id).await?;
    Ok(axum::Json(build_dto(&state, b, true).await?).into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PatchBuild {
    platform: Option<String>,
    launch: Option<LaunchConfig>,
}

pub(crate) async fn patch_build(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    PathParams(id): PathParams<i64>,
    JsonBody(p): JsonBody<PatchBuild>,
) -> AppResult<Response> {
    let mut b = get_build_row(&state, id).await?;
    if let Some(pl) = p.platform {
        if !vibe_source_protocol::platform::is_known_platform(&pl) {
            return Err(AppError::validation(format!("Unbekannte Plattform `{pl}`")));
        }
        b.platform = pl;
    }
    let mut launch = b.launch();
    if let Some(mut l) = p.launch {
        l.executable = l.executable.trim().to_string();
        l.working_dir = clean(l.working_dir);
        l.args.retain(|a| !a.is_empty());
        launch = l;
    }
    // Gesamten Build gegen das Protokoll prüfen
    let files: Vec<FileRow> = sqlx::query_as(
        "SELECT build_id, path, size, sha256, executable FROM build_files WHERE build_id = ?",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    let mut check = b.to_protocol(files.iter().map(FileRow::to_protocol).collect());
    check.launch = launch.clone();
    check
        .validate()
        .map_err(|e| AppError::validation(e.to_string()))?;
    sqlx::query("UPDATE builds SET platform = ?, launch_executable = ?, launch_args = ?, launch_working_dir = ?, launch_env = ? WHERE id = ?")
        .bind(&b.platform)
        .bind(&launch.executable)
        .bind(serde_json::to_string(&launch.args)?)
        .bind(&launch.working_dir)
        .bind(serde_json::to_string(&launch.env)?)
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|e| match AppError::from(e) {
            e if e.code == "conflict" => AppError::conflict("Für diese Plattform gibt es in der Version bereits einen Build"),
            e => e,
        })?;
    sqlx::query("UPDATE versions SET updated_at = ? WHERE id = ?")
        .bind(util::now())
        .bind(b.version_id)
        .execute(&state.db)
        .await?;
    state
        .audit(
            s.actor(),
            "build.update",
            Some(&id.to_string()),
            json!({ "platform": b.platform, "launch": launch }),
            ip.to_opt_string(),
        )
        .await;
    let b = get_build_row(&state, id).await?;
    Ok(axum::Json(build_dto(&state, b, true).await?).into_response())
}

pub(crate) async fn delete_build(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    PathParams(id): PathParams<i64>,
) -> AppResult<StatusCode> {
    let b = get_build_row(&state, id).await?;
    sqlx::query("DELETE FROM builds WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await?;
    sqlx::query("UPDATE versions SET updated_at = ? WHERE id = ?")
        .bind(util::now())
        .bind(b.version_id)
        .execute(&state.db)
        .await?;
    state
        .audit(
            s.actor(),
            "build.delete",
            Some(&id.to_string()),
            json!({ "platform": b.platform }),
            ip.to_opt_string(),
        )
        .await;
    Ok(StatusCode::NO_CONTENT)
}

/// Bytes je Spiel (eindeutige Blobs) – für die Speicherübersicht.
pub(crate) async fn storage_per_game(state: &AppState) -> AppResult<Vec<serde_json::Value>> {
    let rows: Vec<(String, i64, Option<i64>)> = sqlx::query_as(
        "SELECT game_id, COUNT(*), SUM(size) FROM (SELECT DISTINCT v.game_id, f.sha256, f.size FROM build_files f \
         JOIN builds b ON b.id = f.build_id JOIN versions v ON v.id = b.version_id) GROUP BY game_id",
    )
    .fetch_all(&state.db)
    .await?;
    let titles: Vec<(String, String)> = sqlx::query_as("SELECT id, title FROM games")
        .fetch_all(&state.db)
        .await?;
    let titles: HashMap<String, String> = titles.into_iter().collect();
    Ok(rows
        .into_iter()
        .map(|(g, n, b)| json!({ "gameId": g, "title": titles.get(&g), "fileCount": n, "bytes": b.unwrap_or(0) }))
        .collect())
}
