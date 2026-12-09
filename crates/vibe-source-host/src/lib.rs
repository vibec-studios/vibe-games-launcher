//! # vibe-source-host
//!
//! Komplette **Vibe-Games-Source** als wiederverwendbare axum-Bibliothek: Katalog (`source.json`,
//! Manifeste), inhaltsadressierte Dateien mit Range-Requests, Medien, Admin-API samt Admin-UI,
//! gestückelte Uploads, ZIP-Import, GitHub-Release-Import (auch private Repos) mit Auto-Import,
//! Zugangsschlüssel und Speicherbereinigung. Genutzt vom Mini-Server `vibe-source-server` und vom
//! offiziellen Backend.
//!
//! ```no_run
//! use vibe_source_host::{SourceHost, SourceHostConfig, SourceHostOptions};
//!
//! # async fn run() -> Result<(), Box<dyn std::error::Error>> {
//! let config = SourceHostConfig::from_env()?;
//! let host = SourceHost::new(config, SourceHostOptions::default()).await?;
//! let background = host.spawn_background();
//! let app = host.router();
//! let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await?;
//! axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>()).await?;
//! background.shutdown().await;
//! # Ok(()) }
//! ```
//!
//! ## Einbinden in einen eigenen Host (z. B. Backend)
//!
//! * **Download-Anmeldung**: [`SourceHostOptions::download_auth`] = [`DownloadAuthMode::Custom`] mit einer
//!   eigenen [`DownloadAuth`]-Implementierung (prüft `Authorization: Bearer …`).
//! * **`auth`/`services.multiplayer` festlegen**: [`SourceHostOptions::auth_override`],
//!   [`SourceHostOptions::multiplayer_override`] (in der Admin-UI dann nur lesbar).
//! * **Feature-Flags** für `GET /admin/api/meta`: [`SourceHostOptions::features`] (z. B. `users: true`).
//! * **Eigene Admin-Routen** absichern: [`SourceHost::require_admin`] als Layer, [`AdminSession`] als
//!   Extraktor (funktioniert mit jedem State-Typ).
//! * **Weitere Routen** (z. B. `/api/v1/…`, `/.well-known/…`): [`SourceHost::router_with`] oder
//!   `host.router().merge(eigener_router)` – der SPA-Fallback greift nur unter `/admin/`.

#![forbid(unsafe_code)]

mod admin;
mod auth;
mod catalog;
mod cdn;
mod config;
mod db;
mod early_access;
mod error;
mod gc;
mod github;
mod jobs;
mod media;
mod model;
mod public;
mod range;
mod release_manifest;
mod retention;
mod security;
mod state;
mod store;
mod util;
mod webui;
pub mod zipx;

use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use axum::Router;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tower_http::cors::{AllowOrigin, CorsLayer};
use vibe_source_protocol::SourceAuth;

pub use admin::session::{
    AdminSession, RequireAdmin, RequireAdminLayer, CSRF_HEADER, SESSION_COOKIE,
};
pub use auth::{
    AccessKeyAuth, AuthRejection, DownloadAuth, DownloadAuthMode, DownloadAuthRequest, Principal,
    Resource, ACCESS_KEY_PREFIX,
};
pub use config::{CdnConfig, ConfigError, SourceHostConfig, StorageConfig, ZipLimits};
pub use error::AppError;
pub use gc::GcResult;
pub use security::ADMIN_CSP;
pub use webui::{AdminUiAssets, DirAssets};

/// Optionen, mit denen ein Host die Bibliothek anpasst.
pub struct SourceHostOptions {
    /// Kennung des Produkts in `GET /admin/api/meta` (z. B. `vibe-source-server`).
    pub product: String,
    /// Anzeigename (Login-Seite, TOTP-Aussteller), z. B. „Vibe Source“.
    pub product_name: String,
    /// Version des Hosts.
    pub version: String,
    /// Prüfung von `Authorization: Bearer …` für geschützte Downloads.
    pub download_auth: DownloadAuthMode,
    /// Überschreibt den `auth`-Block in `source.json` vollständig (und damit auch `auth.required`).
    pub auth_override: Option<SourceAuth>,
    /// Überschreibt `services.multiplayer` in `source.json`.
    pub multiplayer_override: Option<String>,
    /// Zusätzliche/überschreibende Feature-Flags für `GET /admin/api/meta` (`features.*`), z. B. `{"users": true}`.
    pub features: serde_json::Map<String, serde_json::Value>,
    /// Eingebettete Admin-UI (wird von `admin_ui_dir` in der Konfiguration überschrieben).
    pub admin_ui: Option<Arc<dyn AdminUiAssets>>,
}

impl Default for SourceHostOptions {
    fn default() -> Self {
        Self {
            product: "vibe-source-host".into(),
            product_name: "Vibe Source".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            download_auth: DownloadAuthMode::AccessKeys,
            auth_override: None,
            multiplayer_override: None,
            features: Default::default(),
            admin_ui: None,
        }
    }
}

/// Fehler beim Starten.
#[derive(Debug, thiserror::Error)]
pub enum HostError {
    #[error("Datenverzeichnis: {0}")]
    DataDir(std::io::Error),
    #[error("Datenbank: {0}")]
    Database(#[from] sqlx::Error),
    #[error("Migration: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),
    #[error("Speicher: {0}")]
    Storage(String),
    #[error("{0}")]
    Other(String),
}

/// Eine laufende Source.
#[derive(Clone)]
pub struct SourceHost {
    state: state::AppState,
}

/// Laufende Hintergrund-Tasks (GitHub-Poller, Speicherbereinigung, Download-Speicher).
pub struct BackgroundTasks {
    token: CancellationToken,
    handles: Vec<JoinHandle<()>>,
}

impl BackgroundTasks {
    /// Beendet alle Hintergrund-Tasks und wartet auf sie.
    pub async fn shutdown(self) {
        self.token.cancel();
        for h in self.handles {
            let _ = h.await;
        }
    }
}

impl SourceHost {
    /// Öffnet Datenbank und Speicher, führt Migrationen aus und legt ggf. den ersten Admin an.
    pub async fn new(
        config: SourceHostConfig,
        options: SourceHostOptions,
    ) -> Result<Self, HostError> {
        std::fs::create_dir_all(&config.data_dir).map_err(HostError::DataDir)?;
        std::fs::create_dir_all(config.data_dir.join("tmp").join("uploads"))
            .map_err(HostError::DataDir)?;
        // Reste abgebrochener Jobs entfernen
        let _ = std::fs::remove_dir_all(config.data_dir.join("tmp").join("jobs"));
        let db = db::open(&config.data_dir.join("source.db")).await?;
        let store = store::BlobStore::new(&config).map_err(HostError::Storage)?;
        let cdn = config
            .cdn
            .as_ref()
            .map(cdn::Cdn::new)
            .transpose()
            .map_err(HostError::Storage)?;
        let settings = db::load_settings(&db, &config).await?;
        let (download_auth, access_keys_enabled): (Option<Arc<dyn DownloadAuth>>, bool) =
            match options.download_auth {
                DownloadAuthMode::None => (None, false),
                DownloadAuthMode::AccessKeys => {
                    (Some(Arc::new(AccessKeyAuth { db: db.clone() })), true)
                }
                DownloadAuthMode::Custom(a) => (Some(a), false),
            };
        let insecure = config.allow_insecure_urls;
        if insecure {
            tracing::warn!("ALLOW_INSECURE_URLS ist aktiv – URL-Importe dürfen http:// nutzen");
        }
        let http = reqwest::Client::builder()
            .user_agent(format!("vibe-source-host/{}", options.version))
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(120))
            .redirect(reqwest::redirect::Policy::custom(move |a| {
                if a.previous().len() >= 5 {
                    a.error("zu viele Redirects")
                } else if a.url().scheme() != "https" && !insecure {
                    a.error("Redirect auf unverschlüsselte URL")
                } else {
                    a.follow()
                }
            }))
            .build()
            .map_err(|e| HostError::Other(e.to_string()))?;
        let github = github::GithubClient::new(
            config.github_api_url.clone(),
            config.github_token.clone(),
            &options.version,
        );
        let admin_ui = webui::resolve(config.admin_ui_dir.clone(), options.admin_ui);
        let inner = state::StateInner {
            product: options.product,
            product_name: options.product_name,
            version: options.version,
            extra_features: options.features,
            auth_override: options.auth_override,
            multiplayer_override: options.multiplayer_override,
            access_keys_enabled,
            admin_ui,
            db,
            store,
            cdn,
            settings: RwLock::new(settings),
            download_auth,
            generation: AtomicU64::new(1),
            catalog_cache: Mutex::new(Default::default()),
            limiter: state::LoginLimiter::new(10, Duration::from_secs(15 * 60)),
            http,
            github,
            job_slots: tokio::sync::Semaphore::new(2),
            upload_locks: Mutex::new(Default::default()),
            shutdown: CancellationToken::new(),
            config,
        };
        let state = state::AppState(Arc::new(inner));
        jobs::recover_jobs(&state).await?;
        admin::session::bootstrap_admin(&state)
            .await
            .map_err(HostError::Other)?;
        Ok(Self { state })
    }

    /// Vollständiger Router (öffentliche Endpunkte, Admin-API, Admin-UI, Webhook).
    pub fn router(&self) -> Router {
        self.router_with(Router::new())
    }

    /// Wie [`Self::router`], mit zusätzlichen Routen des Hosts (vor dem Fallback eingefügt, mit
    /// CSRF-Prüfung für `/admin/api/…` und denselben Sicherheits-Headern). Eigene Admin-Routen mit
    /// [`Self::require_admin`] absichern.
    pub fn router_with(&self, extra: Router) -> Router {
        let s = self.state.clone();
        let cors = self.public_cors();
        let public = public::routes(s.clone()).layer(cors);
        let early_access = early_access::public_routes(s.clone());
        let hooks = Router::new()
            .route("/hooks/github", axum::routing::post(github::webhook))
            .layer(axum::extract::DefaultBodyLimit::max(10 << 20))
            .with_state(s.clone());
        Router::new()
            .merge(public)
            .merge(early_access)
            .merge(admin::routes(s.clone()))
            .merge(hooks)
            .merge(extra)
            .merge(webui::routes(s.clone()))
            .fallback(security::not_found)
            .layer(axum::middleware::from_fn_with_state(s, security::global))
            .layer(tower_http::trace::TraceLayer::new_for_http())
    }

    fn public_cors(&self) -> CorsLayer {
        use axum::http::{header, Method};
        let origins = &self.state.config.cors_origins;
        let allow = if origins.is_empty() {
            AllowOrigin::any()
        } else {
            AllowOrigin::list(origins.iter().filter_map(|o| o.parse().ok()))
        };
        CorsLayer::new()
            .allow_origin(allow)
            .allow_methods([Method::GET, Method::HEAD])
            .allow_headers([
                header::AUTHORIZATION,
                header::RANGE,
                header::IF_NONE_MATCH,
                header::IF_RANGE,
                header::IF_MODIFIED_SINCE,
            ])
            .expose_headers([
                header::CONTENT_RANGE,
                header::CONTENT_LENGTH,
                header::ACCEPT_RANGES,
                header::ETAG,
            ])
            .max_age(Duration::from_secs(86400))
    }

    /// Layer für eigene Admin-Routen des Hosts: verlangt eine Admin-Sitzung (und bei mutierenden
    /// Requests `X-Vibe-Admin: 1`) und stellt [`AdminSession`] als Extraktor bereit.
    ///
    /// ```ignore
    /// let users = Router::new()
    ///     .route("/admin/api/users", get(list_users))
    ///     .route_layer(host.require_admin())
    ///     .with_state(my_state);
    /// let app = host.router_with(users);
    /// ```
    pub fn require_admin(&self) -> RequireAdminLayer {
        RequireAdminLayer {
            state: self.state.clone(),
        }
    }

    /// Startet GitHub-Poller, Speicherbereinigung, Upload-Aufräumen und den Abgleich des Download-Speichers.
    pub fn spawn_background(&self) -> BackgroundTasks {
        let token = self.state.shutdown.child_token();
        let mut handles = Vec::new();
        let poll = self.state.config.github_poll_minutes;
        if poll > 0 {
            let (s, t) = (self.state.clone(), token.clone());
            handles.push(tokio::spawn(async move {
                // erster Durchlauf kurz nach dem Start
                let mut wait = Duration::from_secs(15);
                loop {
                    tokio::select! {
                        _ = t.cancelled() => break,
                        _ = tokio::time::sleep(wait) => {}
                    }
                    github::poll_all(&s).await;
                    wait = Duration::from_secs(poll * 60);
                }
            }));
        }
        let gc_minutes = self.state.config.gc_interval_minutes;
        {
            let (s, t) = (self.state.clone(), token.clone());
            handles.push(tokio::spawn(async move {
                let mut wait = Duration::from_secs(120);
                loop {
                    tokio::select! {
                        _ = t.cancelled() => break,
                        _ = tokio::time::sleep(wait) => {}
                    }
                    admin::uploads::cleanup_stale_uploads(&s).await;
                    if gc_minutes > 0 {
                        if let Err(e) = gc::run_gc(&s).await {
                            tracing::warn!("Speicherbereinigung: {e}");
                        }
                    }
                    wait = Duration::from_secs(gc_minutes.clamp(10, 24 * 60) * 60);
                }
            }));
        }
        if self.state.cdn.is_some() {
            handles.push(tokio::spawn(cdn::run(self.state.clone(), token.clone())));
        }
        BackgroundTasks { token, handles }
    }

    /// Verwirft den Katalog-Cache (z. B. nach Änderungen außerhalb der Admin-API).
    pub fn invalidate_catalog(&self) {
        self.state.invalidate_catalog();
    }

    /// Schreibt einen Eintrag ins Audit-Log (für Admin-Aktionen des Hosts, z. B. Nutzerverwaltung).
    pub async fn audit(
        &self,
        session: &AdminSession,
        action: &str,
        target: Option<&str>,
        details: serde_json::Value,
    ) {
        self.state
            .audit(session.actor(), action, target, details, None)
            .await;
    }

    /// Prüft eine Admin-Sitzung anhand der Request-Header (Cookie), z. B. für eigene Middleware.
    pub async fn admin_session(&self, headers: &axum::http::HeaderMap) -> Option<AdminSession> {
        admin::session::session_from_headers(&self.state, headers).await
    }

    /// Effektiver `auth`-Block von `source.json`.
    pub fn effective_auth(&self) -> SourceAuth {
        self.state.effective_auth()
    }

    /// Führt die Speicherbereinigung sofort aus.
    pub async fn run_gc(&self) -> Result<GcResult, AppError> {
        gc::run_gc(&self.state).await
    }

    /// Konfiguration.
    pub fn config(&self) -> &SourceHostConfig {
        &self.state.config
    }

    /// SQLite-Pool der Source (z. B. für eigene Auswertungen).
    pub fn db(&self) -> &sqlx::SqlitePool {
        &self.state.db
    }

    /// Signalisiert allen Hintergrund-Tasks das Herunterfahren.
    pub fn shutdown(&self) {
        self.state.shutdown.cancel();
    }
}
