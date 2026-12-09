//! Meta, Übersicht, Einstellungen, Audit-Log, Speicher, Jobs, Zugangsschlüssel, Admins, Blob-Download.

use axum::extract::State;
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::FromRow;
use vibe_source_protocol::{is_valid_id, AuthRequired};

use crate::admin::games::{check_http_url, double_option, storage_per_game};
use crate::admin::session::{
    check_password_policy, check_username, get_admin, hash_password, AdminRow, AdminSession,
    ADMIN_COLS,
};
use crate::error::{AppError, AppResult};
use crate::jobs::{JobDto, JobRow, JOB_COLS};
use crate::model::{get_media, get_media_opt, MediaDto};
use crate::retention::{self, Retention};
use crate::state::AppState;
use crate::util::{self, ClientIp, JsonBody, PathParams, QueryParams};

#[derive(Deserialize)]
pub(crate) struct Page {
    #[serde(default)]
    limit: Option<i64>,
    #[serde(default)]
    offset: Option<i64>,
    #[serde(default, rename = "gameId")]
    game_id: Option<String>,
}

impl Page {
    fn limit(&self) -> i64 {
        self.limit.unwrap_or(50).clamp(1, 200)
    }
    fn offset(&self) -> i64 {
        self.offset.unwrap_or(0).max(0)
    }
}

/// `GET /admin/api/meta` (ohne Anmeldung).
pub(crate) async fn meta(State(state): State<AppState>) -> Response {
    let mut features = json!({
        "users": false,
        "totp": true,
        "accessKeys": state.access_keys_enabled,
        "github": {
            "tokenConfigured": state.github.token_configured(),
            "webhookConfigured": state.config.github_webhook_secret.is_some(),
            "pollMinutes": state.config.github_poll_minutes,
        },
    });
    if let Value::Object(map) = &mut features {
        for (k, v) in &state.extra_features {
            map.insert(k.clone(), v.clone());
        }
    }
    let auth = state.effective_auth();
    axum::Json(json!({
        "product": state.product,
        "productName": state.product_name,
        "version": state.version,
        "sourceName": state.settings().name,
        "publicUrl": state.config.public_origin(),
        "features": features,
        "auth": { "mode": auth.mode, "required": auth.required },
        "authOverridden": state.auth_override.is_some(),
        "multiplayerOverridden": state.multiplayer_override.is_some(),
        "limits": {
            "maxUploadBytes": state.config.max_upload_bytes,
            "chunkBytes": state.config.upload_chunk_bytes,
            "maxMediaBytes": state.config.max_media_bytes,
        },
        "storage": state.store.backend,
    }))
    .into_response()
}

async fn recent_jobs(
    state: &AppState,
    limit: i64,
    offset: i64,
    game: Option<&str>,
) -> AppResult<(Vec<JobDto>, i64)> {
    let rows: Vec<JobRow> = sqlx::query_as(&format!(
        "SELECT {JOB_COLS} FROM jobs WHERE (?1 IS NULL OR game_id = ?1) ORDER BY created_at DESC, rowid DESC LIMIT ?2 OFFSET ?3"
    ))
    .bind(game)
    .bind(limit)
    .bind(offset)
    .fetch_all(&state.db)
    .await?;
    let (total,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM jobs WHERE (?1 IS NULL OR game_id = ?1)")
            .bind(game)
            .fetch_one(&state.db)
            .await?;
    Ok((rows.into_iter().map(Into::into).collect(), total))
}

pub(crate) async fn overview(
    State(state): State<AppState>,
    _s: AdminSession,
) -> AppResult<Response> {
    let counts: Vec<(String, i64)> =
        sqlx::query_as("SELECT visibility, COUNT(*) FROM games GROUP BY visibility")
            .fetch_all(&state.db)
            .await?;
    let get = |k: &str| {
        counts
            .iter()
            .find(|(v, _)| v == k)
            .map(|(_, n)| *n)
            .unwrap_or(0)
    };
    let (versions,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM versions")
        .fetch_one(&state.db)
        .await?;
    let (builds,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM builds")
        .fetch_one(&state.db)
        .await?;
    let (blob_count, blob_bytes): (i64, Option<i64>) =
        sqlx::query_as("SELECT COUNT(*), SUM(size) FROM blobs")
            .fetch_one(&state.db)
            .await?;
    let (links, auto_links, last_poll): (i64, Option<i64>, Option<String>) =
        sqlx::query_as("SELECT COUNT(*), SUM(auto_import), MAX(last_poll_at) FROM github_links")
            .fetch_one(&state.db)
            .await?;
    let (jobs, _) = recent_jobs(&state, 8, 0, None).await?;
    Ok(axum::Json(json!({
        "games": { "total": counts.iter().map(|c| c.1).sum::<i64>(), "public": get("public"), "hidden": get("hidden"), "draft": get("draft"), "earlyAccess": get("early_access") },
        "earlyAccess": { "pending": crate::early_access::pending_count(&state).await? },
        "versions": versions,
        "builds": builds,
        "storage": { "blobCount": blob_count, "blobBytes": blob_bytes.unwrap_or(0) },
        "recentJobs": jobs,
        "github": { "links": links, "autoLinks": auto_links.unwrap_or(0), "lastPollAt": last_poll },
    }))
    .into_response())
}

// ---------------------------------------------------------------------------------------------
// Einstellungen

async fn settings_json(state: &AppState) -> AppResult<Value> {
    let s = state.settings();
    let icon = get_media_opt(&state.db, s.icon_media.as_deref()).await?;
    let auth = state.effective_auth();
    Ok(json!({
        "id": s.id,
        "name": s.name,
        "description": s.description,
        "homepage": s.homepage,
        "icon": icon.as_ref().map(MediaDto::from),
        "authRequired": s.auth_required,
        "multiplayerUrl": state.effective_multiplayer(),
        "auth": auth,
        "authOverridden": state.auth_override.is_some(),
        "multiplayerOverridden": state.multiplayer_override.is_some(),
        "accessKeys": state.access_keys_enabled,
        "publicUrl": state.config.public_origin(),
        "webhookUrl": format!("{}/hooks/github", state.config.public_origin()),
    }))
}

pub(crate) async fn get_settings(
    State(state): State<AppState>,
    _s: AdminSession,
) -> AppResult<Response> {
    Ok(axum::Json(settings_json(&state).await?).into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SettingsPatch {
    id: Option<String>,
    name: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    description: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    homepage: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    icon_media_id: Option<Option<String>>,
    auth_required: Option<AuthRequired>,
    #[serde(default, deserialize_with = "double_option")]
    multiplayer_url: Option<Option<String>>,
}

pub(crate) async fn patch_settings(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    JsonBody(p): JsonBody<SettingsPatch>,
) -> AppResult<Response> {
    let mut cur = state.settings();
    let clean = |v: Option<String>| v.map(|x| x.trim().to_string()).filter(|x| !x.is_empty());
    if let Some(id) = p.id {
        let id = id.trim().to_string();
        if !is_valid_id(&id) {
            return Err(AppError::validation("ID: 1–64 Zeichen a–z, 0–9, . _ -"));
        }
        cur.id = id;
    }
    if let Some(n) = p.name {
        let n = n.trim().to_string();
        if n.is_empty() || n.chars().count() > 100 {
            return Err(AppError::validation("Name fehlt oder ist zu lang"));
        }
        cur.name = n;
    }
    if let Some(d) = p.description {
        cur.description = clean(d);
        if cur
            .description
            .as_ref()
            .is_some_and(|d| d.chars().count() > 1000)
        {
            return Err(AppError::validation("Beschreibung ist zu lang"));
        }
    }
    if let Some(h) = p.homepage {
        cur.homepage = clean(h);
        if let Some(h) = &cur.homepage {
            check_http_url("Homepage", h)?;
        }
    }
    if let Some(icon) = p.icon_media_id {
        if let Some(id) = &icon {
            if get_media(&state.db, id).await?.is_none() {
                return Err(AppError::validation("Medium nicht gefunden"));
            }
        }
        cur.icon_media = icon;
    }
    if let Some(r) = p.auth_required {
        if state.auth_override.is_some() {
            return Err(AppError::conflict(
                "Der Zugriffsschutz wird vom Host festgelegt",
            ));
        }
        if state.download_auth.is_none() && r != AuthRequired::None {
            return Err(AppError::validation(
                "Dieser Server unterstützt keine Anmeldung",
            ));
        }
        cur.auth_required = r;
    }
    if let Some(m) = p.multiplayer_url {
        if state.multiplayer_override.is_some() {
            return Err(AppError::conflict(
                "Die Multiplayer-URL wird vom Host festgelegt",
            ));
        }
        cur.multiplayer_url = clean(m);
        if let Some(u) = &cur.multiplayer_url {
            check_http_url("Multiplayer-URL", u)?;
        }
    }
    cur.updated_at = Some(util::now());
    crate::db::save_settings(&state.db, &cur).await?;
    *state.settings.write().expect("settings lock") = cur.clone();
    state
        .audit(
            s.actor(),
            "settings.update",
            None,
            serde_json::to_value(&cur)?,
            ip.to_opt_string(),
        )
        .await;
    Ok(axum::Json(settings_json(&state).await?).into_response())
}

// ---------------------------------------------------------------------------------------------
// Audit, Jobs

pub(crate) async fn audit_log(
    State(state): State<AppState>,
    _s: AdminSession,
    QueryParams(p): QueryParams<Page>,
) -> AppResult<Response> {
    #[derive(FromRow)]
    struct Row {
        id: i64,
        at: String,
        admin_id: Option<String>,
        admin_username: Option<String>,
        action: String,
        target: Option<String>,
        details: Option<String>,
        ip: Option<String>,
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, at, admin_id, admin_username, action, target, details, ip FROM audit_log ORDER BY id DESC LIMIT ? OFFSET ?",
    )
    .bind(p.limit())
    .bind(p.offset())
    .fetch_all(&state.db)
    .await?;
    let (total,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM audit_log")
        .fetch_one(&state.db)
        .await?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.id, "at": r.at, "adminId": r.admin_id, "adminUsername": r.admin_username, "action": r.action,
                "target": r.target, "details": r.details.and_then(|d| serde_json::from_str::<Value>(&d).ok()), "ip": r.ip,
            })
        })
        .collect();
    Ok(axum::Json(json!({ "items": items, "total": total })).into_response())
}

pub(crate) async fn list_jobs(
    State(state): State<AppState>,
    _s: AdminSession,
    QueryParams(p): QueryParams<Page>,
) -> AppResult<Response> {
    let (items, total) = recent_jobs(&state, p.limit(), p.offset(), p.game_id.as_deref()).await?;
    Ok(axum::Json(json!({ "items": items, "total": total })).into_response())
}

pub(crate) async fn get_job(
    State(state): State<AppState>,
    _s: AdminSession,
    PathParams(id): PathParams<String>,
) -> AppResult<Response> {
    Ok(axum::Json(crate::jobs::get_job(&state, &id).await?).into_response())
}

// ---------------------------------------------------------------------------------------------
// Speicher

pub(crate) async fn storage(
    State(state): State<AppState>,
    _s: AdminSession,
) -> AppResult<Response> {
    let (count, bytes): (i64, Option<i64>) =
        sqlx::query_as("SELECT COUNT(*), SUM(size) FROM blobs")
            .fetch_one(&state.db)
            .await?;
    let (rc, rb): (i64, Option<i64>) = sqlx::query_as(
        "SELECT COUNT(*), SUM(size) FROM blobs WHERE sha256 IN (SELECT sha256 FROM build_files UNION SELECT sha256 FROM media \
         UNION SELECT thumb_sha256 FROM media WHERE thumb_sha256 IS NOT NULL)",
    )
    .fetch_one(&state.db)
    .await?;
    let (mc, mb): (i64, Option<i64>) = sqlx::query_as("SELECT COUNT(*), SUM(size) FROM media")
        .fetch_one(&state.db)
        .await?;
    let (uc, ub): (i64, Option<i64>) =
        sqlx::query_as("SELECT COUNT(*), SUM(received) FROM uploads")
            .fetch_one(&state.db)
            .await?;
    let last_gc: Option<(String,)> =
        sqlx::query_as("SELECT value FROM settings WHERE key = 'last_gc'")
            .fetch_optional(&state.db)
            .await?;
    let bytes = bytes.unwrap_or(0);
    let rb = rb.unwrap_or(0);
    Ok(axum::Json(json!({
        "backend": state.store.backend,
        "blobCount": count, "blobBytes": bytes,
        "referencedCount": rc, "referencedBytes": rb,
        "unreferencedCount": count - rc, "unreferencedBytes": bytes - rb,
        "mediaCount": mc, "mediaBytes": mb.unwrap_or(0),
        "uploads": { "count": uc, "bytes": ub.unwrap_or(0) },
        "games": storage_per_game(&state).await?,
        "lastGc": last_gc.and_then(|v| serde_json::from_str::<Value>(&v.0).ok()),
        "gcGraceHours": state.config.gc_grace_hours,
        "gcIntervalMinutes": state.config.gc_interval_minutes,
        "retention": retention::load(&state).await?,
        "cdn": crate::cdn::status(&state).await?,
    }))
    .into_response())
}

#[derive(Deserialize)]
pub(crate) struct CdnBody {
    enabled: bool,
}

/// Download-Speicher für ein Spiel ein- oder ausschalten.
pub(crate) async fn put_cdn(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    PathParams(id): PathParams<String>,
    JsonBody(b): JsonBody<CdnBody>,
) -> AppResult<Response> {
    let r = sqlx::query("UPDATE games SET cdn = ? WHERE id = ?")
        .bind(b.enabled)
        .bind(&id)
        .execute(&state.db)
        .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::not_found("Spiel nicht gefunden"));
    }
    state
        .audit(
            s.actor(),
            "storage.cdn",
            Some(&id),
            json!({ "enabled": b.enabled }),
            ip.to_opt_string(),
        )
        .await;
    Ok(axum::Json(crate::cdn::status(&state).await?).into_response())
}

fn check_keep(keep: u32) -> AppResult<()> {
    if (1..=retention::MAX_KEEP).contains(&keep) {
        Ok(())
    } else {
        Err(AppError::validation(format!(
            "Anzahl der Versionen: 1 bis {}",
            retention::MAX_KEEP
        )))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct KeepQuery {
    keep_versions: u32,
}

/// Was mit dieser Einstellung jetzt gelöscht würde.
pub(crate) async fn retention_preview(
    State(state): State<AppState>,
    _s: AdminSession,
    QueryParams(q): QueryParams<KeepQuery>,
) -> AppResult<Response> {
    check_keep(q.keep_versions)?;
    let mut db = state.db.acquire().await?;
    let builds = retention::old_builds(&state, &mut db, q.keep_versions).await?;
    let bytes = retention::exclusive_bytes(&mut db, &builds).await?;
    Ok(axum::Json(json!({ "builds": builds, "bytes": bytes })).into_response())
}

pub(crate) async fn put_retention(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    JsonBody(r): JsonBody<Retention>,
) -> AppResult<Response> {
    check_keep(r.keep_versions)?;
    retention::save(&state, r).await?;
    state
        .audit(
            s.actor(),
            "storage.retention",
            None,
            serde_json::to_value(r)?,
            ip.to_opt_string(),
        )
        .await;
    Ok(axum::Json(r).into_response())
}

pub(crate) async fn run_gc(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
) -> AppResult<Response> {
    let res = crate::gc::run_gc(&state).await?;
    state
        .audit(
            s.actor(),
            "storage.gc",
            None,
            serde_json::to_value(&res)?,
            ip.to_opt_string(),
        )
        .await;
    Ok(axum::Json(res).into_response())
}

#[derive(Deserialize)]
pub(crate) struct BlobQuery {
    #[serde(default)]
    filename: Option<String>,
}

pub(crate) async fn download_blob(
    State(state): State<AppState>,
    _s: AdminSession,
    PathParams(sha): PathParams<String>,
    QueryParams(q): QueryParams<BlobQuery>,
    method: Method,
    headers: HeaderMap,
) -> AppResult<Response> {
    if !vibe_source_protocol::is_sha256_hex(&sha) {
        return Err(AppError::not_found("Datei nicht gefunden"));
    }
    let row: Option<(i64,)> = sqlx::query_as("SELECT size FROM blobs WHERE sha256 = ?")
        .bind(&sha)
        .fetch_optional(&state.db)
        .await?;
    let size = match row {
        Some((s,)) => s as u64,
        None => state
            .store
            .head(&sha)
            .await?
            .ok_or_else(|| AppError::not_found("Datei nicht gefunden"))?,
    };
    let name = q.filename.unwrap_or_else(|| sha.clone());
    let name = name.rsplit('/').next().unwrap_or(&name).to_string();
    crate::public::serve_blob(
        &state,
        &headers,
        &method,
        &sha,
        size,
        "application/octet-stream",
        "private, no-store",
        Some((
            header::CONTENT_DISPOSITION,
            util::content_disposition(&name),
        )),
    )
    .await
}

// ---------------------------------------------------------------------------------------------
// Zugangsschlüssel

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct KeyRow {
    id: String,
    name: String,
    prefix: String,
    created_at: String,
    last_used_at: Option<String>,
    expires_at: Option<String>,
    revoked_at: Option<String>,
}

fn key_json(k: KeyRow) -> Value {
    let now = chrono::Utc::now();
    let expired = k
        .expires_at
        .as_deref()
        .and_then(util::parse_time)
        .is_some_and(|t| t < now);
    let active = k.revoked_at.is_none() && !expired;
    let mut v = serde_json::to_value(&k).unwrap_or(Value::Null);
    v["active"] = Value::Bool(active);
    v
}

const KEY_COLS: &str = "id, name, prefix, created_at, last_used_at, expires_at, revoked_at";

fn require_keys(state: &AppState) -> AppResult<()> {
    if state.access_keys_enabled {
        Ok(())
    } else {
        Err(AppError::not_found(
            "Zugangsschlüssel sind auf diesem Server nicht aktiv",
        ))
    }
}

pub(crate) async fn list_keys(
    State(state): State<AppState>,
    _s: AdminSession,
) -> AppResult<Response> {
    require_keys(&state)?;
    let rows: Vec<KeyRow> = sqlx::query_as(&format!(
        "SELECT {KEY_COLS} FROM access_keys ORDER BY created_at DESC"
    ))
    .fetch_all(&state.db)
    .await?;
    Ok(
        axum::Json(json!({ "items": rows.into_iter().map(key_json).collect::<Vec<_>>() }))
            .into_response(),
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateKey {
    name: String,
    #[serde(default)]
    expires_at: Option<String>,
}

pub(crate) async fn create_key(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    JsonBody(b): JsonBody<CreateKey>,
) -> AppResult<Response> {
    require_keys(&state)?;
    let name = b.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(AppError::validation("Name fehlt oder ist zu lang"));
    }
    let expires_at = match b
        .expires_at
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(t) => Some(util::fmt_time(util::parse_time(t).ok_or_else(|| {
            AppError::validation("Ablaufdatum: RFC 3339 erwartet")
        })?)),
        None => None,
    };
    let key = format!("{}{}", crate::auth::ACCESS_KEY_PREFIX, util::new_token());
    let id = util::new_id();
    sqlx::query("INSERT INTO access_keys (id, name, prefix, key_hash, created_at, expires_at) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(&id)
        .bind(&name)
        .bind(&key[..12])
        .bind(util::sha256_hex(key.as_bytes()))
        .bind(util::now())
        .bind(&expires_at)
        .execute(&state.db)
        .await?;
    state
        .audit(
            s.actor(),
            "access_key.create",
            Some(&name),
            json!({ "id": id }),
            ip.to_opt_string(),
        )
        .await;
    let row: KeyRow = sqlx::query_as(&format!("SELECT {KEY_COLS} FROM access_keys WHERE id = ?"))
        .bind(&id)
        .fetch_one(&state.db)
        .await?;
    Ok((
        StatusCode::CREATED,
        axum::Json(json!({ "key": key, "accessKey": key_json(row) })),
    )
        .into_response())
}

pub(crate) async fn revoke_key(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    PathParams(id): PathParams<String>,
) -> AppResult<Response> {
    require_keys(&state)?;
    let r = sqlx::query("UPDATE access_keys SET revoked_at = COALESCE(revoked_at, ?) WHERE id = ?")
        .bind(util::now())
        .bind(&id)
        .execute(&state.db)
        .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::not_found("Schlüssel nicht gefunden"));
    }
    state
        .audit(
            s.actor(),
            "access_key.revoke",
            Some(&id),
            Value::Null,
            ip.to_opt_string(),
        )
        .await;
    let row: KeyRow = sqlx::query_as(&format!("SELECT {KEY_COLS} FROM access_keys WHERE id = ?"))
        .bind(&id)
        .fetch_one(&state.db)
        .await?;
    Ok(axum::Json(key_json(row)).into_response())
}

pub(crate) async fn delete_key(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    PathParams(id): PathParams<String>,
) -> AppResult<StatusCode> {
    require_keys(&state)?;
    let r = sqlx::query("DELETE FROM access_keys WHERE id = ?")
        .bind(&id)
        .execute(&state.db)
        .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::not_found("Schlüssel nicht gefunden"));
    }
    state
        .audit(
            s.actor(),
            "access_key.delete",
            Some(&id),
            Value::Null,
            ip.to_opt_string(),
        )
        .await;
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------------------------
// Admins

pub(crate) async fn list_admins(
    State(state): State<AppState>,
    s: AdminSession,
) -> AppResult<Response> {
    let rows: Vec<AdminRow> = sqlx::query_as(&format!(
        "SELECT {ADMIN_COLS} FROM admins ORDER BY username"
    ))
    .fetch_all(&state.db)
    .await?;
    Ok(
        axum::Json(json!({ "items": rows.iter().map(|r| r.dto(&s.admin_id)).collect::<Vec<_>>() }))
            .into_response(),
    )
}

#[derive(Deserialize)]
pub(crate) struct CreateAdmin {
    username: String,
    password: String,
}

pub(crate) async fn create_admin(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    JsonBody(b): JsonBody<CreateAdmin>,
) -> AppResult<Response> {
    let username = b.username.trim().to_string();
    check_username(&username)?;
    check_password_policy(&b.password)?;
    let hash = hash_password(b.password).await?;
    let id = util::new_id();
    sqlx::query("INSERT INTO admins (id, username, password_hash, created_at) VALUES (?, ?, ?, ?)")
        .bind(&id)
        .bind(&username)
        .bind(hash)
        .bind(util::now())
        .execute(&state.db)
        .await
        .map_err(|e| match AppError::from(e) {
            e if e.code == "conflict" => AppError::conflict("Nutzername ist bereits vergeben"),
            e => e,
        })?;
    state
        .audit(
            s.actor(),
            "admin.create",
            Some(&username),
            Value::Null,
            ip.to_opt_string(),
        )
        .await;
    let a = get_admin(&state, &id).await?;
    Ok((StatusCode::CREATED, axum::Json(a.dto(&s.admin_id))).into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ResetPassword {
    new_password: String,
    #[serde(default)]
    reset_totp: bool,
}

pub(crate) async fn reset_admin_password(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    PathParams(id): PathParams<String>,
    JsonBody(b): JsonBody<ResetPassword>,
) -> AppResult<StatusCode> {
    let a = get_admin(&state, &id).await?;
    check_password_policy(&b.new_password)?;
    let hash = hash_password(b.new_password).await?;
    sqlx::query("UPDATE admins SET password_hash = ? WHERE id = ?")
        .bind(hash)
        .bind(&id)
        .execute(&state.db)
        .await?;
    if b.reset_totp {
        sqlx::query("UPDATE admins SET totp_secret = NULL, totp_pending = NULL, totp_last_step = NULL WHERE id = ?").bind(&id).execute(&state.db).await?;
    }
    if id == s.admin_id {
        sqlx::query("DELETE FROM admin_sessions WHERE admin_id = ? AND id != ?")
            .bind(&id)
            .bind(&s.session_id)
            .execute(&state.db)
            .await?;
    } else {
        sqlx::query("DELETE FROM admin_sessions WHERE admin_id = ?")
            .bind(&id)
            .execute(&state.db)
            .await?;
    }
    state
        .audit(
            s.actor(),
            "admin.password_reset",
            Some(&a.username),
            json!({ "resetTotp": b.reset_totp }),
            ip.to_opt_string(),
        )
        .await;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn delete_admin(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    PathParams(id): PathParams<String>,
) -> AppResult<StatusCode> {
    if id == s.admin_id {
        return Err(AppError::forbidden("Du kannst dich nicht selbst löschen"));
    }
    let a = get_admin(&state, &id).await?;
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM admins")
        .fetch_one(&state.db)
        .await?;
    if count <= 1 {
        return Err(AppError::forbidden(
            "Der letzte Admin kann nicht gelöscht werden",
        ));
    }
    sqlx::query("DELETE FROM admins WHERE id = ?")
        .bind(&id)
        .execute(&state.db)
        .await?;
    state
        .audit(
            s.actor(),
            "admin.delete",
            Some(&a.username),
            Value::Null,
            ip.to_opt_string(),
        )
        .await;
    Ok(StatusCode::NO_CONTENT)
}
