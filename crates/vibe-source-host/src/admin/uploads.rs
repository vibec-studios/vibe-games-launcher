//! Gestückelte Uploads (`/admin/api/uploads`) und Medien-Upload (`/admin/api/media`).

use std::io::SeekFrom;
use std::path::PathBuf;

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::FromRow;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

use crate::admin::session::AdminSession;
use crate::error::{AppError, AppResult};
use crate::media::store_image;
use crate::model::{get_media, MediaDto};
use crate::state::AppState;
use crate::util::{self, ClientIp, JsonBody, PathParams, QueryParams};

pub(crate) fn upload_path(state: &AppState, id: &str) -> PathBuf {
    state.tmp_dir().join("uploads").join(format!("{id}.part"))
}

/// Entfernt Upload-Datei und -Eintrag.
pub(crate) async fn delete_upload(state: &AppState, id: &str) {
    let _ = tokio::fs::remove_file(upload_path(state, id)).await;
    let _ = sqlx::query("DELETE FROM uploads WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await;
    state
        .upload_locks
        .lock()
        .expect("upload lock map")
        .remove(id);
}

/// Löscht Uploads, die seit 24 h nicht mehr angefasst wurden.
pub(crate) async fn cleanup_stale_uploads(state: &AppState) {
    let cutoff = util::fmt_time(chrono::Utc::now() - chrono::Duration::hours(24));
    let ids: Vec<(String,)> = sqlx::query_as("SELECT id FROM uploads WHERE updated_at < ?")
        .bind(cutoff)
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();
    for (id,) in ids {
        // Nicht löschen, solange ein Job den Upload verwendet
        let in_use: Option<(i64,)> = sqlx::query_as(
            "SELECT 1 FROM jobs WHERE status IN ('queued','running') AND params LIKE ?",
        )
        .bind(format!("%{id}%"))
        .fetch_optional(&state.db)
        .await
        .unwrap_or(None);
        if in_use.is_none() {
            delete_upload(state, &id).await;
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub(crate) struct UploadRow {
    pub id: String,
    pub kind: String,
    pub filename: String,
    pub size: i64,
    pub received: i64,
    pub status: String,
    pub sha256: Option<String>,
    pub media_id: Option<String>,
    pub created_at: String,
}

const UPLOAD_COLS: &str =
    "id, kind, filename, size, received, status, sha256, media_id, created_at";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UploadDto {
    id: String,
    kind: String,
    filename: String,
    size: i64,
    received: i64,
    status: String,
    sha256: Option<String>,
    chunk_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    media: Option<MediaDto>,
    created_at: String,
}

async fn dto(state: &AppState, r: UploadRow) -> AppResult<UploadDto> {
    let media = match &r.media_id {
        Some(id) => get_media(&state.db, id).await?.as_ref().map(MediaDto::from),
        None => None,
    };
    Ok(UploadDto {
        id: r.id,
        kind: r.kind,
        filename: r.filename,
        size: r.size,
        received: r.received,
        status: r.status,
        sha256: r.sha256,
        chunk_bytes: state.config.upload_chunk_bytes,
        media,
        created_at: r.created_at,
    })
}

async fn get_row(state: &AppState, id: &str) -> AppResult<UploadRow> {
    sqlx::query_as::<_, UploadRow>(&format!("SELECT {UPLOAD_COLS} FROM uploads WHERE id = ?"))
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| AppError::not_found("Upload nicht gefunden"))
}

#[derive(Deserialize)]
pub(crate) struct CreateUpload {
    kind: String,
    filename: String,
    size: u64,
}

pub(crate) async fn create(
    State(state): State<AppState>,
    s: AdminSession,
    JsonBody(body): JsonBody<CreateUpload>,
) -> AppResult<Response> {
    let limit = match body.kind.as_str() {
        "build" => state.config.max_upload_bytes,
        "media" => state.config.max_media_bytes,
        _ => return Err(AppError::validation("kind muss `build` oder `media` sein")),
    };
    // Spiele enthalten durchaus leere Dateien (z. B. `.gdignore`), leere Bilder sind immer ein Fehler
    if body.size == 0 && body.kind == "media" {
        return Err(AppError::validation("Leere Datei"));
    }
    if body.size > limit {
        return Err(AppError::too_large(format!(
            "Datei ist größer als das Limit von {} MB",
            limit >> 20
        )));
    }
    let filename: String = body
        .filename
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(255)
        .collect();
    if filename.is_empty() {
        return Err(AppError::validation("Dateiname fehlt"));
    }
    let id = util::new_id();
    let path = upload_path(&state, &id);
    tokio::fs::create_dir_all(path.parent().expect("parent")).await?;
    tokio::fs::File::create(&path).await?;
    let now = util::now();
    sqlx::query(
        "INSERT INTO uploads (id, kind, filename, size, received, status, created_by, created_at, updated_at) VALUES (?, ?, ?, ?, 0, 'uploading', ?, ?, ?)",
    )
    .bind(&id)
    .bind(&body.kind)
    .bind(&filename)
    .bind(body.size as i64)
    .bind(&s.admin_id)
    .bind(&now)
    .bind(&now)
    .execute(&state.db)
    .await?;
    let row = get_row(&state, &id).await?;
    Ok((StatusCode::CREATED, axum::Json(dto(&state, row).await?)).into_response())
}

pub(crate) async fn get(
    State(state): State<AppState>,
    _s: AdminSession,
    PathParams(id): PathParams<String>,
) -> AppResult<Response> {
    let row = get_row(&state, &id).await?;
    Ok(axum::Json(dto(&state, row).await?).into_response())
}

#[derive(Deserialize)]
pub(crate) struct ChunkQuery {
    offset: u64,
}

pub(crate) async fn put_chunk(
    State(state): State<AppState>,
    _s: AdminSession,
    PathParams(id): PathParams<String>,
    QueryParams(q): QueryParams<ChunkQuery>,
    body: Body,
) -> AppResult<Response> {
    let lock = state.upload_lock(&id);
    let _guard = lock
        .try_lock()
        .map_err(|_| AppError::conflict("Für diesen Upload läuft bereits ein Stück"))?;
    let row = get_row(&state, &id).await?;
    if row.status != "uploading" {
        return Err(AppError::conflict("Upload ist bereits abgeschlossen"));
    }
    if q.offset != row.received as u64 {
        return Err(AppError::conflict(format!(
            "Falscher Offset – erwartet {}",
            row.received
        )));
    }
    let max_chunk = state.config.upload_chunk_bytes;
    let remaining = (row.size - row.received) as u64;
    let path = upload_path(&state, &id);
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .await
        .map_err(|_| AppError::not_found("Upload-Datei fehlt"))?;
    file.seek(SeekFrom::Start(q.offset)).await?;
    let mut written: u64 = 0;
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let chunk =
            chunk.map_err(|e| AppError::bad_request(format!("Übertragung abgebrochen: {e}")))?;
        written += chunk.len() as u64;
        if written > max_chunk {
            return Err(AppError::too_large(format!(
                "Ein Stück darf höchstens {} MB groß sein",
                max_chunk >> 20
            )));
        }
        if written > remaining {
            return Err(AppError::too_large("Mehr Daten als angekündigt"));
        }
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    let received = q.offset + written;
    sqlx::query("UPDATE uploads SET received = ?, updated_at = ? WHERE id = ?")
        .bind(received as i64)
        .bind(util::now())
        .bind(&id)
        .execute(&state.db)
        .await?;
    let row = get_row(&state, &id).await?;
    Ok(axum::Json(dto(&state, row).await?).into_response())
}

#[derive(Deserialize, Default)]
pub(crate) struct CompleteBody {
    #[serde(default)]
    sha256: Option<String>,
}

pub(crate) async fn complete(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    PathParams(id): PathParams<String>,
    raw: Bytes,
) -> AppResult<Response> {
    let body: CompleteBody = if raw.iter().all(|b| b.is_ascii_whitespace()) {
        CompleteBody::default()
    } else {
        serde_json::from_slice(&raw)
            .map_err(|e| AppError::bad_request(format!("Ungültiger JSON-Body: {e}")))?
    };
    let lock = state.upload_lock(&id);
    let _guard = lock.lock().await;
    let row = get_row(&state, &id).await?;
    if row.status == "complete" {
        return Ok(axum::Json(dto(&state, row).await?).into_response());
    }
    if row.received != row.size {
        return Err(AppError::conflict(format!(
            "Upload unvollständig ({} von {} Bytes)",
            row.received, row.size
        )));
    }
    let path = upload_path(&state, &id);
    let p = path.clone();
    let sha = tokio::task::spawn_blocking(move || -> std::io::Result<String> {
        use sha2::Digest;
        use std::io::Read;
        let mut f = std::fs::File::open(&p)?;
        let mut h = sha2::Sha256::new();
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
        }
        Ok(hex::encode(h.finalize()))
    })
    .await
    .map_err(AppError::internal)??;
    if let Some(expected) = body
        .sha256
        .as_deref()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
    {
        if expected != sha {
            return Err(AppError::validation(format!(
                "SHA-256 stimmt nicht überein (Server: {sha})"
            )));
        }
    }
    let mut media_id = None;
    if row.kind == "media" {
        let data = tokio::fs::read(&path).await?;
        let m = store_image(&state, Bytes::from(data)).await?;
        let _ = tokio::fs::remove_file(&path).await;
        media_id = Some(m.id);
    }
    sqlx::query("UPDATE uploads SET status = 'complete', sha256 = ?, media_id = ?, updated_at = ? WHERE id = ?")
        .bind(&sha)
        .bind(&media_id)
        .bind(util::now())
        .bind(&id)
        .execute(&state.db)
        .await?;
    state
        .audit(
            s.actor(),
            "upload.complete",
            Some(&row.filename),
            json!({ "id": id, "size": row.size, "sha256": sha }),
            ip.to_opt_string(),
        )
        .await;
    let row = get_row(&state, &id).await?;
    Ok(axum::Json(dto(&state, row).await?).into_response())
}

pub(crate) async fn delete(
    State(state): State<AppState>,
    _s: AdminSession,
    PathParams(id): PathParams<String>,
) -> AppResult<StatusCode> {
    get_row(&state, &id).await?;
    delete_upload(&state, &id).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub(crate) struct MediaQuery {
    #[serde(default)]
    filename: Option<String>,
}

pub(crate) async fn upload_media(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    QueryParams(q): QueryParams<MediaQuery>,
    body: Bytes,
) -> AppResult<Response> {
    if body.is_empty() {
        return Err(AppError::validation("Leerer Body"));
    }
    let m = store_image(&state, body).await?;
    state
        .audit(
            s.actor(),
            "media.upload",
            q.filename.as_deref(),
            json!({ "id": m.id, "size": m.size }),
            ip.to_opt_string(),
        )
        .await;
    Ok((StatusCode::CREATED, axum::Json(MediaDto::from(&m))).into_response())
}

pub(crate) async fn get_media_handler(
    State(state): State<AppState>,
    _s: AdminSession,
    PathParams(id): PathParams<String>,
) -> AppResult<Response> {
    let m = get_media(&state.db, &id)
        .await?
        .ok_or_else(|| AppError::not_found("Medium nicht gefunden"))?;
    Ok(axum::Json(MediaDto::from(&m)).into_response())
}
