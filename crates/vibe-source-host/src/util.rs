//! Kleine Hilfsfunktionen (Zeit, IDs, Hashes, Extraktoren).

use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, FromRequest, FromRequestParts};
use axum::http::request::Parts;
use axum::http::HeaderMap;
use chrono::{DateTime, SecondsFormat, Utc};
use rand::RngCore;
use sha2::{Digest, Sha256};

use crate::error::AppError;

/// JSON-Body mit Fehlern im Protokollformat.
#[derive(FromRequest)]
#[from_request(via(axum::Json), rejection(AppError))]
pub struct JsonBody<T>(pub T);

/// Query-Parameter mit Fehlern im Protokollformat.
#[derive(FromRequestParts)]
#[from_request(via(axum::extract::Query), rejection(AppError))]
pub struct QueryParams<T>(pub T);

/// Pfad-Parameter mit Fehlern im Protokollformat.
#[derive(FromRequestParts)]
#[from_request(via(axum::extract::Path), rejection(AppError))]
pub struct PathParams<T>(pub T);

/// Aktueller Zeitpunkt als RFC-3339-String (Sekunden, `Z`).
pub fn now() -> String {
    fmt_time(Utc::now())
}

pub fn fmt_time(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// Parst einen RFC-3339-Zeitstempel und normalisiert ihn auf UTC.
pub fn parse_time(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s.trim())
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

/// Zufällige ID (128 Bit, hex).
pub fn new_id() -> String {
    let mut b = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut b);
    hex::encode(b)
}

/// Zufälliges Token (256 Bit, base64url ohne Padding).
pub fn new_token() -> String {
    use base64::Engine;
    let mut b = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut b);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

/// Einfacher Glob-Vergleich (`*` = beliebig viele Zeichen, `?` = genau eines), ohne Groß-/Kleinschreibung.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (None::<usize>, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Client-IP: bei `trust_proxy` aus Proxy-Headern, sonst aus der Verbindung.
pub fn client_ip(
    headers: &HeaderMap,
    connect: Option<SocketAddr>,
    trust_proxy: bool,
) -> Option<IpAddr> {
    if trust_proxy {
        for name in ["cf-connecting-ip", "x-real-ip"] {
            if let Some(ip) = headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse().ok())
            {
                return Some(ip);
            }
        }
        if let Some(ip) = headers
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(',').next())
            .and_then(|v| v.trim().parse().ok())
        {
            return Some(ip);
        }
    }
    connect.map(|a| a.ip())
}

/// Liefert die Socket-Adresse, falls der Server mit `into_make_service_with_connect_info` läuft.
pub fn connect_addr(parts: &Parts) -> Option<SocketAddr> {
    parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0)
}

/// Bearer-Token aus `Authorization`.
pub fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let v = headers
        .get(axum::http::header::AUTHORIZATION)?
        .to_str()
        .ok()?;
    let (scheme, token) = v.split_once(' ')?;
    if scheme.eq_ignore_ascii_case("bearer") {
        let t = token.trim();
        (!t.is_empty()).then_some(t)
    } else {
        None
    }
}

/// Liest ein Cookie aus dem `Cookie`-Header.
pub fn get_cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(axum::http::header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|v| {
            v.split(';').find_map(|pair| {
                let (k, val) = pair.trim().split_once('=')?;
                (k == name).then_some(val)
            })
        })
}

/// `Content-Disposition: attachment` mit RFC-5987-Dateinamen.
pub fn content_disposition(filename: &str) -> String {
    let ascii: String = filename
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._- ".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let encoded =
        percent_encoding::utf8_percent_encode(filename, percent_encoding::NON_ALPHANUMERIC);
    format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

/// Extraktor für die Client-IP (respektiert `trust_proxy` über den App-State).
#[derive(Clone)]
pub struct ClientIp(pub Option<IpAddr>);

impl FromRequestParts<crate::state::AppState> for ClientIp {
    type Rejection = std::convert::Infallible;
    async fn from_request_parts(
        parts: &mut Parts,
        state: &crate::state::AppState,
    ) -> Result<Self, Self::Rejection> {
        Ok(ClientIp(client_ip(
            &parts.headers,
            connect_addr(parts),
            state.config.trust_proxy,
        )))
    }
}

impl ClientIp {
    pub fn to_opt_string(&self) -> Option<String> {
        self.0.map(|i| i.to_string())
    }
}

/// Entfernt ein führendes `v`/`V` aus einem Git-Tag (`v0.3.0` → `0.3.0`).
pub fn version_from_tag(tag: &str) -> String {
    let t = tag.trim();
    match t.strip_prefix('v').or_else(|| t.strip_prefix('V')) {
        Some(rest) if rest.starts_with(|c: char| c.is_ascii_digit()) => rest.to_string(),
        _ => t.to_string(),
    }
}

/// Plattform aus einem Dateinamen raten (für die UI-Vorbelegung).
pub fn guess_platform(name: &str) -> Option<&'static str> {
    let n = name.to_lowercase();
    let arm = n.contains("arm64") || n.contains("aarch64");
    if n.contains("windows")
        || n.contains("win64")
        || n.contains("-win")
        || n.ends_with(".exe")
        || n.ends_with(".msi")
    {
        Some(if arm {
            "windows-aarch64"
        } else {
            "windows-x86_64"
        })
    } else if n.contains("linux") || n.ends_with(".appimage") {
        Some(if arm { "linux-aarch64" } else { "linux-x86_64" })
    } else if n.contains("macos")
        || n.contains("darwin")
        || n.contains("-mac")
        || n.contains("osx")
        || n.ends_with(".dmg")
    {
        Some(if arm {
            "macos-aarch64"
        } else if n.contains("x64") || n.contains("x86_64") || n.contains("intel") {
            "macos-x86_64"
        } else {
            "macos-universal"
        })
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globbing() {
        assert!(glob_match("*-windows.zip", "Salzwind-windows.zip"));
        assert!(glob_match("*-Windows.ZIP", "salzwind-windows.zip"));
        assert!(!glob_match("*-windows.zip", "Salzwind-linux.zip"));
        assert!(glob_match("game-?.zip", "game-1.zip"));
        assert!(glob_match("*", "x"));
        assert!(glob_match("a*b*c", "aXXbYYc"));
        assert!(!glob_match("a*b*c", "aXXbYY"));
    }

    #[test]
    fn tags_and_platforms() {
        assert_eq!(version_from_tag("v0.3.0"), "0.3.0");
        assert_eq!(version_from_tag("version-1"), "version-1");
        assert_eq!(version_from_tag("1.0"), "1.0");
        assert_eq!(
            guess_platform("Salzwind-windows.zip"),
            Some("windows-x86_64")
        );
        assert_eq!(
            guess_platform("game-linux-arm64.tar.gz"),
            Some("linux-aarch64")
        );
        assert_eq!(guess_platform("game-macos.zip"), Some("macos-universal"));
        assert_eq!(guess_platform("data.pck"), None);
    }

    #[test]
    fn headers() {
        let mut h = HeaderMap::new();
        h.insert("authorization", "Bearer abc".parse().unwrap());
        h.insert(
            "cookie",
            "a=1; vibe_admin_session=tok; b=2".parse().unwrap(),
        );
        h.insert("x-forwarded-for", "203.0.113.5, 10.0.0.1".parse().unwrap());
        assert_eq!(bearer_token(&h), Some("abc"));
        assert_eq!(get_cookie(&h, "vibe_admin_session"), Some("tok"));
        assert_eq!(
            client_ip(&h, None, true).unwrap().to_string(),
            "203.0.113.5"
        );
        assert_eq!(client_ip(&h, None, false), None);
    }
}
