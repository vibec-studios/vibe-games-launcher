//! Zugriffsschutz der öffentlichen Endpunkte (`auth.required`) und der Erweiterungspunkt
//! [`DownloadAuth`] für Hosts.

use std::net::IpAddr;
use std::sync::Arc;

use async_trait::async_trait;
use axum::http::{HeaderMap, StatusCode};
use sqlx::SqlitePool;
use vibe_source_protocol::{AuthMode, AuthRequired};

use crate::error::AppError;
use crate::state::AppState;
use crate::util;

/// Welche Ressource angefragt wird.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resource<'a> {
    /// `games/<id>/manifest.json`
    Manifest { game_id: &'a str },
    /// `files/<sha256>`
    File { sha256: &'a str },
    /// `media/<name>`
    Media { name: &'a str },
    /// `source.json` und Early-Access-Endpunkte (Anmeldung freiwillig, schaltet Programme frei).
    Catalog,
}

/// Anfrage an [`DownloadAuth::authenticate`].
#[derive(Debug, Clone, Copy)]
pub struct DownloadAuthRequest<'a> {
    /// Bearer-Token aus `Authorization: Bearer …`.
    pub token: &'a str,
    pub headers: &'a HeaderMap,
    pub resource: Resource<'a>,
    pub client_ip: Option<IpAddr>,
}

/// Angemeldete Partei (Konto, Zugangsschlüssel, …).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Principal {
    pub id: String,
    pub name: Option<String>,
}

/// Ablehnung einer Anmeldung (wird als `{error:{code,message}}` ausgeliefert).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthRejection {
    pub status: StatusCode,
    pub code: String,
    pub message: String,
}

impl AuthRejection {
    /// `401 invalid_token`
    pub fn invalid_token(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            code: "invalid_token".into(),
            message: message.into(),
        }
    }
    /// `403 forbidden`
    pub fn forbidden(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            code: "forbidden".into(),
            message: message.into(),
        }
    }
    /// `403 account_disabled`
    pub fn account_disabled() -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            code: "account_disabled".into(),
            message: "Konto gesperrt".into(),
        }
    }
}

impl From<AuthRejection> for AppError {
    fn from(r: AuthRejection) -> Self {
        let mut e = AppError::new(r.status, r.code, r.message);
        e.www_authenticate = r.status == StatusCode::UNAUTHORIZED;
        e
    }
}

/// Prüft `Authorization: Bearer …` für geschützte Downloads.
///
/// Der Mini-Server nutzt die eingebauten Zugangsschlüssel ([`DownloadAuthMode::AccessKeys`]); das
/// offizielle Backend prüft hier seine Konto-JWTs.
#[async_trait]
pub trait DownloadAuth: Send + Sync + 'static {
    /// `auth.mode`, das in `source.json` angekündigt wird (sofern der Host `auth` nicht überschreibt).
    fn mode(&self) -> AuthMode {
        AuthMode::Account
    }

    /// Prüft das Token. `Ok` erlaubt den Zugriff.
    async fn authenticate(&self, req: DownloadAuthRequest<'_>) -> Result<Principal, AuthRejection>;
}

/// Art der Download-Anmeldung eines Hosts.
#[derive(Clone, Default)]
pub enum DownloadAuthMode {
    /// Keine Anmeldung – alles öffentlich (`auth.required` wird ignoriert).
    None,
    /// Eingebaute Zugangsschlüssel (`auth.mode = "key"`), verwaltet in der Admin-UI.
    #[default]
    AccessKeys,
    /// Eigene Prüfung (z. B. Konten des Backends).
    Custom(Arc<dyn DownloadAuth>),
}

/// Eingebaute Zugangsschlüssel aus der Datenbank (Tabelle `access_keys`, SHA-256-Hash).
pub struct AccessKeyAuth {
    pub(crate) db: SqlitePool,
}

/// Präfix aller Zugangsschlüssel.
pub const ACCESS_KEY_PREFIX: &str = "vgk_";

#[async_trait]
impl DownloadAuth for AccessKeyAuth {
    fn mode(&self) -> AuthMode {
        AuthMode::Key
    }

    async fn authenticate(&self, req: DownloadAuthRequest<'_>) -> Result<Principal, AuthRejection> {
        let hash = util::sha256_hex(req.token.as_bytes());
        let row: Option<(String, String, Option<String>, Option<String>, Option<String>)> = sqlx::query_as(
            "SELECT id, name, expires_at, revoked_at, last_used_at FROM access_keys WHERE key_hash = ?",
        )
        .bind(&hash)
        .fetch_optional(&self.db)
        .await
        .map_err(|e| {
            tracing::error!("access_keys: {e}");
            AuthRejection::invalid_token("Zugangsschlüssel konnte nicht geprüft werden")
        })?;
        let Some((id, name, expires_at, revoked_at, last_used)) = row else {
            return Err(AuthRejection::invalid_token("Unbekannter Zugangsschlüssel"));
        };
        if revoked_at.is_some() {
            return Err(AuthRejection::invalid_token(
                "Zugangsschlüssel wurde widerrufen",
            ));
        }
        let now = chrono::Utc::now();
        if expires_at
            .as_deref()
            .and_then(util::parse_time)
            .is_some_and(|t| t < now)
        {
            return Err(AuthRejection::invalid_token(
                "Zugangsschlüssel ist abgelaufen",
            ));
        }
        // last_used_at höchstens alle 5 Minuten schreiben
        let stale = last_used
            .as_deref()
            .and_then(util::parse_time)
            .is_none_or(|t| now - t > chrono::Duration::minutes(5));
        if stale {
            let _ = sqlx::query("UPDATE access_keys SET last_used_at = ? WHERE id = ?")
                .bind(util::now())
                .bind(&id)
                .execute(&self.db)
                .await;
        }
        Ok(Principal {
            id,
            name: Some(name),
        })
    }
}

/// Erzwingt `auth.required` für eine Ressource. Admin-Sitzungen haben immer Zugriff.
///
/// Liefert die angemeldete Partei, falls dafür ein Token geprüft wurde.
pub(crate) async fn check_access(
    state: &AppState,
    headers: &HeaderMap,
    client_ip: Option<IpAddr>,
    resource: Resource<'_>,
) -> Result<Option<Principal>, AppError> {
    let Some(provider) = state.download_auth.as_ref() else {
        return Ok(None);
    };
    let required = state.effective_auth().required;
    let needs = match (required, resource) {
        (AuthRequired::None, _) => false,
        (AuthRequired::Downloads, Resource::File { .. }) => true,
        (AuthRequired::Downloads, _) => false,
        (AuthRequired::All, Resource::Catalog) => false,
        (AuthRequired::All, _) => true,
    };
    if !needs {
        return Ok(None);
    }
    if crate::admin::session::session_from_headers(state, headers)
        .await
        .is_some()
    {
        return Ok(None);
    }
    let Some(token) = util::bearer_token(headers) else {
        return Err(AppError::auth_required());
    };
    provider
        .authenticate(DownloadAuthRequest {
            token,
            headers,
            resource,
            client_ip,
        })
        .await
        .map(Some)
        .map_err(Into::into)
}

/// Angemeldete Partei, falls ein gültiges Bearer-Token mitgeschickt wurde – ohne Fehler, wenn nicht
/// (für Ressourcen, die auch ohne Anmeldung erreichbar sind, z. B. `source.json`).
pub(crate) async fn optional_principal(
    state: &AppState,
    headers: &HeaderMap,
    client_ip: Option<IpAddr>,
    resource: Resource<'_>,
) -> Option<Principal> {
    let provider = state.download_auth.as_ref()?;
    let token = util::bearer_token(headers)?;
    provider
        .authenticate(DownloadAuthRequest {
            token,
            headers,
            resource,
            client_ip,
        })
        .await
        .ok()
}

/// Wie [`optional_principal`], aber mit Fehler, wenn keine gültige Anmeldung vorliegt.
pub(crate) async fn required_principal(
    state: &AppState,
    headers: &HeaderMap,
    client_ip: Option<IpAddr>,
    resource: Resource<'_>,
) -> Result<Principal, AppError> {
    let Some(provider) = state.download_auth.as_ref() else {
        return Err(AppError::new(
            axum::http::StatusCode::NOT_IMPLEMENTED,
            "not_supported",
            "Diese Source hat keine Anmeldung",
        ));
    };
    let Some(token) = util::bearer_token(headers) else {
        return Err(AppError::auth_required());
    };
    provider
        .authenticate(DownloadAuthRequest {
            token,
            headers,
            resource,
            client_ip,
        })
        .await
        .map_err(Into::into)
}

/// Ist für diese Ressource eine Anmeldung nötig? (für `Cache-Control: private`)
pub(crate) fn is_protected(state: &AppState, resource: Resource<'_>) -> bool {
    if state.download_auth.is_none() {
        return false;
    }
    matches!(
        (state.effective_auth().required, resource),
        (AuthRequired::All, _) | (AuthRequired::Downloads, Resource::File { .. })
    )
}
