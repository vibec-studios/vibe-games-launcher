//! GitHub-Anbindung: Releases auflisten, Assets serverseitig laden (auch private Repos), Auto-Import per
//! Polling (ETag) und Webhook (`POST /hooks/github`, HMAC-SHA256).
//!
//! Sicherheit: Das Token geht nur an die konfigurierte API-Basis. Redirects (GitHub leitet Asset-Downloads
//! auf einen CDN-Host um) werden manuell verfolgt – **ohne** `Authorization`-Header.

use std::time::Duration;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use hmac::{Hmac, Mac};
use reqwest::header::{ACCEPT, AUTHORIZATION, ETAG, IF_NONE_MATCH, LOCATION, USER_AGENT};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::Sha256;
use sqlx::FromRow;
use url::Url;

use crate::error::{AppError, AppResult};
use crate::jobs::{self, BuildImportParams, BuildSource, JobDto, NewVersion};
use crate::state::AppState;
use crate::util;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GhAsset {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub content_type: String,
    /// `sha256:<hex>` (von GitHub seit 2025 geliefert)
    #[serde(default)]
    pub digest: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GhRelease {
    pub id: u64,
    pub tag_name: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub assets: Vec<GhAsset>,
}

pub enum ReleasesResult {
    NotModified,
    Releases {
        items: Vec<GhRelease>,
        etag: Option<String>,
    },
}

/// Prüft `owner/name`.
pub fn validate_repo(repo: &str) -> AppResult<()> {
    let ok_part = |s: &str| {
        !s.is_empty()
            && s.len() <= 100
            && s != "."
            && s != ".."
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    match repo.split_once('/') {
        Some((o, n)) if ok_part(o) && ok_part(n) => Ok(()),
        _ => Err(AppError::validation(
            "Repository im Format `owner/name` angeben",
        )),
    }
}

#[derive(Clone)]
pub struct GithubClient {
    http: reqwest::Client,
    api: Url,
    token: Option<String>,
    user_agent: String,
}

impl GithubClient {
    pub fn new(api: Url, token: Option<String>, version: &str) -> Self {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(120))
            .build()
            .expect("HTTP-Client");
        Self {
            http,
            api,
            token,
            user_agent: format!("vibe-source-host/{version}"),
        }
    }

    pub fn token_configured(&self) -> bool {
        self.token.is_some()
    }

    fn url(&self, path: &str) -> AppResult<Url> {
        self.api
            .join(path.trim_start_matches('/'))
            .map_err(AppError::internal)
    }

    fn request(&self, url: Url, accept: &str) -> reqwest::RequestBuilder {
        let mut r = self
            .http
            .get(url)
            .header(USER_AGENT, &self.user_agent)
            .header(ACCEPT, accept)
            .header("X-GitHub-Api-Version", "2022-11-28");
        if let Some(t) = &self.token {
            r = r.header(AUTHORIZATION, format!("Bearer {t}"));
        }
        r
    }

    async fn check(resp: reqwest::Response, what: &str) -> AppResult<reqwest::Response> {
        let status = resp.status();
        if status.is_success()
            || status == reqwest::StatusCode::NOT_MODIFIED
            || status.is_redirection()
        {
            return Ok(resp);
        }
        let remaining = resp
            .headers()
            .get("x-ratelimit-remaining")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let body = resp.text().await.unwrap_or_default();
        let gh_msg = serde_json::from_str::<serde_json::Value>(&body)
            .ok()
            .and_then(|v| {
                v.get("message")
                    .and_then(|m| m.as_str())
                    .map(str::to_string)
            })
            .unwrap_or_default();
        Err(match status.as_u16() {
            404 => AppError::not_found(format!(
                "{what} nicht gefunden (privates Repository ohne passendes Token?)"
            )),
            401 => AppError::upstream("github_error", "GitHub-Token ist ungültig"),
            403 | 429 if remaining.as_deref() == Some("0") => AppError::upstream(
                "github_error",
                "GitHub-Rate-Limit erreicht – bitte später erneut versuchen",
            ),
            code => AppError::upstream(
                "github_error",
                format!("GitHub antwortet mit HTTP {code}: {gh_msg}"),
            ),
        })
    }

    fn net_err(e: reqwest::Error) -> AppError {
        AppError::upstream("github_error", format!("GitHub nicht erreichbar: {e}"))
    }

    /// Releases eines Repos (neueste zuerst), optional bedingt per ETag.
    pub async fn releases(
        &self,
        repo: &str,
        per_page: u32,
        etag: Option<&str>,
    ) -> AppResult<ReleasesResult> {
        validate_repo(repo)?;
        let mut req = self.request(
            self.url(&format!("repos/{repo}/releases?per_page={per_page}"))?,
            "application/vnd.github+json",
        );
        if let Some(e) = etag {
            req = req.header(IF_NONE_MATCH, e);
        }
        let resp = Self::check(req.send().await.map_err(Self::net_err)?, "Repository").await?;
        if resp.status() == reqwest::StatusCode::NOT_MODIFIED {
            return Ok(ReleasesResult::NotModified);
        }
        let etag = resp
            .headers()
            .get(ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let items: Vec<GhRelease> = resp.json().await.map_err(|e| {
            AppError::upstream("github_error", format!("Antwort unverständlich: {e}"))
        })?;
        Ok(ReleasesResult::Releases { items, etag })
    }

    /// Ein einzelnes Release samt Asset-Liste.
    pub async fn release(&self, repo: &str, id: u64) -> AppResult<GhRelease> {
        validate_repo(repo)?;
        let req = self.request(
            self.url(&format!("repos/{repo}/releases/{id}"))?,
            "application/vnd.github+json",
        );
        let resp = Self::check(req.send().await.map_err(Self::net_err)?, "Release").await?;
        resp.json()
            .await
            .map_err(|e| AppError::upstream("github_error", format!("Antwort unverständlich: {e}")))
    }

    /// Metadaten eines Assets (Name, Größe, Digest).
    pub async fn asset(&self, repo: &str, id: u64) -> AppResult<GhAsset> {
        validate_repo(repo)?;
        let req = self.request(
            self.url(&format!("repos/{repo}/releases/assets/{id}"))?,
            "application/vnd.github+json",
        );
        let resp = Self::check(req.send().await.map_err(Self::net_err)?, "Asset").await?;
        resp.json()
            .await
            .map_err(|e| AppError::upstream("github_error", format!("Antwort unverständlich: {e}")))
    }

    /// Startet den Download eines Assets. Folgt Redirects selbst und schickt dabei **kein** Token mit.
    pub async fn open_asset_download(&self, repo: &str, id: u64) -> AppResult<reqwest::Response> {
        validate_repo(repo)?;
        let url = self.url(&format!("repos/{repo}/releases/assets/{id}"))?;
        let mut resp = Self::check(
            self.request(url.clone(), "application/octet-stream")
                .send()
                .await
                .map_err(Self::net_err)?,
            "Asset",
        )
        .await?;
        let mut current = url;
        for _ in 0..5 {
            if !resp.status().is_redirection() {
                return Ok(resp);
            }
            let loc = resp
                .headers()
                .get(LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| AppError::upstream("github_error", "Redirect ohne Ziel"))?;
            let next = current
                .join(loc)
                .map_err(|_| AppError::upstream("github_error", "Ungültiges Redirect-Ziel"))?;
            let allowed = next.scheme() == "https"
                || (next.scheme() == "http" && self.api.scheme() == "http");
            if !allowed {
                return Err(AppError::upstream(
                    "github_error",
                    "Unsicheres Redirect-Ziel",
                ));
            }
            // Bewusst ohne Authorization: das Ziel ist eine vorsignierte CDN-URL.
            resp = self
                .http
                .get(next.clone())
                .header(USER_AGENT, &self.user_agent)
                .header(ACCEPT, "application/octet-stream")
                .send()
                .await
                .map_err(Self::net_err)?;
            if !resp.status().is_success() && !resp.status().is_redirection() {
                return Err(AppError::upstream(
                    "github_error",
                    format!("Download antwortet mit HTTP {}", resp.status().as_u16()),
                ));
            }
            current = next;
        }
        Err(AppError::upstream("github_error", "Zu viele Redirects"))
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct LinkRow {
    pub id: String,
    pub game_id: String,
    pub repo: String,
    pub asset_pattern: String,
    pub platform: String,
    pub channel: String,
    pub auto_import: bool,
    pub prereleases_as_beta: bool,
    pub publish: bool,
    pub etag: Option<String>,
    pub last_poll_at: Option<String>,
    pub last_poll_status: Option<String>,
    pub last_error: Option<String>,
    pub last_imported_tag: Option<String>,
    pub created_at: String,
    /// `asset` (ein Asset als ZIP/Datei) oder `manifest` (Einzeldateien laut `manifest.json`).
    pub mode: String,
}

pub const LINK_COLS: &str = "id, game_id, repo, asset_pattern, platform, channel, auto_import, prereleases_as_beta, publish, \
     etag, last_poll_at, last_poll_status, last_error, last_imported_tag, created_at, mode";

/// Import-Art einer Verknüpfung: ein Asset (ZIP/Einzeldatei).
pub const LINK_MODE_ASSET: &str = "asset";
/// Import-Art einer Verknüpfung: Einzeldateien laut Release-Manifest (`manifest.json`).
pub const LINK_MODE_MANIFEST: &str = "manifest";

/// Prüft die Import-Art; ohne Angabe gilt `manifest`, wenn das Muster genau `manifest.json` ist.
pub fn resolve_link_mode(mode: Option<&str>, pattern: &str) -> AppResult<String> {
    match mode.map(str::trim) {
        Some(LINK_MODE_ASSET) => Ok(LINK_MODE_ASSET.into()),
        Some(LINK_MODE_MANIFEST) => Ok(LINK_MODE_MANIFEST.into()),
        Some(other) => Err(AppError::validation(format!(
            "Unbekannte Import-Art `{other}` (erlaubt: asset, manifest)"
        ))),
        None if pattern
            .trim()
            .eq_ignore_ascii_case(crate::release_manifest::MANIFEST_ASSET_NAME) =>
        {
            Ok(LINK_MODE_MANIFEST.into())
        }
        None => Ok(LINK_MODE_ASSET.into()),
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkDto {
    pub id: String,
    pub game_id: String,
    pub repo: String,
    pub asset_pattern: String,
    pub platform: String,
    pub channel: String,
    pub auto_import: bool,
    pub prereleases_as_beta: bool,
    pub publish: bool,
    pub last_poll_at: Option<String>,
    pub last_poll_status: Option<String>,
    pub last_error: Option<String>,
    pub last_imported_tag: Option<String>,
    pub created_at: String,
    pub mode: String,
}

impl From<LinkRow> for LinkDto {
    fn from(r: LinkRow) -> Self {
        LinkDto {
            id: r.id,
            game_id: r.game_id,
            repo: r.repo,
            asset_pattern: r.asset_pattern,
            platform: r.platform,
            channel: r.channel,
            auto_import: r.auto_import,
            prereleases_as_beta: r.prereleases_as_beta,
            publish: r.publish,
            last_poll_at: r.last_poll_at,
            last_poll_status: r.last_poll_status,
            last_error: r.last_error,
            last_imported_tag: r.last_imported_tag,
            created_at: r.created_at,
            mode: r.mode,
        }
    }
}

/// Wurde dieses Release für Spiel/Plattform schon importiert (oder gibt es den Build schon)?
async fn already_imported(
    state: &AppState,
    link: &LinkRow,
    tag: &str,
    version: &str,
) -> AppResult<bool> {
    let row: Option<(i64,)> = sqlx::query_as(
        "SELECT 1 FROM github_imports WHERE game_id = ? AND repo = ? AND tag = ? AND platform = ?",
    )
    .bind(&link.game_id)
    .bind(link.repo.to_lowercase())
    .bind(tag)
    .bind(&link.platform)
    .fetch_optional(&state.db)
    .await?;
    if row.is_some() {
        return Ok(true);
    }
    // Automatisch bereinigte Versionen nicht wieder hereinholen
    let build: Option<(i64,)> = sqlx::query_as(
        "SELECT 1 FROM versions v WHERE v.game_id = ? AND v.version = ? AND (v.pruned_at IS NOT NULL \
         OR EXISTS (SELECT 1 FROM builds b WHERE b.version_id = v.id AND b.platform = ?))",
    )
    .bind(&link.game_id)
    .bind(version)
    .bind(&link.platform)
    .fetch_optional(&state.db)
    .await?;
    Ok(build.is_some()
        || jobs::import_in_progress(state, &link.game_id, version, &link.platform).await?)
}

/// Startet den Import eines Releases für eine Verknüpfung (falls passend und noch nicht importiert).
pub async fn import_release_for_link(
    state: &AppState,
    link: &LinkRow,
    release: &GhRelease,
) -> AppResult<Option<JobDto>> {
    if release.draft || (release.prerelease && !link.prereleases_as_beta) {
        return Ok(None);
    }
    let Some(asset) = release
        .assets
        .iter()
        .find(|a| util::glob_match(&link.asset_pattern, &a.name))
    else {
        return Ok(None);
    };
    let version = util::version_from_tag(&release.tag_name);
    if !vibe_source_protocol::is_valid_version(&version) {
        tracing::warn!(
            "GitHub-Tag `{}` ist keine gültige Version – übersprungen",
            release.tag_name
        );
        return Ok(None);
    }
    if already_imported(state, link, &release.tag_name, &version).await? {
        return Ok(None);
    }
    let channel = if release.prerelease {
        "beta".to_string()
    } else {
        link.channel.clone()
    };
    let params = BuildImportParams {
        game_id: link.game_id.clone(),
        version,
        platform: link.platform.clone(),
        // Im Manifest-Modus ist das passende Asset die `manifest.json` des Releases.
        source: if link.mode == LINK_MODE_MANIFEST {
            BuildSource::GithubManifest {
                repo: link.repo.clone(),
                release_id: release.id,
                manifest_asset_id: asset.id,
            }
        } else {
            BuildSource::Github {
                repo: link.repo.clone(),
                asset_id: asset.id,
            }
        },
        format: Default::default(),
        launch: None,
        replace: false,
        base_build_id: None,
        create_version: Some(NewVersion {
            title: release
                .name
                .clone()
                .filter(|n| !n.trim().is_empty() && *n != release.tag_name),
            changelog: release.body.clone(),
            channel: Some(channel),
            released_at: release.published_at.clone(),
            publish: link.publish,
        }),
        github_tag: Some(release.tag_name.clone()),
        github_link_id: Some(link.id.clone()),
    };
    let job = jobs::enqueue_build_import(state, params, None).await?;
    state
        .audit(
            None,
            "github.auto_import",
            Some(&link.game_id),
            json!({ "repo": link.repo, "tag": release.tag_name, "job": job.id }),
            None,
        )
        .await;
    Ok(Some(job))
}

/// Fragt die Releases einer Verknüpfung ab und startet Importe für neue Releases.
pub async fn poll_link(state: &AppState, link: &LinkRow, use_etag: bool) -> AppResult<Vec<JobDto>> {
    let now = util::now();
    let res = state
        .github
        .releases(
            &link.repo,
            10,
            if use_etag { link.etag.as_deref() } else { None },
        )
        .await;
    let (items, etag) = match res {
        Ok(ReleasesResult::NotModified) => {
            sqlx::query("UPDATE github_links SET last_poll_at = ?, last_poll_status = 'not_modified' WHERE id = ?")
                .bind(&now)
                .bind(&link.id)
                .execute(&state.db)
                .await?;
            return Ok(vec![]);
        }
        Ok(ReleasesResult::Releases { items, etag }) => (items, etag),
        Err(e) => {
            sqlx::query("UPDATE github_links SET last_poll_at = ?, last_poll_status = 'error', last_error = ? WHERE id = ?")
                .bind(&now)
                .bind(&e.message)
                .bind(&link.id)
                .execute(&state.db)
                .await?;
            return Err(e);
        }
    };
    // Beim ersten Abruf nur das neueste passende Release importieren, später alle neuen (älteste zuerst)
    let mut candidates: Vec<&GhRelease> = items
        .iter()
        .filter(|r| !r.draft && (!r.prerelease || link.prereleases_as_beta))
        .filter(|r| {
            r.assets
                .iter()
                .any(|a| util::glob_match(&link.asset_pattern, &a.name))
        })
        .collect();
    if link.last_poll_at.is_none() && link.last_imported_tag.is_none() {
        candidates.truncate(1);
    }
    let mut jobs = Vec::new();
    let mut error = None;
    for r in candidates.into_iter().rev() {
        match import_release_for_link(state, link, r).await {
            Ok(Some(j)) => jobs.push(j),
            Ok(None) => {}
            Err(e) => error = Some(e.message),
        }
    }
    sqlx::query("UPDATE github_links SET last_poll_at = ?, last_poll_status = ?, last_error = ?, etag = ? WHERE id = ?")
        .bind(&now)
        .bind(if error.is_some() { "error" } else { "ok" })
        .bind(&error)
        .bind(etag)
        .bind(&link.id)
        .execute(&state.db)
        .await?;
    Ok(jobs)
}

/// Ein Durchlauf über alle Auto-Import-Verknüpfungen.
pub async fn poll_all(state: &AppState) {
    let links: Vec<LinkRow> = match sqlx::query_as(&format!(
        "SELECT {LINK_COLS} FROM github_links WHERE auto_import = 1"
    ))
    .fetch_all(&state.db)
    .await
    {
        Ok(l) => l,
        Err(e) => {
            tracing::warn!("GitHub-Poll: {e}");
            return;
        }
    };
    for link in links {
        match poll_link(state, &link, true).await {
            Ok(jobs) if !jobs.is_empty() => {
                tracing::info!(repo = %link.repo, "{} Import(e) gestartet", jobs.len())
            }
            Ok(_) => {}
            Err(e) => tracing::warn!(repo = %link.repo, "GitHub-Poll fehlgeschlagen: {e}"),
        }
    }
}

type HmacSha256 = Hmac<Sha256>;

/// Prüft `X-Hub-Signature-256: sha256=<hex>`.
pub fn verify_signature(secret: &str, body: &[u8], header: Option<&str>) -> bool {
    let Some(sig) = header.and_then(|h| h.trim().strip_prefix("sha256=")) else {
        return false;
    };
    let Ok(sig) = hex::decode(sig) else {
        return false;
    };
    let mut mac =
        HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC akzeptiert jede Schlüssellänge");
    mac.update(body);
    mac.verify_slice(&sig).is_ok()
}

#[derive(Deserialize)]
struct WebhookPayload {
    #[serde(default)]
    action: Option<String>,
    #[serde(default)]
    release: Option<GhRelease>,
    #[serde(default)]
    repository: Option<WebhookRepo>,
}

#[derive(Deserialize)]
struct WebhookRepo {
    full_name: String,
}

/// `POST /hooks/github`
pub async fn webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Response> {
    let Some(secret) = state.config.github_webhook_secret.as_deref() else {
        return Err(AppError::not_found("Webhook ist nicht konfiguriert"));
    };
    let sig = headers
        .get("x-hub-signature-256")
        .and_then(|v| v.to_str().ok());
    if !verify_signature(secret, &body, sig) {
        return Err(AppError::new(
            StatusCode::UNAUTHORIZED,
            "invalid_signature",
            "Ungültige Signatur",
        ));
    }
    let event = headers
        .get("x-github-event")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    match event {
        "ping" => {
            return Ok((
                StatusCode::OK,
                axum::Json(json!({ "ok": true, "event": "ping" })),
            )
                .into_response())
        }
        "release" => {}
        _ => {
            return Ok((
                StatusCode::OK,
                axum::Json(json!({ "ok": true, "ignored": event })),
            )
                .into_response())
        }
    }
    let payload: WebhookPayload = serde_json::from_slice(&body)
        .map_err(|e| AppError::bad_request(format!("Ungültiges JSON: {e}")))?;
    if payload.action.as_deref() != Some("published") {
        return Ok((
            StatusCode::OK,
            axum::Json(json!({ "ok": true, "ignored": payload.action })),
        )
            .into_response());
    }
    let (Some(release), Some(repo)) = (payload.release, payload.repository) else {
        return Err(AppError::bad_request("release/repository fehlt"));
    };
    let links: Vec<LinkRow> = sqlx::query_as(&format!(
        "SELECT {LINK_COLS} FROM github_links WHERE auto_import = 1 AND lower(repo) = lower(?)"
    ))
    .bind(&repo.full_name)
    .fetch_all(&state.db)
    .await?;
    let mut started = Vec::new();
    for link in &links {
        match import_release_for_link(&state, link, &release).await {
            Ok(Some(job)) => started.push(job.id),
            Ok(None) => {}
            Err(e) => tracing::warn!(repo = %repo.full_name, "Webhook-Import: {e}"),
        }
    }
    Ok((
        StatusCode::ACCEPTED,
        axum::Json(json!({ "ok": true, "jobs": started })),
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature() {
        // Beispiel aus der GitHub-Dokumentation
        let secret = "It's a Secret to Everybody";
        let body = b"Hello, World!";
        let sig = "sha256=757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17";
        assert!(verify_signature(secret, body, Some(sig)));
        assert!(!verify_signature(secret, b"Hello, World", Some(sig)));
        assert!(!verify_signature(secret, body, None));
        assert!(!verify_signature(secret, body, Some("sha1=abc")));
    }

    #[test]
    fn link_modes() {
        assert_eq!(resolve_link_mode(None, "*-windows.zip").unwrap(), "asset");
        assert_eq!(
            resolve_link_mode(None, "manifest.json").unwrap(),
            "manifest"
        );
        assert_eq!(
            resolve_link_mode(None, " Manifest.JSON ").unwrap(),
            "manifest"
        );
        assert_eq!(resolve_link_mode(None, "*.json").unwrap(), "asset");
        assert_eq!(
            resolve_link_mode(Some("manifest"), "*.json").unwrap(),
            "manifest"
        );
        assert_eq!(
            resolve_link_mode(Some("asset"), "manifest.json").unwrap(),
            "asset"
        );
        assert!(resolve_link_mode(Some("zip"), "x").is_err());
    }

    #[test]
    fn repos() {
        assert!(validate_repo("vibec-studios/salzwind").is_ok());
        assert!(validate_repo("a/b.c_d").is_ok());
        assert!(validate_repo("a").is_err());
        assert!(validate_repo("a/b/c").is_err());
        assert!(validate_repo("a/..").is_err());
        assert!(validate_repo("../x").is_err());
    }
}
