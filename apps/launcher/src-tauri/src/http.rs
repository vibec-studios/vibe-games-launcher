//! HTTP-Client und Hilfen für JSON-APIs der Sources.

use std::time::Duration;

use reqwest::{Client, Response, StatusCode};
use vibe_source_protocol::ApiError;

use crate::error::Error;

/// Zeitlimit für JSON-Anfragen (Katalog, Konto-API).
pub const JSON_TIMEOUT: Duration = Duration::from_secs(20);

/// Installiert den rustls-Kryptoanbieter (ring) einmalig für den Prozess.
pub fn init_crypto() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

pub fn user_agent() -> String {
    format!(
        "VibeGames/{} ({})",
        env!("CARGO_PKG_VERSION"),
        vibe_source_protocol::current_platform()
    )
}

/// Gemeinsamer Client: Verbindungsaufbau max. 10 s, Lesepausen max. 30 s, kein Gesamtlimit
/// (Downloads dürfen lange dauern).
pub fn build_client() -> Client {
    init_crypto();
    Client::builder()
        .user_agent(user_agent())
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        .pool_idle_timeout(Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()
        .expect("HTTP-Client konnte nicht erstellt werden")
}

/// Wandelt eine Fehlerantwort in [`Error::Api`] um (`{ "error": { code, message } }` oder Status).
pub async fn api_error(resp: Response) -> Error {
    let status = resp.status();
    let retry_after = resp
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .map(String::from);
    let body = resp.bytes().await.unwrap_or_default();
    match serde_json::from_slice::<ApiError>(&body) {
        Ok(e) => {
            let mut message = e.error.message;
            // Nur ergänzen, wenn die Server-Meldung die Wartezeit nicht schon nennt.
            if e.error.code == "rate_limited" && !message.contains("erneut") {
                if let Some(r) = retry_after {
                    message = format!("{message} (bitte in {r} s erneut versuchen)");
                }
            }
            Error::Api {
                status: status.as_u16(),
                code: e.error.code,
                message,
            }
        }
        Err(_) => Error::Api {
            status: status.as_u16(),
            code: status_code_name(status).into(),
            message: status_message(status),
        },
    }
}

fn status_code_name(s: StatusCode) -> &'static str {
    match s.as_u16() {
        401 => "auth_required",
        403 => "forbidden",
        404 => "not_found",
        416 => "range_not_satisfiable",
        429 => "rate_limited",
        500..=599 => "unavailable",
        _ => "bad_response",
    }
}

fn status_message(s: StatusCode) -> String {
    match s.as_u16() {
        401 => "Anmeldung erforderlich".into(),
        403 => "Zugriff verweigert".into(),
        404 => "Nicht gefunden".into(),
        429 => "Zu viele Anfragen – bitte später erneut versuchen".into(),
        500..=599 => format!("Server nicht verfügbar (HTTP {})", s.as_u16()),
        _ => format!("Unerwartete Antwort (HTTP {})", s.as_u16()),
    }
}
