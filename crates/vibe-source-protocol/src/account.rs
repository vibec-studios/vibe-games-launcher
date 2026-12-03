//! Konto-API für Sources mit `auth.mode = "account"` (z. B. die offizielle Source games.henny.dev).
//!
//! Alle Pfade relativ zu `<source-basis>/<auth.api>` (Standard `api/v1`):
//!
//! | Methode | Pfad | Body | Antwort |
//! |---|---|---|---|
//! | POST | `auth/register` | [`RegisterRequest`] | `201` [`TokenResponse`] |
//! | POST | `auth/login` | [`LoginRequest`] | [`TokenResponse`] |
//! | POST | `auth/refresh` | [`RefreshRequest`] | [`TokenResponse`] (Refresh-Token wird rotiert) |
//! | POST | `auth/logout` | [`RefreshRequest`] | `204` |
//! | POST | `auth/game-token` | [`GameTokenRequest`] | [`GameTokenResponse`] |
//! | GET | `me` | – | [`AccountUser`] |
//! | POST | `me/password` | [`ChangePasswordRequest`] | `204` (alle anderen Sitzungen werden abgemeldet) |
//!
//! Access-Tokens sind JWTs (EdDSA/Ed25519), öffentlich prüfbar über `GET /.well-known/jwks.json`.
//! Siehe [`JwtClaims`].

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RegisterRequest {
    pub email: String,
    /// 3–24 Zeichen, `[A-Za-z0-9_.-]`, Groß-/Kleinschreibung wird beim Vergleich ignoriert.
    pub username: String,
    /// Mindestens 10 Zeichen.
    pub password: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LoginRequest {
    /// E-Mail-Adresse **oder** Nutzername.
    pub login: String,
    pub password: String,
    /// Gerätename für die Sitzungsliste (z. B. „Vibe Games Launcher (Windows)“).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RefreshRequest {
    pub refresh_token: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TokenResponse {
    /// JWT, kurzlebig (Standard 15 min). Header: `Authorization: Bearer <accessToken>`.
    pub access_token: String,
    /// Undurchsichtiges Token, langlebig (Standard 30 Tage), wird bei jedem Refresh ersetzt.
    pub refresh_token: String,
    /// Restlaufzeit des Access-Tokens in Sekunden.
    pub expires_in: u64,
    /// Immer `Bearer`.
    pub token_type: String,
    pub user: AccountUser,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AccountUser {
    /// Stabile Konto-ID (UUID).
    pub id: String,
    pub username: String,
    pub email: String,
    #[serde(default)]
    pub email_verified: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GameTokenRequest {
    /// Spiel-ID innerhalb der Source.
    pub game_id: String,
}

/// Langlebigeres Token (Standard 12 h) für ein gestartetes Spiel, z. B. für die Multiplayer-Dienste.
/// JWT mit `aud = "henny-mp"` und `game = <gameId>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GameTokenResponse {
    pub token: String,
    /// RFC 3339.
    pub expires_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multiplayer_url: Option<String>,
}

/// Claims der JWTs (Access- und Spiel-Tokens), Algorithmus `EdDSA` (Ed25519), `kid` im Header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct JwtClaims {
    /// Aussteller = öffentliche Basis-URL der Source, z. B. `https://games.henny.dev`.
    pub iss: String,
    /// Konto-ID.
    pub sub: String,
    /// `vibe-games` (Access-Token) oder `henny-mp` (Spiel-Token).
    pub aud: String,
    pub exp: u64,
    pub iat: u64,
    pub jti: String,
    /// Nutzername zum Zeitpunkt der Ausstellung.
    pub name: String,
    /// Nur bei Spiel-Tokens: Spiel-ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<String>,
}

/// Zielgruppe der Access-Tokens.
pub const AUDIENCE_ACCESS: &str = "vibe-games";
/// Zielgruppe der Spiel-Tokens (Multiplayer).
pub const AUDIENCE_GAME: &str = "henny-mp";

/// Prüft einen Nutzernamen nach den Protokollregeln (3–24 Zeichen, `[A-Za-z0-9_.-]`,
/// beginnt mit Buchstabe oder Ziffer).
pub fn is_valid_username(name: &str) -> bool {
    let len = name.chars().count();
    (3..=24).contains(&len)
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// Grobe E-Mail-Prüfung (ein `@`, nicht-leerer lokaler Teil, Domain mit Punkt, max. 254 Zeichen).
pub fn is_plausible_email(email: &str) -> bool {
    if email.len() > 254 || email.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    match email.split_once('@') {
        Some((local, domain)) => {
            !local.is_empty()
                && !domain.contains('@')
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
        }
        None => false,
    }
}

/// Mindestlänge für Passwörter.
pub const MIN_PASSWORD_LEN: usize = 10;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usernames() {
        assert!(is_valid_username("henny"));
        assert!(is_valid_username("Kapitän".replace('ä', "a").as_str()));
        assert!(!is_valid_username("ab"));
        assert!(!is_valid_username("_abc"));
        assert!(!is_valid_username("a b c"));
        assert!(!is_valid_username("abc@def"));
        assert!(!is_valid_username(&"a".repeat(25)));
    }

    #[test]
    fn emails() {
        assert!(is_plausible_email("a@b.de"));
        assert!(!is_plausible_email("a@b"));
        assert!(!is_plausible_email("@b.de"));
        assert!(!is_plausible_email("a b@c.de"));
        assert!(!is_plausible_email("a@@b.de"));
    }

    #[test]
    fn token_response_is_camel_case() {
        let t = TokenResponse {
            access_token: "a".into(),
            refresh_token: "r".into(),
            expires_in: 900,
            token_type: "Bearer".into(),
            user: AccountUser {
                id: "u".into(),
                username: "n".into(),
                email: "e@x.de".into(),
                email_verified: false,
                created_at: "2026-12-03T00:00:00Z".into(),
            },
        };
        let v = serde_json::to_value(&t).unwrap();
        assert!(v.get("accessToken").is_some());
        assert!(v["user"].get("emailVerified").is_some());
    }
}
