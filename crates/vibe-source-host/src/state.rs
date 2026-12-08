//! Gemeinsamer Zustand aller Handler.

use std::collections::HashMap;
use std::ops::Deref;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tokio_util::sync::CancellationToken;
use vibe_source_protocol::{AuthMode, AuthRequired, SourceAuth};

use crate::auth::DownloadAuth;
use crate::config::SourceHostConfig;
use crate::github::GithubClient;
use crate::store::BlobStore;
use crate::webui::AdminUiAssets;

/// Änderbare Source-Einstellungen (Tabelle `settings`, Schlüssel `source`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceSettings {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub homepage: Option<String>,
    #[serde(default)]
    pub icon_media: Option<String>,
    #[serde(default)]
    pub auth_required: AuthRequired,
    #[serde(default)]
    pub multiplayer_url: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

/// Zwischengespeichertes JSON-Dokument des Katalogs.
#[derive(Clone)]
pub struct CachedDoc {
    pub generation: u64,
    pub body: Bytes,
    pub etag: String,
}

pub struct StateInner {
    pub config: SourceHostConfig,
    pub product: String,
    pub product_name: String,
    pub version: String,
    pub extra_features: serde_json::Map<String, serde_json::Value>,
    pub auth_override: Option<SourceAuth>,
    pub multiplayer_override: Option<String>,
    pub access_keys_enabled: bool,
    pub admin_ui: Option<Arc<dyn AdminUiAssets>>,
    pub db: SqlitePool,
    pub store: BlobStore,
    pub cdn: Option<crate::cdn::Cdn>,
    pub settings: RwLock<SourceSettings>,
    pub download_auth: Option<Arc<dyn DownloadAuth>>,
    pub generation: AtomicU64,
    pub catalog_cache: Mutex<HashMap<String, CachedDoc>>,
    pub limiter: LoginLimiter,
    pub http: reqwest::Client,
    pub github: GithubClient,
    pub job_slots: tokio::sync::Semaphore,
    pub upload_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    pub shutdown: CancellationToken,
}

/// Geteilter, billig klonbarer Zustand.
#[derive(Clone)]
pub struct AppState(pub Arc<StateInner>);

impl Deref for AppState {
    type Target = StateInner;
    fn deref(&self) -> &StateInner {
        &self.0
    }
}

impl AppState {
    /// Effektiver `auth`-Block für `source.json` (Host-Override hat Vorrang).
    pub fn effective_auth(&self) -> SourceAuth {
        if let Some(o) = &self.auth_override {
            return o.clone();
        }
        let Some(provider) = &self.download_auth else {
            return SourceAuth::default();
        };
        let required = self.settings.read().expect("settings lock").auth_required;
        if required == AuthRequired::None {
            return SourceAuth::default();
        }
        let mode = provider.mode();
        SourceAuth {
            mode,
            required,
            api: (mode == AuthMode::Account).then(|| "api/v1".to_string()),
            ..Default::default()
        }
    }

    /// Effektive Multiplayer-URL.
    pub fn effective_multiplayer(&self) -> Option<String> {
        self.multiplayer_override.clone().or_else(|| {
            self.settings
                .read()
                .expect("settings lock")
                .multiplayer_url
                .clone()
        })
    }

    pub fn settings(&self) -> SourceSettings {
        self.settings.read().expect("settings lock").clone()
    }

    /// Katalog-Cache verwerfen (nach jeder Änderung).
    pub fn invalidate_catalog(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        if let Some(cdn) = &self.cdn {
            cdn.wake();
        }
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// Lock pro Upload (verhindert parallele Schreibzugriffe auf dieselbe Datei).
    pub fn upload_lock(&self, id: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut m = self.upload_locks.lock().expect("upload lock map");
        m.entry(id.to_string()).or_default().clone()
    }

    pub fn tmp_dir(&self) -> std::path::PathBuf {
        self.config.data_dir.join("tmp")
    }

    /// Schreibt einen Eintrag ins Audit-Log.
    pub async fn audit(
        &self,
        admin: Option<(&str, &str)>,
        action: &str,
        target: Option<&str>,
        details: serde_json::Value,
        ip: Option<String>,
    ) {
        let details = if details.is_null() {
            None
        } else {
            Some(details.to_string())
        };
        let res = sqlx::query(
            "INSERT INTO audit_log (at, admin_id, admin_username, action, target, details, ip) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(crate::util::now())
        .bind(admin.map(|a| a.0))
        .bind(admin.map(|a| a.1))
        .bind(action)
        .bind(target)
        .bind(details)
        .bind(ip)
        .execute(&self.db)
        .await;
        if let Err(e) = res {
            tracing::warn!("Audit-Log: {e}");
        }
    }
}

/// Einfaches Rate-Limit für fehlgeschlagene Logins (gleitendes Fenster, im Speicher).
pub struct LoginLimiter {
    window: Duration,
    max: usize,
    failures: Mutex<HashMap<String, Vec<Instant>>>,
}

impl LoginLimiter {
    pub fn new(max: usize, window: Duration) -> Self {
        Self {
            window,
            max,
            failures: Mutex::new(HashMap::new()),
        }
    }

    /// `Some(retry_after_secs)`, wenn einer der Schlüssel gesperrt ist.
    pub fn check(&self, keys: &[String]) -> Option<u64> {
        let now = Instant::now();
        let mut map = self.failures.lock().expect("limiter lock");
        let mut retry = None;
        for k in keys {
            if let Some(v) = map.get_mut(k) {
                v.retain(|t| now.duration_since(*t) < self.window);
                if v.len() >= self.max {
                    let oldest = v.iter().min().copied().unwrap_or(now);
                    let wait = self
                        .window
                        .saturating_sub(now.duration_since(oldest))
                        .as_secs()
                        + 1;
                    retry = Some(retry.map_or(wait, |r: u64| r.max(wait)));
                }
            }
        }
        // gelegentlich aufräumen
        if map.len() > 10_000 {
            map.retain(|_, v| v.iter().any(|t| now.duration_since(*t) < self.window));
        }
        retry
    }

    pub fn fail(&self, keys: &[String]) {
        let now = Instant::now();
        let mut map = self.failures.lock().expect("limiter lock");
        for k in keys {
            map.entry(k.clone()).or_default().push(now);
        }
    }

    pub fn clear(&self, key: &str) {
        self.failures.lock().expect("limiter lock").remove(key);
    }
}
