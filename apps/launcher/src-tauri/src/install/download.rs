//! Download einer einzelnen Datei („Blob“) in den Staging-Ordner.
//!
//! * Teil-Downloads liegen als `<ziel>.part` und werden per `Range: bytes=<n>-` fortgesetzt – auch nach
//!   einem Neustart des Launchers (der vorhandene Teil wird dafür neu gehasht).
//! * Nach dem Download werden Größe und SHA-256 geprüft. Bei Abweichung wird die Datei verworfen und
//!   **einmal** komplett neu geladen.
//! * Netzwerkfehler mitten im Download werden bis zu dreimal mit kurzer Pause wiederholt (Fortsetzen ab
//!   dem bereits geladenen Teil).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures_util::StreamExt;
use reqwest::header::{CONTENT_RANGE, RANGE};
use reqwest::StatusCode;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::auth::{AuthManager, SourceCtx};
use crate::error::{Error, Result};
use crate::http::api_error;
use crate::install::progress::Tracker;

/// SHA-256 der leeren Datei.
const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/// Zählt die Bytes eines Blobs im gemeinsamen Tracker (korrigierbar bei Neustart/Fehlern).
struct BlobProgress<'a> {
    tracker: &'a Tracker,
    counted: u64,
}

impl BlobProgress<'_> {
    fn set(&mut self, v: u64) {
        if v >= self.counted {
            self.tracker.add(v - self.counted);
        } else {
            self.tracker.sub(self.counted - v);
        }
        self.counted = v;
    }
    fn add(&mut self, n: u64) {
        self.counted += n;
        self.tracker.add(n);
    }
}

pub fn part_path(dest: &Path) -> PathBuf {
    let mut s = dest.as_os_str().to_owned();
    s.push(".part");
    PathBuf::from(s)
}

/// SHA-256 einer Datei (blockierend), mit Fortschritt und Abbruchmöglichkeit.
pub fn sha256_file(
    path: &Path,
    cancel: Option<&CancellationToken>,
    mut on_bytes: impl FnMut(u64),
) -> Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        if cancel.is_some_and(|c| c.is_cancelled()) {
            return Err(Error::Interrupted);
        }
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        on_bytes(n as u64);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Hasht die ersten `len` Bytes einer Datei (zum Fortsetzen eines Teil-Downloads).
async fn hash_prefix(path: PathBuf, len: u64, mut hasher: Sha256) -> Result<Sha256> {
    tokio::task::spawn_blocking(move || -> Result<Sha256> {
        let mut f = std::fs::File::open(&path)?;
        let mut buf = vec![0u8; 1 << 20];
        let mut remaining = len;
        while remaining > 0 {
            let want = remaining.min(buf.len() as u64) as usize;
            let n = f.read(&mut buf[..want])?;
            if n == 0 {
                return Err(Error::msg("Teil-Download ist kürzer als erwartet"));
            }
            hasher.update(&buf[..n]);
            remaining -= n as u64;
        }
        Ok(hasher)
    })
    .await?
}

/// `Content-Range: bytes <start>-<end>/<total>` → `start`.
fn content_range_start(v: &str) -> Option<u64> {
    let rest = v.trim().strip_prefix("bytes")?.trim_start();
    let (range, _) = rest.split_once('/')?;
    let (start, _) = range.split_once('-')?;
    start.trim().parse().ok()
}

enum Fetch {
    /// Download beendet: geschriebene Bytes und SHA-256.
    Done(u64, String),
    /// Server hat den Bereich nicht passend bedient – von vorn beginnen.
    Restart,
}

#[allow(clippy::too_many_arguments)]
async fn fetch_to_part(
    auth: &AuthManager,
    ctx: &SourceCtx,
    url: &Url,
    part: &Path,
    size: u64,
    bp: &mut BlobProgress<'_>,
    cancel: &CancellationToken,
    allow_range: bool,
) -> Result<Fetch> {
    let mut start = match tokio::fs::metadata(part).await {
        Ok(m) if allow_range => m.len(),
        _ => 0,
    };
    if start > size {
        start = 0;
    }
    let mut hasher = Sha256::new();
    if start > 0 {
        hasher = hash_prefix(part.to_path_buf(), start, hasher).await?;
    }
    bp.set(start);
    if start == size {
        return Ok(Fetch::Done(start, hex::encode(hasher.finalize())));
    }

    let send = auth.send(ctx, url, |c| {
        let rb = c.get(url.clone());
        if start > 0 {
            rb.header(RANGE, format!("bytes={start}-"))
        } else {
            rb
        }
    });
    let resp = tokio::select! {
        r = send => r?,
        _ = cancel.cancelled() => return Err(Error::Interrupted),
    };

    let status = resp.status();
    let append = match status {
        StatusCode::PARTIAL_CONTENT if start > 0 => {
            let cr = resp
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(content_range_start);
            if cr != Some(start) {
                tracing::warn!("{url}: unerwarteter Content-Range – starte neu");
                return Ok(Fetch::Restart);
            }
            true
        }
        StatusCode::OK => false,
        StatusCode::RANGE_NOT_SATISFIABLE => return Ok(Fetch::Restart),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            let e = api_error(resp).await;
            return Err(Error::new(
                "auth_required",
                format!("Download nicht erlaubt – bitte bei der Source anmelden ({e})"),
            ));
        }
        _ => return Err(api_error(resp).await),
    };

    let file = if append {
        tokio::fs::OpenOptions::new()
            .append(true)
            .open(part)
            .await?
    } else {
        // Server liefert die ganze Datei (Range ignoriert) – Teil verwerfen.
        if start > 0 {
            hasher = Sha256::new();
            start = 0;
            bp.set(0);
        }
        tokio::fs::File::create(part).await?
    };
    let mut writer = tokio::io::BufWriter::with_capacity(256 * 1024, file);
    let mut written = start;
    let mut stream = resp.bytes_stream();
    loop {
        let next = tokio::select! {
            n = stream.next() => n,
            _ = cancel.cancelled() => {
                writer.flush().await?;
                return Err(Error::Interrupted);
            }
        };
        match next {
            None => break,
            Some(Err(e)) => {
                writer.flush().await?;
                return Err(e.into());
            }
            Some(Ok(chunk)) => {
                written += chunk.len() as u64;
                if written > size {
                    // Mehr Daten als angekündigt – sicher beschädigt.
                    writer.flush().await?;
                    return Ok(Fetch::Done(written, String::new()));
                }
                hasher.update(&chunk);
                writer.write_all(&chunk).await?;
                bp.add(chunk.len() as u64);
            }
        }
    }
    writer.flush().await?;
    Ok(Fetch::Done(written, hex::encode(hasher.finalize())))
}

/// Lädt `url` nach `dest` (über `dest.part`) und prüft Größe und SHA-256.
/// Ist `dest` schon vorhanden und korrekt, wird nichts geladen.
#[allow(clippy::too_many_arguments)]
pub async fn download_blob(
    auth: &AuthManager,
    ctx: &SourceCtx,
    url: &Url,
    dest: &Path,
    size: u64,
    sha256: &str,
    tracker: &Tracker,
    cancel: &CancellationToken,
) -> Result<()> {
    let mut bp = BlobProgress {
        tracker,
        counted: 0,
    };
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    // Bereits vollständig im Staging (z. B. aus einem früheren Lauf)?
    if let Ok(m) = tokio::fs::metadata(dest).await {
        if m.len() == size {
            let p = dest.to_path_buf();
            let actual =
                tokio::task::spawn_blocking(move || sha256_file(&p, None, |_| {})).await??;
            if actual == sha256 {
                bp.set(size);
                tracker.file_done();
                return Ok(());
            }
        }
        tokio::fs::remove_file(dest).await?;
    }
    if size == 0 {
        if sha256 != EMPTY_SHA256 {
            return Err(Error::new(
                "checksum",
                format!("Leere Datei mit falscher Prüfsumme ({url})"),
            ));
        }
        tokio::fs::write(dest, b"").await?;
        tracker.file_done();
        return Ok(());
    }

    let part = part_path(dest);
    let mut full_retries = 0;
    let mut net_retries = 0;
    let mut restarts = 0;
    let mut allow_range = true;
    loop {
        if cancel.is_cancelled() {
            return Err(Error::Interrupted);
        }
        match fetch_to_part(auth, ctx, url, &part, size, &mut bp, cancel, allow_range).await {
            Ok(Fetch::Done(len, hash)) => {
                if len == size && hash == sha256 {
                    tokio::fs::rename(&part, dest).await?;
                    tracker.file_done();
                    return Ok(());
                }
                // Prüfsumme/Größe falsch → verwerfen, einmal komplett neu laden.
                tracing::warn!(
                    "{url}: Prüfung fehlgeschlagen (Größe {len}/{size}) – Versuch {}",
                    full_retries + 1
                );
                let _ = tokio::fs::remove_file(&part).await;
                bp.set(0);
                if full_retries >= 1 {
                    return Err(Error::new(
                        "checksum",
                        "Eine heruntergeladene Datei ist beschädigt (Prüfsumme stimmt nicht). Bitte später erneut versuchen.",
                    ));
                }
                full_retries += 1;
                allow_range = false;
            }
            Ok(Fetch::Restart) => {
                let _ = tokio::fs::remove_file(&part).await;
                bp.set(0);
                restarts += 1;
                allow_range = false;
                if restarts > 2 {
                    return Err(Error::new(
                        "bad_response",
                        "Der Server liefert die Datei nicht korrekt aus",
                    ));
                }
            }
            Err(e) if e.is_network() && net_retries < 3 => {
                net_retries += 1;
                tracing::info!("{url}: {e} – neuer Versuch {net_retries}/3");
                let wait = Duration::from_millis(500 * (1 << net_retries));
                tokio::select! {
                    _ = tokio::time::sleep(wait) => {},
                    _ = cancel.cancelled() => return Err(Error::Interrupted),
                }
                allow_range = true;
            }
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_content_range() {
        assert_eq!(content_range_start("bytes 100-199/200"), Some(100));
        assert_eq!(content_range_start("bytes 0-0/1"), Some(0));
        assert_eq!(content_range_start("bytes */200"), None);
        assert_eq!(content_range_start("items 1-2/3"), None);
    }

    #[test]
    fn empty_sha_constant() {
        assert_eq!(hex::encode(Sha256::digest(b"")), EMPTY_SHA256);
    }
}
