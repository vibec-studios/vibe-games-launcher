//! Öffentliche Endpunkte gemäß PROTOCOL.md.

use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use serde_json::json;

use crate::auth::{check_access, is_protected, Resource};
use crate::catalog;
use crate::error::{AppError, AppResult};
use crate::range::{parse_range, RangeResult};
use crate::state::{AppState, CachedDoc};
use crate::util::{ClientIp, PathParams};

pub fn routes(state: AppState) -> Router {
    Router::new()
        .route("/source.json", get(source_json))
        .route("/games/{id}/manifest.json", get(manifest_json))
        .route("/files/{sha}", get(get_file).head(head_file))
        .route("/media/{name}", get(get_media).head(get_media))
        .route("/health", get(health))
        .with_state(state)
}

fn if_none_match(headers: &HeaderMap, etag: &str) -> bool {
    headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| {
            v.split(',').any(|t| {
                let t = t.trim();
                t == "*" || t.trim_start_matches("W/") == etag
            })
        })
}

fn json_doc(headers: &HeaderMap, doc: CachedDoc, private: bool) -> Response {
    let cache = if private {
        "private, no-cache"
    } else {
        "public, no-cache"
    };
    if if_none_match(headers, &doc.etag) {
        return (
            StatusCode::NOT_MODIFIED,
            [
                (header::ETAG, doc.etag.as_str()),
                (header::CACHE_CONTROL, cache),
            ],
        )
            .into_response();
    }
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/json; charset=utf-8"),
            (header::ETAG, doc.etag.as_str()),
            (header::CACHE_CONTROL, cache),
        ],
        doc.body,
    )
        .into_response()
}

async fn source_json(
    State(state): State<AppState>,
    ip: ClientIp,
    headers: HeaderMap,
) -> AppResult<Response> {
    // Freigeschaltete Early-Access-Spiele des Anfragenden (persönliches source.json)
    let extra = crate::early_access::catalog_extra(&state, &headers, &ip).await?;
    let key = if extra.is_empty() {
        "source".to_string()
    } else {
        format!("source:ea:{}", extra.join(","))
    };
    let s = state.clone();
    let personal = !extra.is_empty();
    let doc = catalog::cached(&state, &key, || async move {
        catalog::build_source_index(&s, &extra).await.map(Some)
    })
    .await?
    .ok_or_else(|| AppError::internal("source.json fehlt"))?;
    let mut res = json_doc(&headers, doc, personal);
    if state.download_auth.is_some() {
        res.headers_mut()
            .insert(header::VARY, HeaderValue::from_static("Authorization"));
    }
    Ok(res)
}

/// Sichtbarkeit eines Spiels (`None` = gibt es nicht).
async fn game_visibility(state: &AppState, id: &str) -> AppResult<Option<String>> {
    let row: Option<(String,)> = sqlx::query_as("SELECT visibility FROM games WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    Ok(row.map(|r| r.0))
}

async fn manifest_json(
    State(state): State<AppState>,
    PathParams(id): PathParams<String>,
    ip: ClientIp,
    headers: HeaderMap,
) -> AppResult<Response> {
    if !vibe_source_protocol::is_valid_id(&id) {
        return Err(AppError::not_found("Spiel nicht gefunden"));
    }
    let principal =
        check_access(&state, &headers, ip.0, Resource::Manifest { game_id: &id }).await?;
    let early =
        game_visibility(&state, &id).await?.as_deref() == Some(crate::early_access::VISIBILITY);
    if early && !is_admin(&state, &headers).await {
        let principal = match principal {
            Some(p) => Some(p),
            None => {
                crate::auth::optional_principal(
                    &state,
                    &headers,
                    ip.0,
                    Resource::Manifest { game_id: &id },
                )
                .await
            }
        };
        let Some(p) = principal else {
            return Err(AppError::auth_required());
        };
        if !crate::early_access::is_member(&state, &p.id, &id).await? {
            return Err(AppError::not_found("Spiel nicht gefunden"));
        }
    }
    let s = state.clone();
    let gid = id.clone();
    let doc = catalog::cached(&state, &format!("manifest:{id}"), || async move {
        catalog::build_manifest(&s, &gid).await
    })
    .await?
    .ok_or_else(|| AppError::not_found("Spiel nicht gefunden"))?;
    Ok(json_doc(
        &headers,
        doc,
        early || is_protected(&state, Resource::Manifest { game_id: &id }),
    ))
}

async fn is_admin(state: &AppState, headers: &HeaderMap) -> bool {
    crate::admin::session::session_from_headers(state, headers)
        .await
        .is_some()
}

/// Darf diese Datei ausgeliefert werden? Teil eines veröffentlichten Builds eines öffentlichen oder
/// versteckten Spiels – oder eines Early-Access-Spiels, für das `principal` freigeschaltet ist.
async fn file_allowed(state: &AppState, sha: &str, principal: Option<&str>) -> AppResult<bool> {
    let row: Option<(i64,)> = sqlx::query_as(&format!(
        "SELECT 1 FROM build_files f JOIN builds b ON b.id = f.build_id JOIN versions v ON v.id = b.version_id \
         JOIN games g ON g.id = v.game_id WHERE f.sha256 = ? AND v.published = 1 \
         AND (g.visibility IN ('public', 'hidden') OR (g.visibility = 'early_access' AND {})) LIMIT 1",
        crate::early_access::MEMBER_OF_GAME_SQL
    ))
    .bind(sha)
    .bind(principal)
    .fetch_optional(&state.db)
    .await?;
    Ok(row.is_some())
}

async fn blob_size(state: &AppState, sha: &str) -> AppResult<u64> {
    let row: Option<(i64,)> = sqlx::query_as("SELECT size FROM blobs WHERE sha256 = ?")
        .bind(sha)
        .fetch_optional(&state.db)
        .await?;
    match row {
        Some((s,)) => Ok(s as u64),
        None => state
            .store
            .head(sha)
            .await?
            .ok_or_else(|| AppError::not_found("Datei nicht gefunden")),
    }
}

/// Gemeinsame Prüfung für `/files/<sha>`.
async fn file_preflight(
    state: &AppState,
    headers: &HeaderMap,
    ip: ClientIp,
    sha: &str,
) -> AppResult<u64> {
    if !vibe_source_protocol::is_sha256_hex(sha) {
        return Err(AppError::not_found("Datei nicht gefunden"));
    }
    let principal = check_access(state, headers, ip.0, Resource::File { sha256: sha }).await?;
    if !file_allowed(state, sha, None).await? && !is_admin(state, headers).await {
        let principal = match principal {
            Some(p) => Some(p),
            None => {
                crate::auth::optional_principal(
                    state,
                    headers,
                    ip.0,
                    Resource::File { sha256: sha },
                )
                .await
            }
        };
        let id = principal.as_ref().map(|p| p.id.as_str());
        if id.is_none() || !file_allowed(state, sha, id).await? {
            return Err(AppError::not_found("Datei nicht gefunden"));
        }
    }
    blob_size(state, sha).await
}

/// Liefert einen Blob mit Range-Unterstützung aus.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn serve_blob(
    state: &AppState,
    headers: &HeaderMap,
    method: &Method,
    sha: &str,
    size: u64,
    content_type: &str,
    cache_control: &str,
    extra: Option<(header::HeaderName, String)>,
) -> AppResult<Response> {
    let etag = format!("\"{sha}\"");
    if if_none_match(headers, &etag) {
        return Ok((
            StatusCode::NOT_MODIFIED,
            [
                (header::ETAG, etag.as_str()),
                (header::CACHE_CONTROL, cache_control),
            ],
        )
            .into_response());
    }
    let range_header = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    // If-Range: Bereich nur, wenn der ETag passt
    let range_header = match headers.get(header::IF_RANGE).and_then(|v| v.to_str().ok()) {
        Some(ir) if ir.trim() != etag => None,
        _ => range_header,
    };
    let range = parse_range(range_header, size);
    let mut builder = Response::builder()
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::ETAG, &etag)
        .header(header::CACHE_CONTROL, cache_control)
        .header(header::CONTENT_TYPE, content_type);
    if let Some((k, v)) = extra {
        builder = builder.header(k, v);
    }
    let (status, span) = match range {
        RangeResult::Unsatisfiable => {
            let mut e = AppError::new(
                StatusCode::RANGE_NOT_SATISFIABLE,
                "range_not_satisfiable",
                "Ungültiger Bereich",
            )
            .into_response();
            e.headers_mut().insert(
                header::CONTENT_RANGE,
                HeaderValue::from_str(&format!("bytes */{size}")).expect("ascii"),
            );
            e.headers_mut()
                .insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
            return Ok(e);
        }
        RangeResult::Full => (StatusCode::OK, None),
        RangeResult::Partial(r) => {
            builder = builder.header(
                header::CONTENT_RANGE,
                format!("bytes {}-{}/{}", r.start, r.end - 1, size),
            );
            (StatusCode::PARTIAL_CONTENT, Some(r))
        }
    };
    let len = span.as_ref().map_or(size, |r| r.end - r.start);
    builder = builder.status(status).header(header::CONTENT_LENGTH, len);
    let body = if method == Method::HEAD || len == 0 {
        Body::empty()
    } else {
        Body::from_stream(state.store.get_stream(sha, span).await?)
    };
    builder.body(body).map_err(AppError::internal)
}

async fn get_file(
    State(state): State<AppState>,
    PathParams(sha): PathParams<String>,
    ip: ClientIp,
    method: Method,
    headers: HeaderMap,
) -> AppResult<Response> {
    let size = file_preflight(&state, &headers, ip.clone(), &sha).await?;
    if method == Method::GET {
        if let Some(link) = crate::cdn::link(&state, &headers, &ip, &sha, size).await {
            return Ok((
                StatusCode::TEMPORARY_REDIRECT,
                [
                    (header::LOCATION, link.as_str()),
                    (header::CACHE_CONTROL, "no-store"),
                ],
            )
                .into_response());
        }
    }
    let cc = if is_protected(&state, Resource::File { sha256: &sha }) {
        "private, max-age=31536000, immutable"
    } else {
        "public, max-age=31536000, immutable"
    };
    serve_blob(
        &state,
        &headers,
        &method,
        &sha,
        size,
        "application/octet-stream",
        cc,
        None,
    )
    .await
}

async fn head_file(
    state: State<AppState>,
    sha: PathParams<String>,
    ip: ClientIp,
    headers: HeaderMap,
) -> AppResult<Response> {
    get_file(state, sha, ip, Method::HEAD, headers).await
}

pub(crate) fn mime_for_ext(ext: &str) -> &'static str {
    match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => "application/octet-stream",
    }
}

async fn get_media(
    State(state): State<AppState>,
    PathParams(name): PathParams<String>,
    ip: ClientIp,
    method: Method,
    headers: HeaderMap,
) -> AppResult<Response> {
    let Some((sha, ext)) = name.split_once('.') else {
        return Err(AppError::not_found("Medium nicht gefunden"));
    };
    if !vibe_source_protocol::is_sha256_hex(sha) {
        return Err(AppError::not_found("Medium nicht gefunden"));
    }
    check_access(&state, &headers, ip.0, Resource::Media { name: &name }).await?;
    let known: Option<(i64,)> = sqlx::query_as(
        "SELECT 1 FROM media WHERE (sha256 = ?1 AND ext = ?2) OR (thumb_sha256 = ?1 AND thumb_ext = ?2) LIMIT 1",
    )
    .bind(sha)
    .bind(ext)
    .fetch_optional(&state.db)
    .await?;
    if known.is_none() {
        return Err(AppError::not_found("Medium nicht gefunden"));
    }
    let size = blob_size(&state, sha).await?;
    let cc = if is_protected(&state, Resource::Media { name: &name }) {
        "private, max-age=31536000, immutable"
    } else {
        "public, max-age=31536000, immutable"
    };
    serve_blob(
        &state,
        &headers,
        &method,
        sha,
        size,
        mime_for_ext(ext),
        cc,
        None,
    )
    .await
}

async fn health(State(state): State<AppState>) -> Response {
    let db_ok = sqlx::query("SELECT 1").execute(&state.db).await.is_ok();
    let status = if db_ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        axum::Json(
            json!({ "status": if db_ok { "ok" } else { "unavailable" }, "version": state.version }),
        ),
    )
        .into_response()
}
