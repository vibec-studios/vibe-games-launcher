//! Anmeldung an Sources (PROTOCOL.md §5).
//!
//! * `auth.mode = "key"`: Zugangsschlüssel im Schlüsselbund, gesendet als `Authorization: Bearer <key>`.
//! * `auth.mode = "account"`: Konto-API. Das Refresh-Token liegt im Schlüsselbund, das Access-Token nur im
//!   Speicher. Läuft es ab (oder antwortet der Server mit 401), wird es einmal erneuert – pro Source
//!   serialisiert, damit ein rotiertes Refresh-Token nie doppelt benutzt wird.
//! * Anmeldedaten gehen **nur** an den Ursprung der Source ([`same_origin`]).

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use url::Url;
use vibe_source_protocol::{
    current_platform, is_plausible_email, is_valid_username, resolve_url, same_origin, AccountUser,
    AuthMode, ChangePasswordRequest, GameTokenRequest, GameTokenResponse, LoginRequest, Platform,
    RefreshRequest, RegisterRequest, SourceAuth, TokenResponse, MIN_PASSWORD_LEN,
};

use crate::error::{Error, Result};
use crate::events::{self, EventSink};
use crate::http::{api_error, JSON_TIMEOUT};
use crate::secrets::{secret_key, SecretStore};
use crate::store;

/// Was der Kern über eine Source wissen muss, um Anfragen zu stellen.
#[derive(Debug, Clone)]
pub struct SourceCtx {
    pub base: Url,
    pub key: String,
    pub auth: SourceAuth,
}

impl SourceCtx {
    pub fn public(base: Url) -> Self {
        let key = crate::config::source_key(&base);
        SourceCtx {
            base,
            key,
            auth: SourceAuth::default(),
        }
    }

    /// URL eines Endpunkts der Konto-API (`<basis>/<auth.api>/<path>`).
    pub fn api_url(&self, path: &str) -> Result<Url> {
        let mut api = self.auth.api_base().trim().to_string();
        if !api.ends_with('/') {
            api.push('/');
        }
        let api_base = resolve_url(&self.base, &api)?;
        if !same_origin(&self.base, &api_base) {
            return Err(Error::new(
                "foreign_api",
                "Die Konto-API liegt nicht auf dem Server der Source",
            ));
        }
        Ok(resolve_url(&api_base, path)?)
    }
}

struct Session {
    access_token: String,
    expires_at: Instant,
}

impl Session {
    fn fresh(&self) -> bool {
        self.expires_at > Instant::now() + Duration::from_secs(30)
    }
}

pub struct AuthManager {
    http: Client,
    secrets: Arc<dyn SecretStore>,
    install_id: String,
    accounts_file: PathBuf,
    events: Arc<dyn EventSink>,
    /// Angemeldete Nutzer je Source (nicht geheim, nur zur Anzeige; `accounts.json`).
    users: Mutex<BTreeMap<String, AccountUser>>,
    sessions: Mutex<HashMap<String, Session>>,
    locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

fn device_name() -> String {
    let p = Platform::from_id(current_platform())
        .map(|p| p.label())
        .unwrap_or("Desktop");
    format!("Vibe Games Launcher ({p})")
}

impl AuthManager {
    pub fn new(
        http: Client,
        secrets: Arc<dyn SecretStore>,
        install_id: String,
        accounts_file: PathBuf,
        events: Arc<dyn EventSink>,
    ) -> Self {
        let users = store::read_json(&accounts_file)
            .ok()
            .flatten()
            .unwrap_or_default();
        AuthManager {
            http,
            secrets,
            install_id,
            accounts_file,
            events,
            users: Mutex::new(users),
            sessions: Mutex::new(HashMap::new()),
            locks: Mutex::new(HashMap::new()),
        }
    }

    // ---- Geheimnisse (blockierende Schlüsselbund-Aufrufe außerhalb des Async-Kontexts) ----

    async fn secret_get(&self, base: &Url, kind: &str) -> Result<Option<String>> {
        let s = self.secrets.clone();
        let k = secret_key(&self.install_id, base, kind);
        tokio::task::spawn_blocking(move || s.get(&k)).await?
    }

    async fn secret_set(&self, base: &Url, kind: &str, value: String) -> Result<()> {
        let s = self.secrets.clone();
        let k = secret_key(&self.install_id, base, kind);
        tokio::task::spawn_blocking(move || s.set(&k, &value)).await?
    }

    async fn secret_delete(&self, base: &Url, kind: &str) -> Result<()> {
        let s = self.secrets.clone();
        let k = secret_key(&self.install_id, base, kind);
        tokio::task::spawn_blocking(move || s.delete(&k)).await?
    }

    fn lock_for(&self, base: &Url) -> Arc<tokio::sync::Mutex<()>> {
        self.locks
            .lock()
            .entry(base.as_str().to_string())
            .or_default()
            .clone()
    }

    fn save_users(&self) {
        let users = self.users.lock().clone();
        if let Err(e) = store::write_json_atomic(&self.accounts_file, &users) {
            tracing::warn!("accounts.json konnte nicht gespeichert werden: {e}");
        }
    }

    // ---- Status ----

    /// Angemeldeter Nutzer (zuletzt bekannter Stand).
    pub fn user(&self, base: &Url) -> Option<AccountUser> {
        self.users.lock().get(base.as_str()).cloned()
    }

    pub async fn has_key(&self, ctx: &SourceCtx) -> bool {
        matches!(self.secret_get(&ctx.base, "key").await, Ok(Some(_)))
    }

    async fn has_refresh(&self, ctx: &SourceCtx) -> bool {
        matches!(self.secret_get(&ctx.base, "refresh").await, Ok(Some(_)))
    }

    /// Liegen Anmeldedaten vor, die [`Self::bearer`] für `ctx` senden würde (Schlüssel bzw.
    /// Refresh-Token)? Anders als [`Self::is_signed_in`] ohne Blick auf die Anzeige-Daten.
    pub async fn has_credentials(&self, ctx: &SourceCtx) -> bool {
        match ctx.auth.mode {
            AuthMode::None => false,
            AuthMode::Key => self.has_key(ctx).await,
            AuthMode::Account => self.has_refresh(ctx).await,
        }
    }

    /// Hat die Oberfläche Anmeldedaten für diese Source?
    pub async fn is_signed_in(&self, ctx: &SourceCtx) -> bool {
        match ctx.auth.mode {
            AuthMode::None => false,
            AuthMode::Key => self.has_key(ctx).await,
            AuthMode::Account => self.user(&ctx.base).is_some() && self.has_refresh(ctx).await,
        }
    }

    // ---- Konto-API ----

    fn require_account(ctx: &SourceCtx) -> Result<()> {
        if ctx.auth.mode != AuthMode::Account {
            return Err(Error::new(
                "no_accounts",
                "Diese Source bietet keine Konten an",
            ));
        }
        Ok(())
    }

    pub async fn register(
        &self,
        ctx: &SourceCtx,
        email: &str,
        username: &str,
        password: &str,
    ) -> Result<AccountUser> {
        Self::require_account(ctx)?;
        if !ctx.auth.registration {
            return Err(Error::new(
                "registration_closed",
                "Diese Source erlaubt keine Registrierung im Launcher",
            ));
        }
        let email = email.trim();
        let username = username.trim();
        if !is_plausible_email(email) {
            return Err(Error::new(
                "validation_failed",
                "Bitte eine gültige E-Mail-Adresse eingeben",
            ));
        }
        if !is_valid_username(username) {
            return Err(Error::new(
                "validation_failed",
                "Nutzername: 3–24 Zeichen (Buchstaben, Ziffern, _ . -), beginnt mit Buchstabe oder Ziffer",
            ));
        }
        if password.chars().count() < MIN_PASSWORD_LEN {
            return Err(Error::new(
                "validation_failed",
                format!("Das Passwort braucht mindestens {MIN_PASSWORD_LEN} Zeichen"),
            ));
        }
        let url = ctx.api_url("auth/register")?;
        let body = RegisterRequest {
            email: email.into(),
            username: username.into(),
            password: password.into(),
        };
        let resp = self
            .http
            .post(url)
            .json(&body)
            .timeout(JSON_TIMEOUT)
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(api_error(resp).await);
        }
        let tr: TokenResponse = resp.json().await?;
        self.accept_tokens(ctx, tr).await
    }

    pub async fn login(&self, ctx: &SourceCtx, login: &str, password: &str) -> Result<AccountUser> {
        Self::require_account(ctx)?;
        if login.trim().is_empty() || password.is_empty() {
            return Err(Error::new(
                "validation_failed",
                "Bitte E-Mail oder Nutzername und Passwort eingeben",
            ));
        }
        let url = ctx.api_url("auth/login")?;
        let body = LoginRequest {
            login: login.trim().into(),
            password: password.into(),
            device: Some(device_name()),
        };
        let resp = self
            .http
            .post(url)
            .json(&body)
            .timeout(JSON_TIMEOUT)
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(api_error(resp).await);
        }
        let tr: TokenResponse = resp.json().await?;
        self.accept_tokens(ctx, tr).await
    }

    async fn accept_tokens(&self, ctx: &SourceCtx, tr: TokenResponse) -> Result<AccountUser> {
        self.secret_set(&ctx.base, "refresh", tr.refresh_token)
            .await?;
        self.sessions.lock().insert(
            ctx.base.as_str().to_string(),
            Session {
                access_token: tr.access_token,
                expires_at: Instant::now() + Duration::from_secs(tr.expires_in.max(1)),
            },
        );
        let changed = self
            .users
            .lock()
            .insert(ctx.base.as_str().to_string(), tr.user.clone())
            .as_ref()
            != Some(&tr.user);
        if changed {
            self.save_users();
            self.events.emit(
                events::AUTH_CHANGED,
                serde_json::json!({ "source": ctx.base.as_str() }),
            );
        }
        Ok(tr.user)
    }

    /// Meldet lokal ab (ohne Server) und benachrichtigt die Oberfläche.
    async fn drop_login(&self, ctx: &SourceCtx) {
        self.sessions.lock().remove(ctx.base.as_str());
        let _ = self.secret_delete(&ctx.base, "refresh").await;
        if self.users.lock().remove(ctx.base.as_str()).is_some() {
            self.save_users();
        }
        self.events.emit(
            events::AUTH_CHANGED,
            serde_json::json!({ "source": ctx.base.as_str() }),
        );
    }

    pub async fn logout(&self, ctx: &SourceCtx) -> Result<()> {
        let lock = self.lock_for(&ctx.base);
        let _g = lock.lock().await;
        if let Ok(Some(rt)) = self.secret_get(&ctx.base, "refresh").await {
            if let Ok(url) = ctx.api_url("auth/logout") {
                // Abmelden am Server ist „best effort“ – lokal wird in jedem Fall abgemeldet.
                let _ = self
                    .http
                    .post(url)
                    .json(&RefreshRequest { refresh_token: rt })
                    .timeout(JSON_TIMEOUT)
                    .send()
                    .await;
            }
        }
        self.drop_login(ctx).await;
        Ok(())
    }

    pub async fn me(&self, ctx: &SourceCtx) -> Result<AccountUser> {
        Self::require_account(ctx)?;
        let url = ctx.api_url("me")?;
        let resp = self
            .send(ctx, &url, |c| c.get(url.clone()).timeout(JSON_TIMEOUT))
            .await?;
        if !resp.status().is_success() {
            return Err(api_error(resp).await);
        }
        let user: AccountUser = resp.json().await?;
        self.users
            .lock()
            .insert(ctx.base.as_str().to_string(), user.clone());
        self.save_users();
        Ok(user)
    }

    pub async fn change_password(&self, ctx: &SourceCtx, current: &str, new: &str) -> Result<()> {
        Self::require_account(ctx)?;
        if new.chars().count() < MIN_PASSWORD_LEN {
            return Err(Error::new(
                "validation_failed",
                format!("Das neue Passwort braucht mindestens {MIN_PASSWORD_LEN} Zeichen"),
            ));
        }
        let url = ctx.api_url("me/password")?;
        let body = ChangePasswordRequest {
            current_password: current.into(),
            new_password: new.into(),
        };
        let resp = self
            .send(ctx, &url, |c| {
                c.post(url.clone()).json(&body).timeout(JSON_TIMEOUT)
            })
            .await?;
        if !resp.status().is_success() {
            return Err(api_error(resp).await);
        }
        Ok(())
    }

    /// Spiel-Token für einen Spielstart (nur wenn angemeldet und `auth.gameTokens`).
    pub async fn game_token(
        &self,
        ctx: &SourceCtx,
        game_id: &str,
    ) -> Result<Option<GameTokenResponse>> {
        if ctx.auth.mode != AuthMode::Account
            || !ctx.auth.game_tokens
            || self.user(&ctx.base).is_none()
        {
            return Ok(None);
        }
        let url = ctx.api_url("auth/game-token")?;
        let body = GameTokenRequest {
            game_id: game_id.into(),
        };
        let resp = self
            .send(ctx, &url, |c| {
                c.post(url.clone()).json(&body).timeout(JSON_TIMEOUT)
            })
            .await?;
        if !resp.status().is_success() {
            return Err(api_error(resp).await);
        }
        Ok(Some(resp.json().await?))
    }

    // ---- Zugangsschlüssel ----

    pub async fn set_key(&self, ctx: &SourceCtx, key: &str) -> Result<()> {
        let key = key.trim();
        if key.is_empty() || key.len() > 2048 || key.chars().any(|c| c.is_control() || c == ' ') {
            return Err(Error::new(
                "validation_failed",
                "Ungültiger Zugangsschlüssel",
            ));
        }
        self.secret_set(&ctx.base, "key", key.to_string()).await?;
        self.events.emit(
            events::AUTH_CHANGED,
            serde_json::json!({ "source": ctx.base.as_str() }),
        );
        Ok(())
    }

    pub async fn clear_key(&self, ctx: &SourceCtx) -> Result<()> {
        self.secret_delete(&ctx.base, "key").await?;
        self.events.emit(
            events::AUTH_CHANGED,
            serde_json::json!({ "source": ctx.base.as_str() }),
        );
        Ok(())
    }

    /// Entfernt alle Anmeldedaten einer Source (beim Entfernen der Source).
    pub async fn forget(&self, base: &Url) {
        self.sessions.lock().remove(base.as_str());
        let _ = self.secret_delete(base, "refresh").await;
        let _ = self.secret_delete(base, "key").await;
        if self.users.lock().remove(base.as_str()).is_some() {
            self.save_users();
        }
    }

    // ---- Anfragen mit Anmeldung ----

    /// Bearer-Token für `url` – nur wenn `url` zum Ursprung der Source gehört.
    pub async fn bearer(&self, ctx: &SourceCtx, url: &Url) -> Result<Option<String>> {
        if !same_origin(&ctx.base, url) {
            return Ok(None);
        }
        match ctx.auth.mode {
            AuthMode::None => Ok(None),
            AuthMode::Key => self.secret_get(&ctx.base, "key").await,
            AuthMode::Account => {
                if let Some(s) = self.sessions.lock().get(ctx.base.as_str()) {
                    if s.fresh() {
                        return Ok(Some(s.access_token.clone()));
                    }
                }
                if !self.has_refresh(ctx).await {
                    return Ok(None);
                }
                let stale = self
                    .sessions
                    .lock()
                    .get(ctx.base.as_str())
                    .map(|s| s.access_token.clone());
                self.refresh(ctx, stale.as_deref()).await
            }
        }
    }

    /// Erneuert das Access-Token. `stale` ist das Token, das gerade abgelehnt wurde bzw. abgelaufen ist –
    /// hat ein anderer Task inzwischen erneuert, wird dessen Ergebnis verwendet.
    async fn refresh(&self, ctx: &SourceCtx, stale: Option<&str>) -> Result<Option<String>> {
        let lock = self.lock_for(&ctx.base);
        let _g = lock.lock().await;
        if let Some(s) = self.sessions.lock().get(ctx.base.as_str()) {
            if Some(s.access_token.as_str()) != stale && s.fresh() {
                return Ok(Some(s.access_token.clone()));
            }
        }
        let Some(rt) = self.secret_get(&ctx.base, "refresh").await? else {
            return Ok(None);
        };
        let url = ctx.api_url("auth/refresh")?;
        let resp = self
            .http
            .post(url)
            .json(&RefreshRequest { refresh_token: rt })
            .timeout(JSON_TIMEOUT)
            .send()
            .await?;
        let status = resp.status();
        if status.is_success() {
            let tr: TokenResponse = resp.json().await?;
            let token = tr.access_token.clone();
            self.accept_tokens(ctx, tr).await?;
            return Ok(Some(token));
        }
        if status == StatusCode::UNAUTHORIZED
            || status == StatusCode::BAD_REQUEST
            || status == StatusCode::FORBIDDEN
        {
            // Refresh-Token ungültig (abgelaufen, widerrufen, Konto gesperrt) → lokal abmelden.
            let err = api_error(resp).await;
            tracing::info!("Sitzung bei {} beendet: {err}", ctx.base);
            self.drop_login(ctx).await;
            events::notify(
                self.events.as_ref(),
                "warning",
                "Deine Sitzung ist abgelaufen – bitte melde dich erneut an.",
            );
            return Ok(None);
        }
        Err(api_error(resp).await)
    }

    /// Sendet eine Anfrage mit Anmeldedaten (falls vorhanden und gleicher Ursprung). Bei `401` wird das
    /// Access-Token einmal erneuert und die Anfrage wiederholt.
    pub async fn send<F>(&self, ctx: &SourceCtx, url: &Url, build: F) -> Result<Response>
    where
        F: Fn(&Client) -> RequestBuilder,
    {
        let token = self.bearer(ctx, url).await?;
        let mut rb = build(&self.http);
        if let Some(t) = &token {
            rb = rb.bearer_auth(t);
        }
        let resp = rb.send().await?;
        if resp.status() == StatusCode::UNAUTHORIZED
            && ctx.auth.mode == AuthMode::Account
            && same_origin(&ctx.base, url)
            && self.has_refresh(ctx).await
        {
            if let Some(t2) = self.refresh(ctx, token.as_deref()).await? {
                return Ok(build(&self.http).bearer_auth(t2).send().await?);
            }
        }
        Ok(resp)
    }

    pub fn http(&self) -> &Client {
        &self.http
    }
}
