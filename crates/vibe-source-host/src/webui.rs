//! Auslieferung der Admin-Web-UI unter `/admin/` (SPA-Fallback auf `index.html`).

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{header, Method, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{any, get};
use axum::Router;

use crate::error::AppError;
use crate::state::AppState;

/// Quelle der Admin-UI-Dateien (z. B. per `rust-embed` eingebettet oder aus einem Verzeichnis).
pub trait AdminUiAssets: Send + Sync + 'static {
    /// Datei relativ zur UI-Wurzel (`index.html`, `assets/index-abc.js`).
    fn get(&self, path: &str) -> Option<Cow<'static, [u8]>>;
}

/// Admin-UI aus einem Verzeichnis (`ADMIN_UI_DIR`).
pub struct DirAssets(pub PathBuf);

impl AdminUiAssets for DirAssets {
    fn get(&self, path: &str) -> Option<Cow<'static, [u8]>> {
        let p = vibe_source_protocol::join_safe(&self.0, path).ok()?;
        std::fs::read(p).ok().map(Cow::Owned)
    }
}

pub(crate) fn routes(state: AppState) -> Router {
    Router::new()
        .route("/admin", get(|| async { Redirect::permanent("/admin/") }))
        .route("/admin/", any(serve))
        .route("/admin/{*path}", any(serve))
        .with_state(state)
}

const PLACEHOLDER: &str = "<!doctype html><html lang=\"de\"><meta charset=\"utf-8\"><title>Admin</title>\
<body style=\"font-family:system-ui;margin:4rem auto;max-width:36rem;line-height:1.5\"><h1>Admin-UI nicht verfügbar</h1>\
<p>Dieser Server wurde ohne eingebettete Admin-Oberfläche gebaut. Setze <code>ADMIN_UI_DIR</code> auf das Verzeichnis \
<code>admin-ui/dist</code> oder baue mit dem Feature <code>embed-admin-ui</code>. Die Admin-API unter <code>/admin/api/</code> \
ist trotzdem verfügbar.</p></body></html>";

async fn serve(State(state): State<AppState>, req: Request) -> Response {
    let path = req
        .uri()
        .path()
        .strip_prefix("/admin/")
        .unwrap_or("")
        .to_string();
    if path == "api" || path.starts_with("api/") {
        return AppError::not_found("Unbekannter API-Endpunkt").into_response();
    }
    if req.method() != Method::GET && req.method() != Method::HEAD {
        return AppError::new(
            StatusCode::METHOD_NOT_ALLOWED,
            "method_not_allowed",
            "Methode nicht erlaubt",
        )
        .into_response();
    }
    let Some(assets) = state.admin_ui.as_ref() else {
        return (
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            PLACEHOLDER,
        )
            .into_response();
    };
    let path = percent_encoding::percent_decode_str(&path)
        .decode_utf8_lossy()
        .to_string();
    if !path.is_empty() {
        if let Some(data) = assets.get(&path) {
            let mime = mime_guess::from_path(&path).first_or_octet_stream();
            let cache = if path.starts_with("assets/") {
                "public, max-age=31536000, immutable"
            } else {
                "no-cache"
            };
            return (
                [
                    (header::CONTENT_TYPE, mime.as_ref().to_string()),
                    (header::CACHE_CONTROL, cache.to_string()),
                ],
                data.into_owned(),
            )
                .into_response();
        }
        // Fehlende Dateien mit Endung (Assets) sind echte 404 – alles andere ist eine SPA-Route
        let last = path.rsplit('/').next().unwrap_or("");
        if last.contains('.') {
            return (StatusCode::NOT_FOUND, "Nicht gefunden").into_response();
        }
    }
    match assets.get("index.html") {
        Some(html) => (
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                (header::CACHE_CONTROL, "no-cache"),
            ],
            html.into_owned(),
        )
            .into_response(),
        None => (
            StatusCode::NOT_FOUND,
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            PLACEHOLDER,
        )
            .into_response(),
    }
}

/// Wählt die UI-Quelle: Verzeichnis (falls konfiguriert) vor eingebetteten Dateien.
pub(crate) fn resolve(
    dir: Option<PathBuf>,
    embedded: Option<Arc<dyn AdminUiAssets>>,
) -> Option<Arc<dyn AdminUiAssets>> {
    match dir {
        Some(d) => {
            if !d.join("index.html").exists() {
                tracing::warn!("ADMIN_UI_DIR {} enthält keine index.html", d.display());
            }
            Some(Arc::new(DirAssets(d)))
        }
        None => embedded,
    }
}
