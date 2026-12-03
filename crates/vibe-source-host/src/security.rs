//! Globale Middleware: Sicherheits-Header, CSRF-Prüfung für `/admin/api`, Katalog-Invalidierung.

use axum::extract::{Request, State};
use axum::http::{header, HeaderValue};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::admin::session::{csrf_error, csrf_ok, is_mutating};
use crate::error::AppError;
use crate::state::AppState;

/// Content-Security-Policy der Admin-UI.
pub const ADMIN_CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; \
     font-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'; object-src 'none'";

pub(crate) async fn global(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let is_admin = path == "/admin" || path.starts_with("/admin/");
    let is_admin_api = path.starts_with("/admin/api/");
    let mutating = is_mutating(req.method());
    if is_admin_api && mutating && !csrf_ok(req.headers()) {
        return csrf_error();
    }
    let mut res = next.run(req).await;
    if is_admin_api && mutating && (res.status().is_success() || res.status().is_redirection()) {
        state.invalidate_catalog();
    }
    let h = res.headers_mut();
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    if is_admin {
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(ADMIN_CSP),
        );
        h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
        h.insert(
            "cross-origin-opener-policy",
            HeaderValue::from_static("same-origin"),
        );
        if is_admin_api && !h.contains_key(header::CACHE_CONTROL) {
            h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        }
    }
    if state.config.secure_cookies() {
        h.insert(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=31536000"),
        );
    }
    res
}

pub(crate) async fn not_found() -> Response {
    AppError::not_found("Nicht gefunden").into_response()
}
