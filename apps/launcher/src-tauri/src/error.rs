//! Einheitlicher Fehlertyp. Commands geben ihn als `{ code, message }` an das Frontend weiter.

use serde::ser::SerializeStruct;

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Fachlicher Fehler mit Code und deutscher Meldung.
    #[error("{message}")]
    App { code: String, message: String },
    /// Fehler einer Source-API (`{ "error": { code, message } }`).
    #[error("{message}")]
    Api {
        status: u16,
        code: String,
        message: String,
    },
    #[error("Netzwerkfehler: {0}")]
    Http(#[from] reqwest::Error),
    #[error("Dateifehler: {0}")]
    Io(#[from] std::io::Error),
    #[error("Ungültige Daten: {0}")]
    Json(#[from] serde_json::Error),
    /// Ein Vorgang wurde pausiert oder abgebrochen.
    #[error("Vorgang unterbrochen")]
    Interrupted,
}

impl Error {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Error::App {
            code: code.into(),
            message: message.into(),
        }
    }

    pub fn msg(message: impl Into<String>) -> Self {
        Error::new("error", message)
    }

    pub fn code(&self) -> &str {
        match self {
            Error::App { code, .. } | Error::Api { code, .. } => code,
            Error::Http(_) => "network",
            Error::Io(_) => "io",
            Error::Json(_) => "invalid_data",
            Error::Interrupted => "interrupted",
        }
    }

    /// Netzwerkfehler (Verbindung, Timeout) – erlaubt Rückfall auf den Offline-Cache.
    pub fn is_network(&self) -> bool {
        matches!(self, Error::Http(e) if e.is_connect() || e.is_timeout() || e.is_request() || e.is_body())
    }
}

impl serde::Serialize for Error {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        let mut s = serializer.serialize_struct("Error", 2)?;
        s.serialize_field("code", self.code())?;
        s.serialize_field("message", &self.to_string())?;
        s.end()
    }
}

impl From<vibe_source_protocol::PathError> for Error {
    fn from(e: vibe_source_protocol::PathError) -> Self {
        Error::new("unsafe_path", format!("Unsicherer Pfad: {e}"))
    }
}

impl From<vibe_source_protocol::UrlError> for Error {
    fn from(e: vibe_source_protocol::UrlError) -> Self {
        use vibe_source_protocol::UrlError;
        let msg = match e {
            // Die Detailmeldung des URL-Parsers ist englisch und für Nutzer:innen wenig hilfreich.
            UrlError::Invalid(_) => {
                "Ungültige Adresse – bitte z. B. „https://beispiel.de“ eingeben".to_string()
            }
            other => format!("Ungültige Adresse: {other}"),
        };
        Error::new("invalid_url", msg)
    }
}

impl From<vibe_source_protocol::ValidationError> for Error {
    fn from(e: vibe_source_protocol::ValidationError) -> Self {
        Error::new(
            "invalid_document",
            format!("Ungültiges Dokument der Source: {e}"),
        )
    }
}

impl From<tokio::task::JoinError> for Error {
    fn from(e: tokio::task::JoinError) -> Self {
        Error::msg(format!("Interner Fehler: {e}"))
    }
}
