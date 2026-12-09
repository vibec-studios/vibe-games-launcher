//! Early-Access-Programme.
//!
//! * Admins legen Programme mit Spielen an und verschicken Einladungslinks (`/invite/<code>`).
//! * Spieler melden sich auf der Einladungsseite an und fragen Zugang an; Admins schalten frei oder lehnen ab.
//! * Spiele mit `visibility = 'early_access'` sehen nur freigeschaltete Mitglieder eines Programms, das das
//!   Spiel enthält: im persönlichen `source.json` (mit `Authorization`), im Manifest und bei den Dateien.
//!   Admin-Sitzungen haben immer Zugriff.

use std::collections::HashMap;

use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use rand::Rng;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::admin::session::AdminSession;
use crate::auth::{optional_principal, required_principal, Resource};
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::util::{self, ClientIp, JsonBody, PathParams, QueryParams};

/// Sichtbarkeit von Spielen, die nur Mitglieder sehen.
pub(crate) const VISIBILITY: &str = "early_access";

const MAX_NAME: usize = 100;
const MAX_DESCRIPTION: usize = 2000;
const MAX_LABEL: usize = 100;
const MAX_MESSAGE: usize = 500;
const MAX_USES: i64 = 1_000_000;
/// Länge der Einladungscodes (Alphabet mit 32 Zeichen → 60 Bit).
const CODE_LEN: usize = 12;
const CODE_ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";

/// SQL-Bedingung „Partei `?` ist freigeschaltetes Mitglied eines Programms mit Spiel `g.id`“.
pub(crate) const MEMBER_OF_GAME_SQL: &str = "EXISTS (SELECT 1 FROM ea_members m \
     JOIN ea_program_games pg ON pg.program_id = m.program_id \
     WHERE pg.game_id = g.id AND m.principal_id = ? AND m.status = 'approved')";

fn new_code() -> String {
    let mut rng = rand::rngs::OsRng;
    (0..CODE_LEN)
        .map(|_| CODE_ALPHABET[rng.gen_range(0..CODE_ALPHABET.len())] as char)
        .collect()
}

fn valid_code(code: &str) -> bool {
    (4..=64).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Early-Access-Spiele, die eine Partei sehen darf (sortiert, ohne Duplikate).
pub(crate) async fn member_games(state: &AppState, principal_id: &str) -> AppResult<Vec<String>> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT DISTINCT pg.game_id FROM ea_members m \
         JOIN ea_program_games pg ON pg.program_id = m.program_id \
         JOIN games g ON g.id = pg.game_id \
         WHERE m.principal_id = ? AND m.status = 'approved' AND g.visibility = 'early_access' \
         ORDER BY pg.game_id",
    )
    .bind(principal_id)
    .fetch_all(&state.db)
    .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

/// Darf die Partei das Early-Access-Spiel sehen?
pub(crate) async fn is_member(
    state: &AppState,
    principal_id: &str,
    game_id: &str,
) -> AppResult<bool> {
    let row: Option<(i64,)> = sqlx::query_as(&format!(
        "SELECT 1 FROM games g WHERE g.id = ? AND {MEMBER_OF_GAME_SQL}"
    ))
    .bind(game_id)
    .bind(principal_id)
    .fetch_optional(&state.db)
    .await?;
    Ok(row.is_some())
}

/// Offene Anfragen über alle Programme.
pub(crate) async fn pending_count(state: &AppState) -> AppResult<i64> {
    let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM ea_members WHERE status = 'pending'")
        .fetch_one(&state.db)
        .await?;
    Ok(n)
}

// ---------------------------------------------------------------------------------------------
// Einladungen
// ---------------------------------------------------------------------------------------------

#[derive(sqlx::FromRow)]
struct InviteRow {
    id: String,
    program_id: String,
    code: String,
    label: Option<String>,
    max_uses: Option<i64>,
    uses: i64,
    expires_at: Option<String>,
    revoked_at: Option<String>,
    created_at: String,
}

const INVITE_COLS: &str =
    "id, program_id, code, label, max_uses, uses, expires_at, revoked_at, created_at";

impl InviteRow {
    /// `None` = gültig, sonst Grund (`revoked`, `expired`, `used_up`).
    fn inactive_reason(&self) -> Option<&'static str> {
        if self.revoked_at.is_some() {
            return Some("revoked");
        }
        if self
            .expires_at
            .as_deref()
            .and_then(util::parse_time)
            .is_some_and(|t| t <= chrono::Utc::now())
        {
            return Some("expired");
        }
        if self.max_uses.is_some_and(|m| self.uses >= m) {
            return Some("used_up");
        }
        None
    }

    fn to_json(&self, state: &AppState) -> Value {
        json!({
            "id": self.id,
            "code": self.code,
            "url": invite_url(state, &self.code),
            "label": self.label,
            "maxUses": self.max_uses,
            "uses": self.uses,
            "expiresAt": self.expires_at,
            "revokedAt": self.revoked_at,
            "createdAt": self.created_at,
            "active": self.inactive_reason().is_none(),
        })
    }
}

fn invite_url(state: &AppState, code: &str) -> String {
    state
        .config
        .public_url
        .join(&format!("invite/{code}"))
        .map(|u| u.to_string())
        .unwrap_or_else(|_| format!("/invite/{code}"))
}

fn reason_text(reason: &str) -> &'static str {
    match reason {
        "revoked" => "Diese Einladung wurde zurückgezogen.",
        "expired" => "Diese Einladung ist abgelaufen.",
        "used_up" => "Diese Einladung wurde schon zu oft benutzt.",
        _ => "Diese Einladung ist nicht mehr gültig.",
    }
}

async fn invite_by_code(state: &AppState, code: &str) -> AppResult<InviteRow> {
    let not_found = || AppError::not_found("Einladung nicht gefunden");
    if !valid_code(code) {
        return Err(not_found());
    }
    sqlx::query_as::<_, InviteRow>(&format!(
        "SELECT {INVITE_COLS} FROM ea_invites WHERE code = ?"
    ))
    .bind(code.to_ascii_lowercase())
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(not_found)
}

pub(crate) fn public_routes(state: AppState) -> Router {
    Router::new()
        .route("/api/early-access/invites/{code}", get(invite_info))
        .route(
            "/api/early-access/invites/{code}/status",
            get(invite_status),
        )
        .route(
            "/api/early-access/invites/{code}/request",
            post(invite_request),
        )
        .route("/invite/{code}", get(invite_page))
        .route("/invite/assets/invite.js", get(invite_js))
        .route("/invite/assets/invite.css", get(invite_css))
        .with_state(state)
}

const PAGE_CSP: &str =
    "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; \
     connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'";

fn asset(content_type: &'static str, body: &'static str) -> Response {
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "no-cache"),
            (header::CONTENT_SECURITY_POLICY, PAGE_CSP),
            (header::X_FRAME_OPTIONS, "DENY"),
        ],
        body,
    )
        .into_response()
}

async fn invite_page(PathParams(_code): PathParams<String>) -> Response {
    asset(
        "text/html; charset=utf-8",
        include_str!("../invite/index.html"),
    )
}

async fn invite_js() -> Response {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("../invite/invite.js"),
    )
}

async fn invite_css() -> Response {
    asset(
        "text/css; charset=utf-8",
        include_str!("../invite/invite.css"),
    )
}

/// Spiel auf der Einladungsseite: id, Titel, Kurztext, Icon, Banner.
type InviteGameRow = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn no_store(v: Value) -> Response {
    ([(header::CACHE_CONTROL, "no-store")], axum::Json(v)).into_response()
}

/// `GET /api/early-access/invites/{code}` – öffentliche Infos zur Einladung.
async fn invite_info(
    State(state): State<AppState>,
    PathParams(code): PathParams<String>,
) -> AppResult<Response> {
    let inv = invite_by_code(&state, &code).await?;
    let (name, description): (String, Option<String>) =
        sqlx::query_as("SELECT name, description FROM ea_programs WHERE id = ?")
            .bind(&inv.program_id)
            .fetch_one(&state.db)
            .await?;
    let media: HashMap<String, String> = sqlx::query_as::<_, crate::model::MediaRow>(&format!(
        "SELECT {} FROM media",
        crate::model::MEDIA_COLS
    ))
    .fetch_all(&state.db)
    .await?
    .into_iter()
    .map(|m| (m.id.clone(), m.rel_url()))
    .collect();
    let games: Vec<InviteGameRow> = sqlx::query_as(
        "SELECT g.id, g.title, g.summary, g.icon_media, g.banner_media FROM ea_program_games pg \
             JOIN games g ON g.id = pg.game_id WHERE pg.program_id = ? AND g.visibility != 'draft' \
             ORDER BY g.sort_order, g.title COLLATE NOCASE",
    )
    .bind(&inv.program_id)
    .fetch_all(&state.db)
    .await?;
    let url_of = |id: &Option<String>| {
        id.as_ref()
            .and_then(|i| media.get(i))
            .map(|u| format!("/{u}"))
    };
    let reason = inv.inactive_reason();
    Ok(no_store(json!({
        "program": { "name": name, "description": description },
        "games": games.iter().map(|(id, title, summary, icon, banner)| json!({
            "id": id, "title": title, "summary": summary, "icon": url_of(icon), "banner": url_of(banner),
        })).collect::<Vec<_>>(),
        "active": reason.is_none(),
        "reason": reason,
        "reasonText": reason.map(reason_text),
    })))
}

async fn member_status(
    state: &AppState,
    program_id: &str,
    principal_id: &str,
) -> AppResult<Option<String>> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT status FROM ea_members WHERE program_id = ? AND principal_id = ?")
            .bind(program_id)
            .bind(principal_id)
            .fetch_optional(&state.db)
            .await?;
    Ok(row.map(|r| r.0))
}

/// `GET /api/early-access/invites/{code}/status` (Bearer) – Stand der eigenen Anfrage.
async fn invite_status(
    State(state): State<AppState>,
    PathParams(code): PathParams<String>,
    ip: ClientIp,
    headers: HeaderMap,
) -> AppResult<Response> {
    let inv = invite_by_code(&state, &code).await?;
    let p = required_principal(&state, &headers, ip.0, Resource::Catalog).await?;
    let status = member_status(&state, &inv.program_id, &p.id).await?;
    Ok(no_store(json!({
        "status": status.as_deref().unwrap_or("none"),
        "name": p.name,
    })))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct RequestBody {
    #[serde(default)]
    message: Option<String>,
}

/// `POST /api/early-access/invites/{code}/request` (Bearer) – Zugang anfragen.
async fn invite_request(
    State(state): State<AppState>,
    PathParams(code): PathParams<String>,
    ip: ClientIp,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> AppResult<Response> {
    // Body ist freiwillig (leer oder `{message}`)
    let body: RequestBody = if body.iter().all(u8::is_ascii_whitespace) {
        RequestBody::default()
    } else {
        serde_json::from_slice(&body).map_err(|_| AppError::bad_request("Ungültiger JSON-Body"))?
    };
    let inv = invite_by_code(&state, &code).await?;
    let p = required_principal(&state, &headers, ip.0, Resource::Catalog).await?;
    if let Some(status) = member_status(&state, &inv.program_id, &p.id).await? {
        return Ok(no_store(json!({ "status": status })));
    }
    if let Some(reason) = inv.inactive_reason() {
        return Err(AppError::new(
            StatusCode::GONE,
            "invite_invalid",
            reason_text(reason),
        ));
    }
    let message = body
        .message
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty());
    if message
        .as_ref()
        .is_some_and(|m| m.chars().count() > MAX_MESSAGE)
    {
        return Err(AppError::validation(format!(
            "Nachricht: höchstens {MAX_MESSAGE} Zeichen"
        )));
    }
    let mut tx = state.db.begin().await?;
    let used = sqlx::query(
        "UPDATE ea_invites SET uses = uses + 1 WHERE id = ? AND revoked_at IS NULL \
         AND (max_uses IS NULL OR uses < max_uses)",
    )
    .bind(&inv.id)
    .execute(&mut *tx)
    .await?;
    if used.rows_affected() == 0 {
        return Err(AppError::new(
            StatusCode::GONE,
            "invite_invalid",
            reason_text("used_up"),
        ));
    }
    let inserted = sqlx::query(
        "INSERT INTO ea_members (program_id, principal_id, principal_name, status, message, invite_id, requested_at) \
         VALUES (?, ?, ?, 'pending', ?, ?, ?) ON CONFLICT DO NOTHING",
    )
    .bind(&inv.program_id)
    .bind(&p.id)
    .bind(&p.name)
    .bind(&message)
    .bind(&inv.id)
    .bind(util::now())
    .execute(&mut *tx)
    .await?;
    if inserted.rows_affected() == 0 {
        // Gleichzeitige Anfrage – Zähler nicht erhöhen
        tx.rollback().await?;
    } else {
        tx.commit().await?;
        tracing::info!(program = %inv.program_id, principal = %p.id, "Early Access angefragt");
    }
    let status = member_status(&state, &inv.program_id, &p.id)
        .await?
        .unwrap_or_else(|| "pending".into());
    Ok(no_store(json!({ "status": status })))
}

// ---------------------------------------------------------------------------------------------
// Admin-API
// ---------------------------------------------------------------------------------------------

#[derive(sqlx::FromRow)]
struct ProgramRow {
    id: String,
    name: String,
    description: Option<String>,
    created_at: String,
    updated_at: String,
}

async fn programs_json(state: &AppState, only: Option<&str>) -> AppResult<Vec<Value>> {
    let programs: Vec<ProgramRow> = sqlx::query_as(
        "SELECT id, name, description, created_at, updated_at FROM ea_programs \
         WHERE (?1 IS NULL OR id = ?1) ORDER BY created_at DESC",
    )
    .bind(only)
    .fetch_all(&state.db)
    .await?;
    if programs.is_empty() {
        return Ok(vec![]);
    }
    let games: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT pg.program_id, g.id, g.title, g.visibility FROM ea_program_games pg \
         JOIN games g ON g.id = pg.game_id WHERE (?1 IS NULL OR pg.program_id = ?1) \
         ORDER BY g.sort_order, g.title COLLATE NOCASE",
    )
    .bind(only)
    .fetch_all(&state.db)
    .await?;
    let counts: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT program_id, status, COUNT(*) FROM ea_members WHERE (?1 IS NULL OR program_id = ?1) \
         GROUP BY program_id, status",
    )
    .bind(only)
    .fetch_all(&state.db)
    .await?;
    let invites: Vec<InviteRow> = sqlx::query_as(&format!(
        "SELECT {INVITE_COLS} FROM ea_invites WHERE (?1 IS NULL OR program_id = ?1) ORDER BY created_at DESC"
    ))
    .bind(only)
    .fetch_all(&state.db)
    .await?;
    Ok(programs
        .into_iter()
        .map(|p| {
            let count = |s: &str| {
                counts
                    .iter()
                    .find(|c| c.0 == p.id && c.1 == s)
                    .map_or(0, |c| c.2)
            };
            json!({
                "id": p.id,
                "name": p.name,
                "description": p.description,
                "games": games.iter().filter(|g| g.0 == p.id).map(|g| json!({
                    "id": g.1, "title": g.2, "visibility": g.3,
                })).collect::<Vec<_>>(),
                "counts": {
                    "pending": count("pending"),
                    "approved": count("approved"),
                    "rejected": count("rejected"),
                },
                "invites": invites.iter().filter(|i| i.program_id == p.id)
                    .map(|i| i.to_json(state)).collect::<Vec<_>>(),
                "createdAt": p.created_at,
                "updatedAt": p.updated_at,
            })
        })
        .collect())
}

async fn program_json(state: &AppState, id: &str) -> AppResult<Value> {
    programs_json(state, Some(id))
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| AppError::not_found("Programm nicht gefunden"))
}

/// `GET /admin/api/early-access`
pub(crate) async fn list_programs(
    State(state): State<AppState>,
    _s: AdminSession,
) -> AppResult<Response> {
    Ok(axum::Json(json!({
        "programs": programs_json(&state, None).await?,
        "pending": pending_count(&state).await?,
    }))
    .into_response())
}

/// `GET /admin/api/early-access/{id}`
pub(crate) async fn get_program(
    State(state): State<AppState>,
    _s: AdminSession,
    PathParams(id): PathParams<String>,
) -> AppResult<Response> {
    Ok(axum::Json(program_json(&state, &id).await?).into_response())
}

fn clean_name(name: &str) -> AppResult<String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > MAX_NAME {
        return Err(AppError::validation(format!(
            "Name: 1 bis {MAX_NAME} Zeichen"
        )));
    }
    Ok(n.to_string())
}

fn clean_description(d: Option<String>) -> AppResult<Option<String>> {
    let d = d.map(|d| d.trim().to_string()).filter(|d| !d.is_empty());
    if d.as_ref()
        .is_some_and(|d| d.chars().count() > MAX_DESCRIPTION)
    {
        return Err(AppError::validation(format!(
            "Beschreibung: höchstens {MAX_DESCRIPTION} Zeichen"
        )));
    }
    Ok(d)
}

async fn check_games(state: &AppState, ids: &[String]) -> AppResult<Vec<String>> {
    let mut ids: Vec<String> = ids.iter().map(|s| s.trim().to_string()).collect();
    ids.sort();
    ids.dedup();
    for id in &ids {
        let found: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM games WHERE id = ?")
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
        if found.is_none() {
            return Err(AppError::validation(format!("Spiel `{id}` gibt es nicht")));
        }
    }
    Ok(ids)
}

async fn set_games(
    tx: &mut sqlx::SqliteConnection,
    program_id: &str,
    ids: &[String],
) -> AppResult<()> {
    sqlx::query("DELETE FROM ea_program_games WHERE program_id = ?")
        .bind(program_id)
        .execute(&mut *tx)
        .await?;
    for g in ids {
        sqlx::query("INSERT INTO ea_program_games (program_id, game_id) VALUES (?, ?)")
            .bind(program_id)
            .bind(g)
            .execute(&mut *tx)
            .await?;
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateProgram {
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    game_ids: Vec<String>,
}

/// `POST /admin/api/early-access`
pub(crate) async fn create_program(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    JsonBody(b): JsonBody<CreateProgram>,
) -> AppResult<Response> {
    let name = clean_name(&b.name)?;
    let description = clean_description(b.description)?;
    let games = check_games(&state, &b.game_ids).await?;
    let id = util::new_id();
    let now = util::now();
    let mut tx = state.db.begin().await?;
    sqlx::query(
        "INSERT INTO ea_programs (id, name, description, created_at, updated_at) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&name)
    .bind(&description)
    .bind(&now)
    .bind(&now)
    .execute(&mut *tx)
    .await?;
    set_games(&mut tx, &id, &games).await?;
    tx.commit().await?;
    state
        .audit(
            s.actor(),
            "early_access.create",
            Some(&id),
            json!({ "name": name, "games": games }),
            ip.to_opt_string(),
        )
        .await;
    Ok((
        StatusCode::CREATED,
        axum::Json(program_json(&state, &id).await?),
    )
        .into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PatchProgram {
    #[serde(default)]
    name: Option<String>,
    #[serde(default, deserialize_with = "crate::admin::games::double_option")]
    description: Option<Option<String>>,
    #[serde(default)]
    game_ids: Option<Vec<String>>,
}

/// `PATCH /admin/api/early-access/{id}`
pub(crate) async fn patch_program(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    PathParams(id): PathParams<String>,
    JsonBody(b): JsonBody<PatchProgram>,
) -> AppResult<Response> {
    let current: ProgramRow = sqlx::query_as(
        "SELECT id, name, description, created_at, updated_at FROM ea_programs WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::not_found("Programm nicht gefunden"))?;
    let name = match &b.name {
        Some(n) => clean_name(n)?,
        None => current.name,
    };
    let description = match b.description {
        Some(d) => clean_description(d)?,
        None => current.description,
    };
    let games = match &b.game_ids {
        Some(g) => Some(check_games(&state, g).await?),
        None => None,
    };
    let mut tx = state.db.begin().await?;
    sqlx::query("UPDATE ea_programs SET name = ?, description = ?, updated_at = ? WHERE id = ?")
        .bind(&name)
        .bind(&description)
        .bind(util::now())
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    if let Some(g) = &games {
        set_games(&mut tx, &id, g).await?;
    }
    tx.commit().await?;
    state
        .audit(
            s.actor(),
            "early_access.update",
            Some(&id),
            json!({ "name": name, "games": games }),
            ip.to_opt_string(),
        )
        .await;
    Ok(axum::Json(program_json(&state, &id).await?).into_response())
}

/// `DELETE /admin/api/early-access/{id}`
pub(crate) async fn delete_program(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    PathParams(id): PathParams<String>,
) -> AppResult<Response> {
    let r = sqlx::query("DELETE FROM ea_programs WHERE id = ?")
        .bind(&id)
        .execute(&state.db)
        .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::not_found("Programm nicht gefunden"));
    }
    state
        .audit(
            s.actor(),
            "early_access.delete",
            Some(&id),
            Value::Null,
            ip.to_opt_string(),
        )
        .await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn ensure_program(state: &AppState, id: &str) -> AppResult<()> {
    let found: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM ea_programs WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    found
        .map(|_| ())
        .ok_or_else(|| AppError::not_found("Programm nicht gefunden"))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateInvite {
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    max_uses: Option<i64>,
    #[serde(default)]
    expires_at: Option<String>,
}

/// `POST /admin/api/early-access/{id}/invites`
pub(crate) async fn create_invite(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    PathParams(id): PathParams<String>,
    JsonBody(b): JsonBody<CreateInvite>,
) -> AppResult<Response> {
    ensure_program(&state, &id).await?;
    let label = b
        .label
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty());
    if label
        .as_ref()
        .is_some_and(|l| l.chars().count() > MAX_LABEL)
    {
        return Err(AppError::validation(format!(
            "Bezeichnung: höchstens {MAX_LABEL} Zeichen"
        )));
    }
    if b.max_uses.is_some_and(|m| !(1..=MAX_USES).contains(&m)) {
        return Err(AppError::validation(format!(
            "Höchstzahl: 1 bis {MAX_USES}"
        )));
    }
    let expires_at = match b
        .expires_at
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(t) => Some(util::fmt_time(util::parse_time(t).ok_or_else(|| {
            AppError::validation("Ablaufdatum: Zeitpunkt im Format RFC 3339")
        })?)),
        None => None,
    };
    let invite_id = util::new_id();
    let code = new_code();
    sqlx::query(
        "INSERT INTO ea_invites (id, program_id, code, label, max_uses, expires_at, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&invite_id)
    .bind(&id)
    .bind(&code)
    .bind(&label)
    .bind(b.max_uses)
    .bind(&expires_at)
    .bind(util::now())
    .execute(&state.db)
    .await?;
    state
        .audit(
            s.actor(),
            "early_access.invite_create",
            Some(&id),
            json!({ "invite": invite_id, "label": label, "maxUses": b.max_uses, "expiresAt": expires_at }),
            ip.to_opt_string(),
        )
        .await;
    let row: InviteRow = sqlx::query_as(&format!(
        "SELECT {INVITE_COLS} FROM ea_invites WHERE id = ?"
    ))
    .bind(&invite_id)
    .fetch_one(&state.db)
    .await?;
    Ok((StatusCode::CREATED, axum::Json(row.to_json(&state))).into_response())
}

/// `DELETE /admin/api/early-access/{id}/invites/{invite}` – Link zurückziehen.
pub(crate) async fn revoke_invite(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    PathParams((id, invite)): PathParams<(String, String)>,
) -> AppResult<Response> {
    let r = sqlx::query(
        "UPDATE ea_invites SET revoked_at = COALESCE(revoked_at, ?) WHERE id = ? AND program_id = ?",
    )
    .bind(util::now())
    .bind(&invite)
    .bind(&id)
    .execute(&state.db)
    .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::not_found("Einladung nicht gefunden"));
    }
    state
        .audit(
            s.actor(),
            "early_access.invite_revoke",
            Some(&id),
            json!({ "invite": invite }),
            ip.to_opt_string(),
        )
        .await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[derive(sqlx::FromRow)]
struct MemberRow {
    principal_id: String,
    principal_name: Option<String>,
    status: String,
    message: Option<String>,
    invite_id: Option<String>,
    invite_label: Option<String>,
    requested_at: String,
    decided_at: Option<String>,
    decided_by: Option<String>,
}

impl MemberRow {
    fn to_json(&self) -> Value {
        json!({
            "principalId": self.principal_id,
            "name": self.principal_name,
            "status": self.status,
            "message": self.message,
            "inviteId": self.invite_id,
            "inviteLabel": self.invite_label,
            "requestedAt": self.requested_at,
            "decidedAt": self.decided_at,
            "decidedBy": self.decided_by,
        })
    }
}

const MEMBER_SELECT: &str =
    "SELECT m.principal_id, m.principal_name, m.status, m.message, m.invite_id, \
     i.label AS invite_label, m.requested_at, m.decided_at, m.decided_by \
     FROM ea_members m LEFT JOIN ea_invites i ON i.id = m.invite_id";

const STATUSES: [&str; 3] = ["pending", "approved", "rejected"];

#[derive(Deserialize)]
pub(crate) struct MembersQuery {
    #[serde(default)]
    status: Option<String>,
}

/// `GET /admin/api/early-access/{id}/members?status=`
pub(crate) async fn list_members(
    State(state): State<AppState>,
    _s: AdminSession,
    PathParams(id): PathParams<String>,
    QueryParams(q): QueryParams<MembersQuery>,
) -> AppResult<Response> {
    ensure_program(&state, &id).await?;
    let status = q.status.filter(|s| !s.is_empty());
    if status.as_deref().is_some_and(|s| !STATUSES.contains(&s)) {
        return Err(AppError::validation(
            "Status: pending, approved oder rejected",
        ));
    }
    let rows: Vec<MemberRow> = sqlx::query_as(&format!(
        "{MEMBER_SELECT} WHERE m.program_id = ?1 AND (?2 IS NULL OR m.status = ?2) \
         ORDER BY CASE m.status WHEN 'pending' THEN 0 ELSE 1 END, COALESCE(m.decided_at, m.requested_at) DESC"
    ))
    .bind(&id)
    .bind(&status)
    .fetch_all(&state.db)
    .await?;
    Ok(axum::Json(json!({
        "members": rows.iter().map(MemberRow::to_json).collect::<Vec<_>>(),
    }))
    .into_response())
}

#[derive(Deserialize)]
pub(crate) struct DecideBody {
    status: String,
}

/// `PUT /admin/api/early-access/{id}/members/{principal}` – freischalten oder ablehnen.
pub(crate) async fn decide_member(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    PathParams((id, principal)): PathParams<(String, String)>,
    JsonBody(b): JsonBody<DecideBody>,
) -> AppResult<Response> {
    if !matches!(b.status.as_str(), "approved" | "rejected") {
        return Err(AppError::validation("Status: approved oder rejected"));
    }
    let r = sqlx::query(
        "UPDATE ea_members SET status = ?, decided_at = ?, decided_by = ? WHERE program_id = ? AND principal_id = ?",
    )
    .bind(&b.status)
    .bind(util::now())
    .bind(&s.username)
    .bind(&id)
    .bind(&principal)
    .execute(&state.db)
    .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::not_found("Anfrage nicht gefunden"));
    }
    let action = if b.status == "approved" {
        "early_access.approve"
    } else {
        "early_access.reject"
    };
    state
        .audit(
            s.actor(),
            action,
            Some(&id),
            json!({ "principal": principal }),
            ip.to_opt_string(),
        )
        .await;
    let row: MemberRow = sqlx::query_as(&format!(
        "{MEMBER_SELECT} WHERE m.program_id = ? AND m.principal_id = ?"
    ))
    .bind(&id)
    .bind(&principal)
    .fetch_one(&state.db)
    .await?;
    Ok(axum::Json(row.to_json()).into_response())
}

/// `DELETE /admin/api/early-access/{id}/members/{principal}` – Zugang entfernen.
pub(crate) async fn delete_member(
    State(state): State<AppState>,
    s: AdminSession,
    ip: ClientIp,
    PathParams((id, principal)): PathParams<(String, String)>,
) -> AppResult<Response> {
    let r = sqlx::query("DELETE FROM ea_members WHERE program_id = ? AND principal_id = ?")
        .bind(&id)
        .bind(&principal)
        .execute(&state.db)
        .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::not_found("Mitglied nicht gefunden"));
    }
    state
        .audit(
            s.actor(),
            "early_access.remove",
            Some(&id),
            json!({ "principal": principal }),
            ip.to_opt_string(),
        )
        .await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// Für `source.json`: freigeschaltete Early-Access-Spiele des Anfragenden (leer ohne Anmeldung).
pub(crate) async fn catalog_extra(
    state: &AppState,
    headers: &HeaderMap,
    ip: &ClientIp,
) -> AppResult<Vec<String>> {
    match optional_principal(state, headers, ip.0, Resource::Catalog).await {
        Some(p) => member_games(state, &p.id).await,
        None => Ok(vec![]),
    }
}
