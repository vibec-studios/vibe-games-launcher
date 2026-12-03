//! Admin-Anmeldung: Argon2id-Passwörter, Sitzungs-Cookies, CSRF-Header, Login-Rate-Limit, TOTP-2FA,
//! sowie der öffentliche Extraktor [`AdminSession`] und der Layer [`RequireAdminLayer`].

use std::convert::Infallible;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use argon2::password_hash::{
    rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString,
};
use argon2::Argon2;
use axum::body::Body;
use axum::extract::{FromRequestParts, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, HeaderValue, Method, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::FromRow;
use totp_rs::{Algorithm, Secret, TOTP};
use tower::{Layer, Service};

use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::util::{self, ClientIp, JsonBody};

/// Name des Sitzungs-Cookies.
pub const SESSION_COOKIE: &str = "vibe_admin_session";
/// Header, den mutierende Admin-Requests tragen müssen (CSRF-Schutz).
pub const CSRF_HEADER: &str = "x-vibe-admin";
/// Mindestlänge für Admin-Passwörter.
pub const MIN_PASSWORD_LEN: usize = 10;

const SESSION_DAYS: i64 = 30;
const IDLE_DAYS: i64 = 7;

/// Angemeldeter Admin. Als Extraktor nutzbar in beliebigen Routern (unabhängig vom State-Typ), sofern
/// davor [`RequireAdminLayer`] (bzw. [`crate::SourceHost::require_admin`]) läuft – sonst `401`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminSession {
    pub admin_id: String,
    pub username: String,
    pub session_id: String,
}

impl AdminSession {
    pub(crate) fn actor(&self) -> Option<(&str, &str)> {
        Some((self.admin_id.as_str(), self.username.as_str()))
    }
}

impl<S: Send + Sync> FromRequestParts<S> for AdminSession {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<AdminSession>()
            .cloned()
            .ok_or_else(AppError::admin_required)
    }
}

pub(crate) fn hash_token(token: &str) -> String {
    util::sha256_hex(token.as_bytes())
}

/// Löst die Sitzung aus dem Cookie auf (aktualisiert `last_used_at` höchstens minütlich).
pub async fn session_from_headers(state: &AppState, headers: &HeaderMap) -> Option<AdminSession> {
    let token = util::get_cookie(headers, SESSION_COOKIE)?;
    if token.len() < 20 || token.len() > 128 {
        return None;
    }
    let now = chrono::Utc::now();
    let row: Option<(String, String, String, String)> = sqlx::query_as(
        "SELECT s.id, s.admin_id, a.username, s.last_used_at FROM admin_sessions s JOIN admins a ON a.id = s.admin_id \
         WHERE s.token_hash = ? AND s.expires_at > ?",
    )
    .bind(hash_token(token))
    .bind(util::fmt_time(now))
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();
    let (sid, admin_id, username, last_used) = row?;
    let last = util::parse_time(&last_used).unwrap_or(now);
    if now - last > chrono::Duration::days(IDLE_DAYS) {
        let _ = sqlx::query("DELETE FROM admin_sessions WHERE id = ?")
            .bind(&sid)
            .execute(&state.db)
            .await;
        return None;
    }
    if now - last > chrono::Duration::seconds(60) {
        let _ = sqlx::query("UPDATE admin_sessions SET last_used_at = ? WHERE id = ?")
            .bind(util::fmt_time(now))
            .bind(&sid)
            .execute(&state.db)
            .await;
    }
    Some(AdminSession {
        admin_id,
        username,
        session_id: sid,
    })
}

pub(crate) fn is_mutating(m: &Method) -> bool {
    !matches!(*m, Method::GET | Method::HEAD | Method::OPTIONS)
}

pub(crate) fn csrf_ok(headers: &HeaderMap) -> bool {
    headers
        .get(CSRF_HEADER)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim() == "1")
}

pub(crate) fn csrf_error() -> Response {
    AppError::new(
        StatusCode::FORBIDDEN,
        "csrf_failed",
        "Header `X-Vibe-Admin: 1` fehlt",
    )
    .into_response()
}

/// Tower-Layer: verlangt eine gültige Admin-Sitzung (und bei mutierenden Requests den CSRF-Header) und legt
/// [`AdminSession`] in die Request-Extensions. Funktioniert mit Routern beliebigen State-Typs.
#[derive(Clone)]
pub struct RequireAdminLayer {
    pub(crate) state: AppState,
}

impl<S> Layer<S> for RequireAdminLayer {
    type Service = RequireAdmin<S>;
    fn layer(&self, inner: S) -> Self::Service {
        RequireAdmin {
            inner,
            state: self.state.clone(),
        }
    }
}

/// Service von [`RequireAdminLayer`].
#[derive(Clone)]
pub struct RequireAdmin<S> {
    inner: S,
    state: AppState,
}

impl<S> Service<Request<Body>> for RequireAdmin<S>
where
    S: Service<Request<Body>, Response = Response, Error = Infallible> + Clone + Send + 'static,
    S::Future: Send + 'static,
{
    type Response = Response;
    type Error = Infallible;
    type Future = Pin<Box<dyn Future<Output = Result<Response, Infallible>> + Send>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, mut req: Request<Body>) -> Self::Future {
        let clone = self.inner.clone();
        let mut inner = std::mem::replace(&mut self.inner, clone);
        let state = self.state.clone();
        Box::pin(async move {
            if is_mutating(req.method()) && !csrf_ok(req.headers()) {
                return Ok(csrf_error());
            }
            match session_from_headers(&state, req.headers()).await {
                Some(s) => {
                    req.extensions_mut().insert(s);
                    inner.call(req).await
                }
                None => Ok(AppError::admin_required().into_response()),
            }
        })
    }
}

// ---------------------------------------------------------------------------------------------
// Passwörter

pub(crate) async fn hash_password(password: String) -> AppResult<String> {
    tokio::task::spawn_blocking(move || {
        let salt = SaltString::generate(&mut OsRng);
        Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map(|h| h.to_string())
    })
    .await
    .map_err(AppError::internal)?
    .map_err(AppError::internal)
}

pub(crate) async fn verify_password(password: String, hash: Option<String>) -> bool {
    tokio::task::spawn_blocking(move || {
        // Ohne Hash trotzdem rechnen (gleiche Laufzeit, keine Nutzer-Aufzählung)
        static DUMMY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        let hash = hash.unwrap_or_else(|| {
            DUMMY
                .get_or_init(|| {
                    let salt = SaltString::generate(&mut OsRng);
                    Argon2::default()
                        .hash_password(b"dummy-password-for-timing", &salt)
                        .map(|h| h.to_string())
                        .unwrap_or_default()
                })
                .clone()
        });
        PasswordHash::new(&hash)
            .map(|h| {
                Argon2::default()
                    .verify_password(password.as_bytes(), &h)
                    .is_ok()
            })
            .unwrap_or(false)
    })
    .await
    .unwrap_or(false)
}

pub(crate) fn check_password_policy(pw: &str) -> AppResult<()> {
    if pw.chars().count() < MIN_PASSWORD_LEN {
        return Err(AppError::validation(format!(
            "Passwort muss mindestens {MIN_PASSWORD_LEN} Zeichen haben"
        )));
    }
    if pw.len() > 1024 {
        return Err(AppError::validation("Passwort ist zu lang"));
    }
    Ok(())
}

pub(crate) fn check_username(u: &str) -> AppResult<()> {
    let ok = (3..=32).contains(&u.chars().count())
        && u.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && u.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'));
    if ok {
        Ok(())
    } else {
        Err(AppError::validation(
            "Nutzername: 3–32 Zeichen, A–Z, 0–9, _ . -",
        ))
    }
}

/// Legt den ersten Admin aus `ADMIN_USERNAME`/`ADMIN_PASSWORD` an, solange es keinen gibt.
pub(crate) async fn bootstrap_admin(state: &AppState) -> Result<(), String> {
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM admins")
        .fetch_one(&state.db)
        .await
        .map_err(|e| e.to_string())?;
    if count > 0 {
        return Ok(());
    }
    let (Some(user), Some(pw)) = (
        state.config.admin_username.clone(),
        state.config.admin_password.clone(),
    ) else {
        tracing::warn!(
            "Es gibt noch keinen Admin – ADMIN_USERNAME und ADMIN_PASSWORD setzen und neu starten"
        );
        return Ok(());
    };
    if let Err(e) = check_username(&user).and_then(|_| check_password_policy(&pw)) {
        tracing::error!("Admin-Bootstrap abgelehnt: {}", e.message);
        return Ok(());
    }
    let hash = hash_password(pw).await.map_err(|e| e.message)?;
    sqlx::query("INSERT INTO admins (id, username, password_hash, created_at) VALUES (?, ?, ?, ?)")
        .bind(util::new_id())
        .bind(&user)
        .bind(hash)
        .bind(util::now())
        .execute(&state.db)
        .await
        .map_err(|e| e.to_string())?;
    tracing::info!("Admin `{user}` angelegt");
    state
        .audit(
            None,
            "admin.bootstrap",
            Some(&user),
            serde_json::Value::Null,
            None,
        )
        .await;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// DTOs

#[derive(Debug, Clone, FromRow)]
pub(crate) struct AdminRow {
    pub id: String,
    pub username: String,
    pub password_hash: String,
    pub totp_secret: Option<String>,
    pub totp_pending: Option<String>,
    pub totp_last_step: Option<i64>,
    pub created_at: String,
    pub last_login_at: Option<String>,
}

pub(crate) const ADMIN_COLS: &str =
    "id, username, password_hash, totp_secret, totp_pending, totp_last_step, created_at, last_login_at";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AdminDto {
    pub id: String,
    pub username: String,
    pub totp_enabled: bool,
    pub created_at: String,
    pub last_login_at: Option<String>,
    pub is_self: bool,
}

impl AdminRow {
    pub fn dto(&self, me: &str) -> AdminDto {
        AdminDto {
            id: self.id.clone(),
            username: self.username.clone(),
            totp_enabled: self.totp_secret.is_some(),
            created_at: self.created_at.clone(),
            last_login_at: self.last_login_at.clone(),
            is_self: self.id == me,
        }
    }
}

pub(crate) async fn get_admin(state: &AppState, id: &str) -> AppResult<AdminRow> {
    sqlx::query_as::<_, AdminRow>(&format!("SELECT {ADMIN_COLS} FROM admins WHERE id = ?"))
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| AppError::not_found("Admin nicht gefunden"))
}

// ---------------------------------------------------------------------------------------------
// TOTP

fn totp_for(state: &AppState, secret_b32: &str, username: &str) -> AppResult<TOTP> {
    let bytes = Secret::Encoded(secret_b32.to_string())
        .to_bytes()
        .map_err(|e| AppError::internal(format!("TOTP: {e:?}")))?;
    let issuer = state.product_name.replace(':', " ");
    TOTP::new(
        Algorithm::SHA1,
        6,
        1,
        30,
        bytes,
        Some(issuer),
        username.replace(':', "_"),
    )
    .map_err(|e| AppError::internal(format!("TOTP: {e}")))
}

/// Prüft einen Code (±1 Zeitfenster) und liefert den Zeitschritt (gegen Wiederverwendung).
fn totp_check(totp: &TOTP, code: &str, last_step: Option<i64>) -> Option<i64> {
    let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    let step_now = (now / 30) as i64;
    for delta in [-1i64, 0, 1] {
        let step = step_now + delta;
        if last_step.is_some_and(|l| step <= l) {
            continue;
        }
        let candidate = totp.generate((step as u64) * 30);
        if constant_eq(candidate.as_bytes(), code.as_bytes()) {
            return Some(step);
        }
    }
    None
}

fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

// ---------------------------------------------------------------------------------------------
// Handler

#[derive(Deserialize)]
pub(crate) struct LoginBody {
    username: String,
    password: String,
    #[serde(default)]
    totp: Option<String>,
}

fn session_cookie(state: &AppState, token: &str, max_age: i64) -> HeaderValue {
    let secure = if state.config.secure_cookies() {
        "; Secure"
    } else {
        ""
    };
    HeaderValue::from_str(&format!(
        "{SESSION_COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age}{secure}"
    ))
    .expect("ascii cookie")
}

pub(crate) async fn login(
    State(state): State<AppState>,
    ip: ClientIp,
    headers: HeaderMap,
    JsonBody(body): JsonBody<LoginBody>,
) -> AppResult<Response> {
    let ip_s = ip.to_opt_string();
    let user_key = format!("user:{}", body.username.trim().to_lowercase());
    let keys = vec![
        format!("ip:{}", ip_s.as_deref().unwrap_or("unknown")),
        user_key.clone(),
    ];
    if let Some(retry) = state.limiter.check(&keys) {
        return Err(AppError::rate_limited(retry));
    }
    let row: Option<AdminRow> = sqlx::query_as(&format!(
        "SELECT {ADMIN_COLS} FROM admins WHERE username = ?"
    ))
    .bind(body.username.trim())
    .fetch_optional(&state.db)
    .await?;
    let ok = verify_password(
        body.password.clone(),
        row.as_ref().map(|r| r.password_hash.clone()),
    )
    .await;
    let Some(admin) = row.filter(|_| ok) else {
        state.limiter.fail(&keys);
        state
            .audit(
                None,
                "auth.login_failed",
                Some(body.username.trim()),
                serde_json::Value::Null,
                ip_s,
            )
            .await;
        return Err(AppError::new(
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
            "Nutzername oder Passwort falsch",
        ));
    };
    if let Some(secret) = &admin.totp_secret {
        let Some(code) = body.totp.as_deref().filter(|c| !c.trim().is_empty()) else {
            return Err(AppError::new(
                StatusCode::UNAUTHORIZED,
                "totp_required",
                "Bitte den Code aus der Authenticator-App eingeben",
            ));
        };
        let totp = totp_for(&state, secret, &admin.username)?;
        match totp_check(&totp, code, admin.totp_last_step) {
            Some(step) => {
                sqlx::query("UPDATE admins SET totp_last_step = ? WHERE id = ?")
                    .bind(step)
                    .bind(&admin.id)
                    .execute(&state.db)
                    .await?;
            }
            None => {
                state.limiter.fail(&keys);
                state
                    .audit(
                        Some((&admin.id, &admin.username)),
                        "auth.totp_failed",
                        None,
                        serde_json::Value::Null,
                        ip_s,
                    )
                    .await;
                return Err(AppError::new(
                    StatusCode::UNAUTHORIZED,
                    "invalid_totp",
                    "Code ist falsch oder abgelaufen",
                ));
            }
        }
    }
    state.limiter.clear(&user_key);
    let token = util::new_token();
    let now = chrono::Utc::now();
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.chars().take(200).collect::<String>());
    sqlx::query(
        "INSERT INTO admin_sessions (id, token_hash, admin_id, created_at, last_used_at, expires_at, ip, user_agent) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(util::new_id())
    .bind(hash_token(&token))
    .bind(&admin.id)
    .bind(util::fmt_time(now))
    .bind(util::fmt_time(now))
    .bind(util::fmt_time(now + chrono::Duration::days(SESSION_DAYS)))
    .bind(&ip_s)
    .bind(ua)
    .execute(&state.db)
    .await?;
    sqlx::query("UPDATE admins SET last_login_at = ? WHERE id = ?")
        .bind(util::fmt_time(now))
        .bind(&admin.id)
        .execute(&state.db)
        .await?;
    // abgelaufene Sitzungen aufräumen
    let _ = sqlx::query("DELETE FROM admin_sessions WHERE expires_at < ?")
        .bind(util::fmt_time(now))
        .execute(&state.db)
        .await;
    state
        .audit(
            Some((&admin.id, &admin.username)),
            "auth.login",
            None,
            serde_json::Value::Null,
            ip_s,
        )
        .await;
    let admin = get_admin(&state, &admin.id).await?;
    let mut res = axum::Json(json!({ "admin": admin.dto(&admin.id) })).into_response();
    res.headers_mut().insert(
        header::SET_COOKIE,
        session_cookie(&state, &token, SESSION_DAYS * 86400),
    );
    Ok(res)
}

pub(crate) async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<Response> {
    if let Some(s) = session_from_headers(&state, &headers).await {
        sqlx::query("DELETE FROM admin_sessions WHERE id = ?")
            .bind(&s.session_id)
            .execute(&state.db)
            .await?;
        state
            .audit(
                s.actor(),
                "auth.logout",
                None,
                serde_json::Value::Null,
                None,
            )
            .await;
    }
    let mut res = StatusCode::NO_CONTENT.into_response();
    res.headers_mut()
        .insert(header::SET_COOKIE, session_cookie(&state, "", 0));
    Ok(res)
}

pub(crate) async fn me(State(state): State<AppState>, s: AdminSession) -> AppResult<Response> {
    let a = get_admin(&state, &s.admin_id).await?;
    Ok(axum::Json(json!({ "admin": a.dto(&s.admin_id) })).into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PasswordBody {
    current_password: String,
    new_password: String,
}

pub(crate) async fn change_password(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    JsonBody(body): JsonBody<PasswordBody>,
) -> AppResult<StatusCode> {
    let a = get_admin(&state, &s.admin_id).await?;
    if !verify_password(body.current_password, Some(a.password_hash)).await {
        return Err(AppError::new(
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
            "Aktuelles Passwort ist falsch",
        ));
    }
    check_password_policy(&body.new_password)?;
    let hash = hash_password(body.new_password).await?;
    sqlx::query("UPDATE admins SET password_hash = ? WHERE id = ?")
        .bind(hash)
        .bind(&s.admin_id)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM admin_sessions WHERE admin_id = ? AND id != ?")
        .bind(&s.admin_id)
        .bind(&s.session_id)
        .execute(&state.db)
        .await?;
    state
        .audit(
            s.actor(),
            "auth.password_changed",
            None,
            serde_json::Value::Null,
            ip.to_opt_string(),
        )
        .await;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn totp_setup(
    State(state): State<AppState>,
    s: AdminSession,
) -> AppResult<Response> {
    let a = get_admin(&state, &s.admin_id).await?;
    if a.totp_secret.is_some() {
        return Err(AppError::conflict("2FA ist bereits aktiv"));
    }
    let secret = Secret::generate_secret().to_encoded().to_string();
    let totp = totp_for(&state, &secret, &a.username)?;
    let qr = totp.get_qr_base64().map_err(AppError::internal)?;
    sqlx::query("UPDATE admins SET totp_pending = ? WHERE id = ?")
        .bind(&secret)
        .bind(&s.admin_id)
        .execute(&state.db)
        .await?;
    Ok(axum::Json(json!({
        "secret": secret,
        "otpauthUrl": totp.get_url(),
        "qrPng": format!("data:image/png;base64,{qr}"),
    }))
    .into_response())
}

#[derive(Deserialize)]
pub(crate) struct CodeBody {
    code: String,
}

pub(crate) async fn totp_enable(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    JsonBody(body): JsonBody<CodeBody>,
) -> AppResult<Response> {
    let a = get_admin(&state, &s.admin_id).await?;
    let Some(pending) = a.totp_pending.as_deref() else {
        return Err(AppError::conflict("Bitte zuerst die Einrichtung starten"));
    };
    let totp = totp_for(&state, pending, &a.username)?;
    let Some(step) = totp_check(&totp, &body.code, None) else {
        return Err(AppError::new(
            StatusCode::BAD_REQUEST,
            "invalid_totp",
            "Code ist falsch oder abgelaufen",
        ));
    };
    sqlx::query("UPDATE admins SET totp_secret = totp_pending, totp_pending = NULL, totp_last_step = ? WHERE id = ?")
        .bind(step)
        .bind(&s.admin_id)
        .execute(&state.db)
        .await?;
    state
        .audit(
            s.actor(),
            "auth.totp_enabled",
            None,
            serde_json::Value::Null,
            ip.to_opt_string(),
        )
        .await;
    let a = get_admin(&state, &s.admin_id).await?;
    Ok(axum::Json(json!({ "admin": a.dto(&s.admin_id) })).into_response())
}

#[derive(Deserialize)]
pub(crate) struct DisableBody {
    password: String,
}

pub(crate) async fn totp_disable(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    JsonBody(body): JsonBody<DisableBody>,
) -> AppResult<Response> {
    let a = get_admin(&state, &s.admin_id).await?;
    if !verify_password(body.password, Some(a.password_hash)).await {
        return Err(AppError::new(
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
            "Passwort ist falsch",
        ));
    }
    sqlx::query("UPDATE admins SET totp_secret = NULL, totp_pending = NULL, totp_last_step = NULL WHERE id = ?")
        .bind(&s.admin_id)
        .execute(&state.db)
        .await?;
    state
        .audit(
            s.actor(),
            "auth.totp_disabled",
            None,
            serde_json::Value::Null,
            ip.to_opt_string(),
        )
        .await;
    let a = get_admin(&state, &s.admin_id).await?;
    Ok(axum::Json(json!({ "admin": a.dto(&s.admin_id) })).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totp_codes() {
        let secret = Secret::generate_secret().to_encoded().to_string();
        let bytes = Secret::Encoded(secret).to_bytes().unwrap();
        let totp = TOTP::new(
            Algorithm::SHA1,
            6,
            1,
            30,
            bytes,
            Some("Test".into()),
            "admin".into(),
        )
        .unwrap();
        let code = totp.generate_current().unwrap();
        let step = totp_check(&totp, &code, None).expect("aktueller Code gültig");
        // Wiederverwendung desselben Zeitschritts wird abgelehnt
        assert!(totp_check(&totp, &code, Some(step)).is_none());
        assert!(totp_check(&totp, "12345", None).is_none());
        assert!(totp_check(&totp, "abcdef", None).is_none());
    }

    #[test]
    fn usernames() {
        assert!(check_username("admin").is_ok());
        assert!(check_username("a.b-c_d").is_ok());
        assert!(check_username("ab").is_err());
        assert!(check_username("-ab").is_err());
        assert!(check_username("a b c").is_err());
    }
}
