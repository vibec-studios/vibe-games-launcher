//! Medien (Icons, Banner, Galerie) über den eigenen Protokoll-Handler `vgmedia`.
//!
//! Die Oberfläche lädt Bilder nie direkt aus dem Netz (CSP erlaubt nur `vgmedia:`), sondern über
//! `vgmedia://localhost/<sourceKey>/<base64url(URL)>`. Vorteile: Medien von Sources mit
//! `auth.required = "all"` werden mit Anmeldung geladen (nur am Ursprung der Source), und alles landet
//! in einem Platten-Cache, sodass die Bibliothek auch offline Bilder zeigt.
//! Erlaubt sind nur URLs, die im Katalog der Source vorkommen oder auf ihrem Server liegen.

use std::time::{Duration, SystemTime};

use base64::Engine;
use reqwest::header::{CONTENT_RANGE, CONTENT_TYPE, ETAG, IF_NONE_MATCH, RANGE};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::core::Core;
use crate::error::{Error, Result};
use crate::store;

/// Cache gilt so lange als frisch, danach bedingte Anfrage.
const FRESH_FOR: Duration = Duration::from_secs(24 * 3600);
/// Größere Medien (Videos) werden nicht im Speicher gepuffert/gecacht.
const MAX_CACHED: u64 = 32 * 1024 * 1024;

pub struct MediaResponse {
    pub status: u16,
    pub content_type: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct MediaMeta {
    content_type: String,
    etag: Option<String>,
}

/// Nur Bild-/Video-Typen werden an die Oberfläche durchgereicht.
fn safe_content_type(ct: Option<&str>, url: &Url) -> String {
    let ct = ct
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if ct.starts_with("image/") || ct.starts_with("video/") {
        return ct;
    }
    let path = url.path().to_ascii_lowercase();
    let guess = [
        (".png", "image/png"),
        (".jpg", "image/jpeg"),
        (".jpeg", "image/jpeg"),
        (".webp", "image/webp"),
        (".gif", "image/gif"),
        (".avif", "image/avif"),
        (".svg", "image/svg+xml"),
        (".ico", "image/x-icon"),
        (".mp4", "video/mp4"),
        (".webm", "video/webm"),
    ];
    guess
        .iter()
        .find(|(ext, _)| path.ends_with(ext))
        .map(|(_, t)| (*t).to_string())
        .unwrap_or_else(|| "application/octet-stream".into())
}

/// Zerlegt `<sourceKey>/<base64url>` aus dem Pfad der Anfrage.
pub fn parse_media_path(path: &str) -> Option<(String, Url)> {
    let decoded = percent_encoding::percent_decode_str(path.trim_start_matches('/'))
        .decode_utf8()
        .ok()?;
    let (key, enc) = decoded.split_once('/')?;
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(enc.trim_end_matches('='))
        .ok()?;
    let url = Url::parse(std::str::from_utf8(&raw).ok()?).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| (key.to_string(), url))
}

impl Core {
    pub async fn media(
        &self,
        source_key: &str,
        url: &Url,
        range: Option<String>,
    ) -> Result<MediaResponse> {
        let snap = self
            .source(source_key)
            .ok_or_else(|| Error::new("not_found", "Unbekannte Source"))?;
        if !Core::media_allowed(&snap, url) {
            return Err(Error::new(
                "forbidden",
                "Medium gehört nicht zu dieser Source",
            ));
        }
        let ctx = snap.ctx();
        let hash = {
            use sha2::Digest;
            hex::encode(sha2::Sha256::digest(url.as_str().as_bytes()))
        };
        let body_path = self.dirs.media_cache().join(&hash);
        let meta_path = self.dirs.media_cache().join(format!("{hash}.json"));

        // Bereichsanfragen (Video-Spulen) direkt durchreichen.
        if let Some(r) = range {
            let resp = self
                .auth
                .send(&ctx, url, |c| c.get(url.clone()).header(RANGE, r.clone()))
                .await?;
            let status = resp.status().as_u16();
            let ct = safe_content_type(
                resp.headers()
                    .get(CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok()),
                url,
            );
            let mut headers = vec![("Accept-Ranges".to_string(), "bytes".to_string())];
            if let Some(cr) = resp
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
            {
                headers.push(("Content-Range".into(), cr.to_string()));
            }
            let body = resp.bytes().await?.to_vec();
            return Ok(MediaResponse {
                status,
                content_type: ct,
                headers,
                body,
            });
        }

        let meta: Option<MediaMeta> = store::read_json(&meta_path).ok().flatten();
        let cached_at = std::fs::metadata(&body_path)
            .and_then(|m| m.modified())
            .ok();
        if let (Some(meta), Some(t)) = (&meta, cached_at) {
            if SystemTime::now().duration_since(t).unwrap_or_default() < FRESH_FOR {
                if let Ok(body) = std::fs::read(&body_path) {
                    return Ok(MediaResponse {
                        status: 200,
                        content_type: meta.content_type.clone(),
                        headers: vec![],
                        body,
                    });
                }
            }
        }

        let etag = meta
            .as_ref()
            .and_then(|m| m.etag.clone())
            .filter(|_| cached_at.is_some());
        let result = self
            .auth
            .send(&ctx, url, |c| {
                let rb = c.get(url.clone()).timeout(Duration::from_secs(30));
                match &etag {
                    Some(e) => rb.header(IF_NONE_MATCH, e),
                    None => rb,
                }
            })
            .await;
        let stale = || -> Option<MediaResponse> {
            let meta = meta.as_ref()?;
            let body = std::fs::read(&body_path).ok()?;
            Some(MediaResponse {
                status: 200,
                content_type: meta.content_type.clone(),
                headers: vec![],
                body,
            })
        };
        let resp = match result {
            Ok(r) => r,
            Err(e) => return stale().ok_or(e),
        };
        if resp.status() == StatusCode::NOT_MODIFIED {
            if let Some(r) = stale() {
                // Frische erneuern
                let _ = store::write_bytes_atomic(&body_path, &r.body);
                return Ok(r);
            }
        }
        if !resp.status().is_success() {
            if let Some(r) = stale() {
                return Ok(r);
            }
            return Ok(MediaResponse {
                status: resp.status().as_u16(),
                content_type: "text/plain".into(),
                headers: vec![],
                body: vec![],
            });
        }
        let ct = safe_content_type(
            resp.headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            url,
        );
        let new_etag = resp
            .headers()
            .get(ETAG)
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        let len = resp.content_length();
        let body = resp.bytes().await?.to_vec();
        if len.unwrap_or(body.len() as u64) <= MAX_CACHED && ct != "application/octet-stream" {
            let _ = store::write_bytes_atomic(&body_path, &body);
            let _ = store::write_json_atomic(
                &meta_path,
                &MediaMeta {
                    content_type: ct.clone(),
                    etag: new_etag,
                },
            );
        }
        Ok(MediaResponse {
            status: 200,
            content_type: ct,
            headers: vec![],
            body,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_path_roundtrip() {
        let u = Url::parse("https://x.de/media/a b.png?x=1").unwrap();
        let full = crate::core::media_url("abc123", &u);
        let path = full.split_once("localhost/").unwrap().1;
        let (k, back) = parse_media_path(path).unwrap();
        assert_eq!(k, "abc123");
        assert_eq!(back, u);
        assert!(parse_media_path("abc/!!!").is_none());
        let js = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("javascript:alert(1)");
        assert!(parse_media_path(&format!("k/{js}")).is_none());
    }

    #[test]
    fn content_types() {
        let u = Url::parse("https://x.de/a.webp").unwrap();
        assert_eq!(safe_content_type(Some("text/html"), &u), "image/webp");
        assert_eq!(
            safe_content_type(Some("image/png; charset=x"), &u),
            "image/png"
        );
        let h = Url::parse("https://x.de/a.html").unwrap();
        assert_eq!(
            safe_content_type(Some("text/html"), &h),
            "application/octet-stream"
        );
    }
}
