//! # vibe-source-protocol
//!
//! Gemeinsame Typen und Hilfsfunktionen des **Vibe Games Source-Protokolls** (Version 1).
//! Launcher, Mini-Source-Server und das offizielle Backend nutzen diese Crate, damit alle
//! Seiten exakt dasselbe JSON sprechen. Die normative Beschreibung steht in
//! [`docs/PROTOCOL.md`](https://github.com/vibec-studios/vibe-games-launcher/blob/main/docs/PROTOCOL.md),
//! die JSON-Schemas liegen unter `schema/`.
//!
//! * [`catalog`] – `source.json` und `games/<id>/manifest.json`
//! * [`account`] – Konto-API (Registrieren, Anmelden, Tokens) für Sources mit `auth.mode = "account"`
//! * [`paths`] – sichere relative Pfade (Schutz vor Pfad-Traversal)
//! * [`platform`] – Plattform-Kennungen (`windows-x86_64`, …)
//! * [`urls`] – Auflösen relativer URLs gegen die Source-Basis
//! * [`validate`] – Plausibilitätsprüfung von Katalog und Manifest

#![forbid(unsafe_code)]

pub mod account;
pub mod catalog;
pub mod paths;
pub mod platform;
pub mod urls;
pub mod validate;

pub use account::*;
pub use catalog::*;
pub use paths::{join_safe, safe_relative_path, PathError};
pub use platform::{current_platform, platform_matches, Platform};
pub use urls::{normalize_base_url, resolve_url, same_origin, UrlError};
pub use validate::{
    is_sha256_hex, is_valid_id, is_valid_version, ValidationError, ValidationIssue,
};

/// Aktuelle Protokollversion. Clients akzeptieren Dokumente mit `protocol <= PROTOCOL_VERSION`
/// und ignorieren unbekannte Felder; Server erhöhen die Version nur bei inkompatiblen Änderungen.
pub const PROTOCOL_VERSION: u32 = 1;

/// Fester Pfad des Source-Index relativ zur Basis-URL.
pub const SOURCE_INDEX_PATH: &str = "source.json";

/// Standardpfad eines Spiel-Manifests relativ zur Basis-URL.
pub fn manifest_path(game_id: &str) -> String {
    format!("games/{game_id}/manifest.json")
}

/// Standardpfad einer inhaltsadressierten Datei relativ zur Basis-URL.
pub fn blob_path(sha256: &str) -> String {
    format!("files/{sha256}")
}

/// Einheitliches Fehlerformat aller JSON-APIs: `{ "error": { "code": "…", "message": "…" } }`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ApiError {
    pub error: ApiErrorBody,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ApiErrorBody {
    /// Maschinenlesbarer Code, z. B. `invalid_credentials`, `rate_limited`, `auth_required`.
    pub code: String,
    /// Für Menschen gedachte Meldung (Sprache der Source, meist Deutsch).
    pub message: String,
}

impl ApiError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            error: ApiErrorBody {
                code: code.into(),
                message: message.into(),
            },
        }
    }
}

/// Umgebungsvariablen, die der Launcher einem gestarteten Spiel mitgibt.
pub mod launch_env {
    /// Basis-URL der Source, aus der das Spiel installiert wurde.
    pub const SOURCE: &str = "VIBE_GAMES_SOURCE";
    /// Spiel-ID innerhalb der Source.
    pub const GAME_ID: &str = "VIBE_GAMES_GAME_ID";
    /// Installierte Version.
    pub const VERSION: &str = "VIBE_GAMES_VERSION";
    /// Konto-ID (nur wenn angemeldet).
    pub const USER_ID: &str = "VIBE_GAMES_USER_ID";
    /// Nutzername (nur wenn angemeldet).
    pub const USERNAME: &str = "VIBE_GAMES_USERNAME";
    /// Spiel-Token (`POST /api/v1/auth/game-token`), nur wenn angemeldet und die Source Spiel-Tokens anbietet.
    pub const TOKEN: &str = "VIBE_GAMES_TOKEN";
    /// Ablauf des Spiel-Tokens (RFC 3339).
    pub const TOKEN_EXPIRES: &str = "VIBE_GAMES_TOKEN_EXPIRES";
    /// Basis-URL der Multiplayer-API (aus `source.json` → `services.multiplayer`).
    pub const MULTIPLAYER_URL: &str = "HENNY_MP_URL";
}
