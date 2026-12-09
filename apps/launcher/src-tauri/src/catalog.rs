//! Laden von `source.json` und Manifesten: bedingte Anfragen (ETag / Last-Modified), Offline-Cache auf
//! Platte, Prüfung der Protokollversion und Validierung.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use futures_util::stream::{self, StreamExt};
use reqwest::header::{ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED};
use reqwest::StatusCode;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use url::Url;
use vibe_source_protocol::{
    resolve_url, GameManifest, SourceIndex, PROTOCOL_VERSION, SOURCE_INDEX_PATH,
};

use crate::auth::{AuthManager, SourceCtx};
use crate::config::SourceRef;
use crate::error::{Error, Result};
use crate::http::{api_error, JSON_TIMEOUT};
use crate::store;

/// Max. Größe eines JSON-Dokuments (Schutz vor riesigen Antworten).
const MAX_DOC_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SourceStatus {
    Loading,
    Ok,
    /// Server nicht erreichbar, Daten aus dem Cache.
    Offline,
    Error,
    /// Source benötigt einen neueren Launcher.
    Incompatible,
    Disabled,
}

#[derive(Debug, Clone, Default)]
pub struct ManifestEntry {
    pub manifest: Option<GameManifest>,
    pub error: Option<String>,
    /// Server verlangt Anmeldung (401).
    pub needs_auth: bool,
}

/// Aktueller Stand einer Source im Speicher.
#[derive(Debug, Clone)]
pub struct SourceSnapshot {
    pub sref: SourceRef,
    pub index: Option<SourceIndex>,
    pub status: SourceStatus,
    pub error: Option<String>,
    pub manifests: BTreeMap<String, ManifestEntry>,
}

impl SourceSnapshot {
    pub fn new(sref: SourceRef) -> Self {
        let status = if sref.enabled {
            SourceStatus::Loading
        } else {
            SourceStatus::Disabled
        };
        SourceSnapshot {
            sref,
            index: None,
            status,
            error: None,
            manifests: BTreeMap::new(),
        }
    }

    pub fn ctx(&self) -> SourceCtx {
        SourceCtx {
            base: self.sref.base.clone(),
            key: self.sref.key.clone(),
            auth: self
                .index
                .as_ref()
                .map(|i| i.auth.clone())
                .unwrap_or_default(),
        }
    }

    pub fn name(&self) -> String {
        self.index
            .as_ref()
            .map(|i| i.name.clone())
            .unwrap_or_else(|| self.sref.base.host_str().unwrap_or("Source").to_string())
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CacheMeta {
    etag: Option<String>,
    last_modified: Option<String>,
    fetched_at: String,
}

pub struct Fetched<T> {
    pub doc: T,
    /// Aus dem Cache, weil der Server nicht erreichbar war.
    pub offline: bool,
}

fn meta_path(cache: &Path) -> PathBuf {
    cache.with_extension("meta.json")
}

/// Prüft `protocol` und deserialisiert.
pub fn parse_doc<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    let value: serde_json::Value = serde_json::from_slice(bytes)?;
    let protocol = value.get("protocol").and_then(|p| p.as_u64()).unwrap_or(0);
    if protocol > PROTOCOL_VERSION as u64 {
        return Err(Error::new(
            "incompatible",
            "Source benötigt neueren Launcher",
        ));
    }
    Ok(serde_json::from_value(value)?)
}

/// Lädt ein JSON-Dokument mit bedingter Anfrage und Cache-Rückfall.
pub async fn fetch_doc<T, V>(
    auth: &AuthManager,
    ctx: &SourceCtx,
    url: &Url,
    cache: &Path,
    validate: V,
) -> Result<Fetched<T>>
where
    T: DeserializeOwned,
    V: Fn(&T) -> Result<()>,
{
    let cached = std::fs::read(cache).ok();
    let meta: CacheMeta = if cached.is_some() {
        store::read_json(&meta_path(cache))?.unwrap_or_default()
    } else {
        CacheMeta::default()
    };

    let resp = auth
        .send(ctx, url, |c| {
            let mut rb = c
                .get(url.clone())
                .timeout(JSON_TIMEOUT)
                .header(reqwest::header::ACCEPT, "application/json");
            if cached.is_some() {
                if let Some(e) = &meta.etag {
                    rb = rb.header(IF_NONE_MATCH, e);
                }
                if let Some(lm) = &meta.last_modified {
                    rb = rb.header(IF_MODIFIED_SINCE, lm);
                }
            }
            rb
        })
        .await;

    let resp = match resp {
        Ok(r) => r,
        Err(e) if e.is_network() => {
            if let Some(bytes) = &cached {
                tracing::info!("{url} nicht erreichbar ({e}) – nutze Cache");
                let doc = parse_doc::<T>(bytes)?;
                return Ok(Fetched { doc, offline: true });
            }
            return Err(e);
        }
        Err(e) => return Err(e),
    };

    if resp.status() == StatusCode::NOT_MODIFIED {
        if let Some(bytes) = &cached {
            let doc = parse_doc::<T>(bytes)?;
            return Ok(Fetched {
                doc,
                offline: false,
            });
        }
    }
    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }
    if resp
        .content_length()
        .is_some_and(|l| l as usize > MAX_DOC_BYTES)
    {
        return Err(Error::new("too_large", "Dokument der Source ist zu groß"));
    }
    let etag = resp
        .headers()
        .get(ETAG)
        .and_then(|v| v.to_str().ok())
        .map(String::from);
    let last_modified = resp
        .headers()
        .get(LAST_MODIFIED)
        .and_then(|v| v.to_str().ok())
        .map(String::from);
    let bytes = resp.bytes().await?;
    if bytes.len() > MAX_DOC_BYTES {
        return Err(Error::new("too_large", "Dokument der Source ist zu groß"));
    }
    let doc = parse_doc::<T>(&bytes)?;
    validate(&doc)?;
    // Nur gültige Dokumente landen im Cache.
    store::write_bytes_atomic(cache, &bytes)?;
    store::write_json_atomic(
        &meta_path(cache),
        &CacheMeta {
            etag,
            last_modified,
            fetched_at: store::now_rfc3339(),
        },
    )?;
    Ok(Fetched {
        doc,
        offline: false,
    })
}

/// Cache-Pfade einer Source.
pub fn source_cache_dir(cache_root: &Path, key: &str) -> PathBuf {
    cache_root.join(key)
}

/// Lädt `source.json` einer Source.
///
/// Liegen Anmeldedaten vor, gehen sie mit (nur an den Ursprung der Source, siehe [`AuthManager::bearer`]):
/// Der Server kann dann einen persönlichen Katalog liefern, z. B. mit Early-Access-Spielen. Ohne (gültige)
/// Anmeldung liefert er die öffentliche Liste. Die Anmelde-Konfiguration (`auth`) steht in `source.json`
/// selbst, daher gilt zunächst die des zuletzt geladenen Stands aus dem Cache. Kündigt der frische Index
/// eine andere an (Modus oder Konto-API) und gibt es dafür Anmeldedaten, wird einmal nachgeladen.
pub async fn load_index(
    auth: &AuthManager,
    cache_root: &Path,
    sref: &SourceRef,
) -> Result<Fetched<SourceIndex>> {
    let url = resolve_url(&sref.base, SOURCE_INDEX_PATH)?;
    let cache = source_cache_dir(cache_root, &sref.key).join("source.json");
    let known_auth = std::fs::read(&cache)
        .ok()
        .and_then(|b| parse_doc::<SourceIndex>(&b).ok())
        .map(|i| i.auth)
        .unwrap_or_default();
    let ctx = index_ctx(sref, known_auth);
    let fetched = fetch_index(auth, &ctx, &url, &cache).await?;
    let announced = &fetched.doc.auth;
    if fetched.offline
        || (announced.mode == ctx.auth.mode && announced.api_base() == ctx.auth.api_base())
    {
        return Ok(fetched);
    }
    let next = index_ctx(sref, announced.clone());
    if !auth.has_credentials(&next).await {
        return Ok(fetched);
    }
    match fetch_index(auth, &next, &url, &cache).await {
        Ok(f) => Ok(f),
        Err(e) => {
            tracing::info!("source.json von {} mit Anmeldung: {e}", sref.base);
            Ok(fetched)
        }
    }
}

fn index_ctx(sref: &SourceRef, auth: vibe_source_protocol::SourceAuth) -> SourceCtx {
    SourceCtx {
        base: sref.base.clone(),
        key: sref.key.clone(),
        auth,
    }
}

/// Holt `source.json` mit `ctx`. Scheitert die Anfrage mit Anmeldung (z. B. Token-Erneuerung mit
/// Serverfehler), wird öffentlich nachgeladen – lieber die öffentliche Liste als gar keine.
async fn fetch_index(
    auth: &AuthManager,
    ctx: &SourceCtx,
    url: &Url,
    cache: &Path,
) -> Result<Fetched<SourceIndex>> {
    let validate = |i: &SourceIndex| Ok(i.validate()?);
    match fetch_doc(auth, ctx, url, cache, validate).await {
        Err(e)
            if !e.is_network() && e.code() != "incompatible" && auth.has_credentials(ctx).await =>
        {
            tracing::info!(
                "source.json von {} mit Anmeldung: {e} – lade öffentliche Liste",
                ctx.base
            );
            let public = SourceCtx {
                auth: Default::default(),
                ..ctx.clone()
            };
            fetch_doc(auth, &public, url, cache, validate).await
        }
        r => r,
    }
}

/// Lädt das Manifest eines Spiels.
pub async fn load_manifest(
    auth: &AuthManager,
    cache_root: &Path,
    ctx: &SourceCtx,
    game_id: &str,
    manifest_ref: &str,
) -> Result<Fetched<GameManifest>> {
    let url = resolve_url(&ctx.base, manifest_ref)?;
    let cache = source_cache_dir(cache_root, &ctx.key)
        .join("manifests")
        .join(format!("{game_id}.json"));
    let id = game_id.to_string();
    fetch_doc(auth, ctx, &url, &cache, move |m: &GameManifest| {
        m.validate()?;
        if m.id != id {
            return Err(Error::new(
                "invalid_document",
                format!("Manifest gehört zu `{}` statt `{id}`", m.id),
            ));
        }
        Ok(())
    })
    .await
}

/// Lädt eine Source komplett (Index + alle Manifeste, max. 6 parallel).
pub async fn load_source(auth: &AuthManager, cache_root: &Path, sref: SourceRef) -> SourceSnapshot {
    let mut snap = SourceSnapshot::new(sref.clone());
    if !sref.enabled {
        return snap;
    }
    let index = match load_index(auth, cache_root, &sref).await {
        Ok(f) => {
            snap.status = if f.offline {
                SourceStatus::Offline
            } else {
                SourceStatus::Ok
            };
            f.doc
        }
        Err(e) => {
            snap.status = if e.code() == "incompatible" {
                SourceStatus::Incompatible
            } else {
                SourceStatus::Error
            };
            snap.error = Some(if e.is_network() {
                "Source nicht erreichbar".to_string()
            } else {
                e.to_string()
            });
            return snap;
        }
    };
    snap.index = Some(index.clone());
    let ctx = snap.ctx();
    let results: Vec<(String, ManifestEntry)> = stream::iter(index.games.iter().cloned())
        .map(|g| {
            let ctx = ctx.clone();
            async move {
                let entry = match load_manifest(auth, cache_root, &ctx, &g.id, &g.manifest).await {
                    Ok(f) => ManifestEntry {
                        manifest: Some(f.doc),
                        error: None,
                        needs_auth: false,
                    },
                    Err(e) => {
                        let needs_auth = matches!(&e, Error::Api { status: 401, .. });
                        tracing::info!("Manifest {} von {}: {e}", g.id, ctx.base);
                        ManifestEntry {
                            manifest: None,
                            error: Some(e.to_string()),
                            needs_auth,
                        }
                    }
                };
                (g.id.clone(), entry)
            }
        })
        .buffer_unordered(6)
        .collect()
        .await;
    snap.manifests = results.into_iter().collect();
    snap
}

/// Kurzinfo für „Source hinzufügen“ (Vorschau vor dem Speichern).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourcePreview {
    pub url: String,
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub homepage: Option<String>,
    pub game_count: usize,
    pub games: Vec<String>,
    pub auth_mode: vibe_source_protocol::AuthMode,
    pub auth_required: vibe_source_protocol::AuthRequired,
}

/// Lädt `source.json` ohne Cache (für die Vorschau).
pub async fn preview(http: &reqwest::Client, base: &Url) -> Result<SourcePreview> {
    let url = resolve_url(base, SOURCE_INDEX_PATH)?;
    let resp = http
        .get(url)
        .timeout(JSON_TIMEOUT)
        .send()
        .await
        .map_err(|e| {
            if e.is_connect() || e.is_timeout() {
                Error::new(
                    "unreachable",
                    "Source nicht erreichbar – bitte Adresse prüfen",
                )
            } else {
                Error::from(e)
            }
        })?;
    if resp.status() == StatusCode::NOT_FOUND {
        return Err(Error::new(
            "not_a_source",
            "Unter dieser Adresse wurde keine source.json gefunden",
        ));
    }
    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }
    let bytes = resp.bytes().await?;
    let index: SourceIndex = parse_doc(&bytes).map_err(|e| match e {
        Error::Json(_) => Error::new(
            "not_a_source",
            "Die Adresse liefert keine gültige source.json",
        ),
        e => e,
    })?;
    index.validate()?;
    Ok(SourcePreview {
        url: base.to_string(),
        id: index.id,
        name: index.name,
        description: index.description,
        homepage: index.homepage,
        game_count: index.games.len(),
        games: index
            .games
            .iter()
            .take(8)
            .map(|g| g.title.clone())
            .collect(),
        auth_mode: index.auth.mode,
        auth_required: index.auth.required,
    })
}
