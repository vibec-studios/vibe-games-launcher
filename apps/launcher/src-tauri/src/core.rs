//! Kern des Launchers: hält Einstellungen, Sources, Installationen, Warteschlange und laufende Spiele.
//! Unabhängig von Tauri (Events über [`EventSink`]), damit die Engine ohne Fenster testbar ist.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine;
use parking_lot::{Mutex, RwLock};
use url::Url;
use vibe_source_protocol::{
    current_platform, normalize_base_url, platform_matches, resolve_url, GameManifest,
};

use crate::auth::{AuthManager, SourceCtx};
use crate::catalog::{self, ManifestEntry, SourcePreview, SourceSnapshot, SourceStatus};
use crate::config::{self, DataDirs, Settings, SourceRef, UserSource};
use crate::error::{Error, Result};
use crate::events::{self, EventSink};
use crate::install::db::{game_key, split_key, InstallDb, InstalledGame};
use crate::install::installer::{self, UninstallReport};
use crate::install::queue::{JobKind, Queue};
use crate::models::*;
use crate::secrets::SecretStore;
use crate::{http, launch, store};

/// Intervall der automatischen Update-Prüfung.
pub const UPDATE_INTERVAL: Duration = Duration::from_secs(30 * 60);

pub struct RunningGame {
    pub pid: Option<u32>,
    pub started: Instant,
    /// Signal „bitte beenden“ an die Überwachungs-Task des Prozesses.
    pub stop: Arc<tokio::sync::Notify>,
    /// Beenden wurde angefordert (Knopf „Beenden“).
    pub stopping: bool,
}

pub struct Core {
    pub dirs: DataDirs,
    pub settings: RwLock<Settings>,
    pub defaults: Vec<Url>,
    pub http: reqwest::Client,
    pub auth: Arc<AuthManager>,
    pub events: Arc<dyn EventSink>,
    pub sources: RwLock<Vec<SourceSnapshot>>,
    pub installs: Mutex<InstallDb>,
    pub queue: Queue,
    pub running: Mutex<HashMap<String, RunningGame>>,
    refresh_lock: tokio::sync::Mutex<()>,
}

/// Präfix für Medien-URLs über den eigenen Protokoll-Handler (`vgmedia`).
fn media_prefix() -> &'static str {
    if cfg!(any(windows, target_os = "android")) {
        "http://vgmedia.localhost/"
    } else {
        "vgmedia://localhost/"
    }
}

pub fn media_url(source_key: &str, url: &Url) -> String {
    let enc = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(url.as_str());
    format!("{}{source_key}/{enc}", media_prefix())
}

impl Core {
    pub fn new(
        dirs: DataDirs,
        secrets: Arc<dyn SecretStore>,
        events: Arc<dyn EventSink>,
        defaults: Vec<Url>,
    ) -> Result<Arc<Core>> {
        let settings = Settings::load(&dirs.settings_file())?;
        let http = http::build_client();
        let auth = Arc::new(AuthManager::new(
            http.clone(),
            secrets,
            settings.install_id.clone(),
            dirs.accounts_file(),
            events.clone(),
        ));
        let installs = InstallDb::load(&dirs.installs_file())?;
        let snapshots = config::effective_sources(&settings, &defaults)
            .into_iter()
            .map(SourceSnapshot::new)
            .collect();
        let core = Arc::new(Core {
            dirs,
            settings: RwLock::new(settings),
            defaults,
            http,
            auth,
            events,
            sources: RwLock::new(snapshots),
            installs: Mutex::new(installs),
            queue: Queue::default(),
            running: Mutex::new(HashMap::new()),
            refresh_lock: tokio::sync::Mutex::new(()),
        });
        // Offline-Start: Katalog sofort aus dem Cache anzeigen.
        core.load_from_cache();
        core.restore_queue();
        Ok(core)
    }

    /// Startet Hintergrundaufgaben: Warteschlange, erstes Laden der Sources, periodische Update-Prüfung.
    pub fn start(self: &Arc<Self>) {
        tokio::spawn(crate::install::queue::run_loop(self.clone()));
        let core = self.clone();
        tokio::spawn(async move {
            loop {
                core.refresh_all().await;
                tokio::time::sleep(UPDATE_INTERVAL).await;
            }
        });
    }

    // ---------------------------------------------------------------- Sources

    fn effective_refs(&self) -> Vec<SourceRef> {
        config::effective_sources(&self.settings.read(), &self.defaults)
    }

    pub fn source(&self, key: &str) -> Option<SourceSnapshot> {
        self.sources
            .read()
            .iter()
            .find(|s| s.sref.key == key)
            .cloned()
    }

    fn source_by_url(&self, url: &Url) -> Option<SourceSnapshot> {
        self.sources
            .read()
            .iter()
            .find(|s| &s.sref.base == url)
            .cloned()
    }

    pub fn ctx(&self, source_key: &str) -> Result<SourceCtx> {
        self.source(source_key)
            .map(|s| s.ctx())
            .ok_or_else(|| Error::new("not_found", "Unbekannte Source"))
    }

    /// Füllt Snapshots aus dem Platten-Cache (ohne Netzwerk).
    fn load_from_cache(&self) {
        let root = self.dirs.source_cache();
        let mut sources = self.sources.write();
        for snap in sources.iter_mut().filter(|s| s.sref.enabled) {
            let dir = catalog::source_cache_dir(&root, &snap.sref.key);
            let Ok(bytes) = std::fs::read(dir.join("source.json")) else {
                continue;
            };
            let Ok(index) = catalog::parse_doc::<vibe_source_protocol::SourceIndex>(&bytes) else {
                continue;
            };
            for g in &index.games {
                if let Ok(b) = std::fs::read(dir.join("manifests").join(format!("{}.json", g.id))) {
                    if let Ok(m) = catalog::parse_doc::<GameManifest>(&b) {
                        if m.id == g.id {
                            snap.manifests.insert(
                                g.id.clone(),
                                ManifestEntry {
                                    manifest: Some(m),
                                    error: None,
                                    needs_auth: false,
                                },
                            );
                        }
                    }
                }
            }
            snap.index = Some(index);
        }
    }

    /// Lädt alle Sources neu (bedingte Anfragen) und prüft danach auf Updates.
    pub async fn refresh_all(self: &Arc<Self>) {
        {
            let _g = self.refresh_lock.lock().await;
            let refs = self.effective_refs();
            // Status „lädt“ für Sources ohne Daten
            {
                let mut cur = self.sources.write();
                let mut next = Vec::new();
                for r in &refs {
                    let mut snap = cur
                        .iter()
                        .find(|s| s.sref.base == r.base)
                        .cloned()
                        .unwrap_or_else(|| SourceSnapshot::new(r.clone()));
                    snap.sref = r.clone();
                    if !r.enabled {
                        snap.status = SourceStatus::Disabled;
                    }
                    next.push(snap);
                }
                *cur = next;
            }
            self.events
                .emit(events::SOURCES_CHANGED, serde_json::Value::Null);
            let root = self.dirs.source_cache();
            let loaded = futures_util::future::join_all(
                refs.into_iter()
                    .map(|r| catalog::load_source(&self.auth, &root, r)),
            )
            .await;
            {
                let mut cur = self.sources.write();
                for snap in loaded {
                    if let Some(slot) = cur.iter_mut().find(|s| s.sref.base == snap.sref.base) {
                        // Bei Fehlern den letzten bekannten Katalog behalten.
                        if snap.index.is_none()
                            && slot.index.is_some()
                            && snap.status != SourceStatus::Disabled
                        {
                            slot.status = if snap.status == SourceStatus::Error {
                                SourceStatus::Offline
                            } else {
                                snap.status
                            };
                            slot.error = snap.error;
                        } else {
                            *slot = snap;
                        }
                    }
                }
            }
        }
        self.events
            .emit(events::SOURCES_CHANGED, serde_json::Value::Null);
        self.events
            .emit(events::LIBRARY_CHANGED, serde_json::Value::Null);
        self.check_updates();
    }

    /// Lädt eine Source neu.
    pub async fn refresh_source(self: &Arc<Self>, key: &str) -> Result<()> {
        let snap = self
            .source(key)
            .ok_or_else(|| Error::new("not_found", "Unbekannte Source"))?;
        let loaded =
            catalog::load_source(&self.auth, &self.dirs.source_cache(), snap.sref.clone()).await;
        if let Some(slot) = self.sources.write().iter_mut().find(|s| s.sref.key == key) {
            if loaded.index.is_some() || slot.index.is_none() {
                *slot = loaded;
            } else {
                slot.status = SourceStatus::Offline;
                slot.error = loaded.error;
            }
        }
        self.events
            .emit(events::SOURCES_CHANGED, serde_json::Value::Null);
        self.events
            .emit(events::LIBRARY_CHANGED, serde_json::Value::Null);
        self.check_updates();
        Ok(())
    }

    /// Holt das aktuelle Manifest (für Installationen), mit Cache-Rückfall.
    pub async fn fresh_manifest(&self, source_key: &str, game_id: &str) -> Result<GameManifest> {
        let snap = self
            .source(source_key)
            .ok_or_else(|| Error::new("not_found", "Unbekannte Source"))?;
        let ctx = snap.ctx();
        let manifest_ref = snap
            .index
            .as_ref()
            .and_then(|i| i.games.iter().find(|g| g.id == game_id))
            .map(|g| g.manifest.clone())
            .unwrap_or_else(|| vibe_source_protocol::manifest_path(game_id));
        match catalog::load_manifest(
            &self.auth,
            &self.dirs.source_cache(),
            &ctx,
            game_id,
            &manifest_ref,
        )
        .await
        {
            Ok(f) => {
                if let Some(slot) = self
                    .sources
                    .write()
                    .iter_mut()
                    .find(|s| s.sref.key == source_key)
                {
                    slot.manifests.insert(
                        game_id.into(),
                        ManifestEntry {
                            manifest: Some(f.doc.clone()),
                            error: None,
                            needs_auth: false,
                        },
                    );
                }
                Ok(f.doc)
            }
            Err(e) => {
                if matches!(&e, Error::Api { status: 401, .. }) {
                    return Err(Error::new(
                        "auth_required",
                        "Für dieses Spiel ist eine Anmeldung bei der Source nötig",
                    ));
                }
                Err(e)
            }
        }
    }

    pub async fn preview_source(&self, url: &str) -> Result<SourcePreview> {
        let base = normalize_base_url(url, false)?;
        catalog::preview(&self.http, &base).await
    }

    pub async fn add_source(self: &Arc<Self>, url: &str) -> Result<SourceInfo> {
        let base = normalize_base_url(url, false)?;
        if self.source_by_url(&base).is_some_and(|s| s.sref.enabled) {
            return Err(Error::new(
                "exists",
                "Diese Source ist bereits eingerichtet",
            ));
        }
        // Erst prüfen, dann speichern.
        catalog::preview(&self.http, &base).await?;
        {
            let mut s = self.settings.write();
            if self.defaults.contains(&base) {
                s.disabled_defaults.retain(|d| d != base.as_str());
            } else if !s
                .sources
                .iter()
                .any(|x| normalize_base_url(&x.url, false).ok().as_ref() == Some(&base))
            {
                s.sources.push(UserSource {
                    url: base.to_string(),
                    added_at: store::now_rfc3339(),
                });
            }
            s.save(&self.dirs.settings_file())?;
        }
        self.refresh_all().await;
        let key = config::source_key(&base);
        self.source_info(&key).await
    }

    pub async fn remove_source(self: &Arc<Self>, key: &str) -> Result<()> {
        let snap = self
            .source(key)
            .ok_or_else(|| Error::new("not_found", "Unbekannte Source"))?;
        if snap.sref.is_default {
            return self.set_source_enabled(key, false).await;
        }
        {
            let mut s = self.settings.write();
            s.sources.retain(|x| {
                normalize_base_url(&x.url, false).ok().as_ref() != Some(&snap.sref.base)
            });
            s.save(&self.dirs.settings_file())?;
        }
        self.auth.forget(&snap.sref.base).await;
        let _ = std::fs::remove_dir_all(catalog::source_cache_dir(&self.dirs.source_cache(), key));
        self.refresh_all().await;
        Ok(())
    }

    /// Default-Sources lassen sich deaktivieren und wiederherstellen.
    pub async fn set_source_enabled(self: &Arc<Self>, key: &str, enabled: bool) -> Result<()> {
        let snap = self
            .source(key)
            .ok_or_else(|| Error::new("not_found", "Unbekannte Source"))?;
        if !snap.sref.is_default {
            return Err(Error::new(
                "not_default",
                "Nur Standard-Sources können deaktiviert werden",
            ));
        }
        {
            let mut s = self.settings.write();
            let base = snap.sref.base.to_string();
            s.disabled_defaults.retain(|d| d != &base);
            if !enabled {
                s.disabled_defaults.push(base);
            }
            s.save(&self.dirs.settings_file())?;
        }
        self.refresh_all().await;
        Ok(())
    }

    pub async fn restore_default_sources(self: &Arc<Self>) -> Result<()> {
        {
            let mut s = self.settings.write();
            s.disabled_defaults.clear();
            s.save(&self.dirs.settings_file())?;
        }
        self.refresh_all().await;
        Ok(())
    }

    pub async fn source_info(&self, key: &str) -> Result<SourceInfo> {
        let snap = self
            .source(key)
            .ok_or_else(|| Error::new("not_found", "Unbekannte Source"))?;
        Ok(self.make_source_info(&snap).await)
    }

    pub async fn sources_info(&self) -> Vec<SourceInfo> {
        let snaps = self.sources.read().clone();
        let mut out = Vec::with_capacity(snaps.len());
        for s in &snaps {
            out.push(self.make_source_info(s).await);
        }
        out
    }

    async fn make_source_info(&self, s: &SourceSnapshot) -> SourceInfo {
        let ctx = s.ctx();
        let auth = &ctx.auth;
        let account = self.auth.user(&s.sref.base).map(|u| AccountInfo {
            id: u.id,
            username: u.username,
            email: u.email,
        });
        let has_key =
            auth.mode == vibe_source_protocol::AuthMode::Key && self.auth.has_key(&ctx).await;
        SourceInfo {
            key: s.sref.key.clone(),
            url: s.sref.base.to_string(),
            id: s.index.as_ref().map(|i| i.id.clone()),
            name: s.name(),
            description: s.index.as_ref().and_then(|i| i.description.clone()),
            homepage: s.index.as_ref().and_then(|i| i.homepage.clone()),
            icon: s
                .index
                .as_ref()
                .and_then(|i| i.icon.as_deref())
                .and_then(|r| resolve_url(&s.sref.base, r).ok())
                .map(|u| media_url(&s.sref.key, &u)),
            is_default: s.sref.is_default,
            enabled: s.sref.enabled,
            status: s.status,
            error: s.error.clone(),
            game_count: s.index.as_ref().map(|i| i.games.len()).unwrap_or(0),
            auth: SourceAuthInfo {
                mode: auth.mode,
                required: auth.required,
                registration: auth.registration,
                game_tokens: auth.game_tokens,
                account_url: auth.account_url.clone(),
            },
            account,
            has_key,
            needs_auth: s.manifests.values().any(|m| m.needs_auth),
        }
    }

    // ---------------------------------------------------------------- Bibliothek

    pub(crate) fn game_title(&self, source_key: &str, game_id: &str) -> String {
        if let Some(s) = self.source(source_key) {
            if let Some(m) = s.manifests.get(game_id).and_then(|m| m.manifest.as_ref()) {
                return m.title.clone();
            }
            if let Some(g) = s
                .index
                .as_ref()
                .and_then(|i| i.games.iter().find(|g| g.id == game_id))
            {
                return g.title.clone();
            }
        }
        self.installs
            .lock()
            .get(&game_key(source_key, game_id))
            .map(|g| g.title.clone())
            .unwrap_or_else(|| game_id.to_string())
    }

    pub fn is_running(&self, key: &str) -> bool {
        self.running.lock().contains_key(key)
    }

    fn library_entry(
        &self,
        snap: Option<&SourceSnapshot>,
        source_key: &str,
        game_id: &str,
        installed: Option<&InstalledGame>,
    ) -> LibraryGame {
        let key = game_key(source_key, game_id);
        let channel = self.settings.read().channel.clone();
        let platform = current_platform();
        let summary = snap
            .and_then(|s| s.index.as_ref())
            .and_then(|i| i.games.iter().find(|g| g.id == game_id));
        let mentry = snap.and_then(|s| s.manifests.get(game_id));
        let manifest = mentry.and_then(|m| m.manifest.as_ref());
        let target = manifest.and_then(|m| m.target_version(&channel));
        let target_supported = target.is_some_and(|v| v.build_for(platform).is_some());
        let supported = match (manifest, summary) {
            (Some(_), _) => target_supported,
            (None, Some(g)) => {
                g.platforms.is_empty() || g.platforms.iter().any(|p| platform_matches(p, platform))
            }
            (None, None) => installed.is_some(),
        };
        let resolve = |r: Option<&str>| -> Option<String> {
            let s = snap?;
            let u = resolve_url(&s.sref.base, r?).ok()?;
            Some(media_url(&s.sref.key, &u))
        };
        let icon = resolve(
            manifest
                .and_then(|m| m.icon.as_deref())
                .or(summary.and_then(|g| g.icon.as_deref())),
        );
        let banner = resolve(
            manifest
                .and_then(|m| m.banner.as_deref())
                .or(summary.and_then(|g| g.banner.as_deref())),
        );
        let cover = resolve(
            summary
                .and_then(|g| g.cover.as_deref())
                .or(manifest.and_then(|m| m.cover.as_deref()))
                .or(summary.and_then(|g| g.banner.as_deref()))
                .or(manifest.and_then(|m| m.banner.as_deref())),
        );
        let update_available = match (installed, target) {
            (Some(i), Some(t)) => t.version != i.version && target_supported,
            _ => false,
        };
        LibraryGame {
            key: key.clone(),
            source_key: source_key.to_string(),
            source_name: snap
                .map(|s| s.name())
                .or_else(|| {
                    installed
                        .and_then(|i| Url::parse(&i.source).ok())
                        .and_then(|u| u.host_str().map(String::from))
                })
                .unwrap_or_default(),
            game_id: game_id.to_string(),
            title: manifest
                .map(|m| m.title.clone())
                .or(summary.map(|g| g.title.clone()))
                .or(installed.map(|i| i.title.clone()))
                .unwrap_or_else(|| game_id.to_string()),
            summary: manifest
                .and_then(|m| m.summary.clone())
                .or(summary.and_then(|g| g.summary.clone())),
            cover,
            banner,
            icon,
            tags: manifest
                .map(|m| m.tags.clone())
                .filter(|t| !t.is_empty())
                .or(summary.map(|g| g.tags.clone()))
                .unwrap_or_default(),
            installed_version: installed.map(|i| i.version.clone()),
            target_version: target
                .map(|t| t.version.clone())
                .or(summary.and_then(|g| g.latest_version.clone())),
            update_available,
            supported,
            listed: summary.is_some(),
            early_access: manifest.is_some_and(|m| m.early_access)
                || summary.is_some_and(|g| g.early_access),
            needs_auth: mentry.is_some_and(|m| m.needs_auth),
            running: self.is_running(&key),
            stopping: self.is_stopping(&key),
            job: self.job(&key),
            playtime_secs: installed.map(|i| i.playtime_secs).unwrap_or(0),
            last_played: installed.and_then(|i| i.last_played.clone()),
        }
    }

    /// Alle Spiele aller aktiven Sources plus installierte Spiele, deren Source fehlt.
    pub fn library(&self) -> Vec<LibraryGame> {
        let snaps = self.sources.read().clone();
        let installs = self.installs.lock().games.clone();
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for s in snaps.iter().filter(|s| s.sref.enabled) {
            let Some(index) = &s.index else { continue };
            for g in &index.games {
                let key = game_key(&s.sref.key, &g.id);
                seen.insert(key.clone());
                out.push(self.library_entry(Some(s), &s.sref.key, &g.id, installs.get(&key)));
            }
        }
        for (key, inst) in &installs {
            if seen.contains(key) {
                continue;
            }
            let Some((sk, gid)) = split_key(key) else {
                continue;
            };
            let snap = snaps.iter().find(|s| s.sref.key == sk);
            out.push(self.library_entry(snap, sk, gid, Some(inst)));
        }
        out
    }

    pub fn game_detail(&self, key: &str) -> Result<GameDetail> {
        let (sk, gid) =
            split_key(key).ok_or_else(|| Error::new("not_found", "Unbekanntes Spiel"))?;
        let snap = self.source(sk);
        let installed = self.installs.lock().get(key).cloned();
        let listed = snap
            .as_ref()
            .and_then(|s| s.index.as_ref())
            .is_some_and(|i| i.games.iter().any(|g| g.id == gid));
        if !listed && installed.is_none() {
            return Err(Error::new("not_found", "Spiel nicht gefunden"));
        }
        let game = self.library_entry(snap.as_ref(), sk, gid, installed.as_ref());
        let mentry = snap.as_ref().and_then(|s| s.manifests.get(gid));
        let manifest = mentry.and_then(|m| m.manifest.as_ref());
        let channel = self.settings.read().channel.clone();
        let platform = current_platform();
        let resolve = |r: &str| -> Option<String> {
            let s = snap.as_ref()?;
            let u = resolve_url(&s.sref.base, r).ok()?;
            Some(media_url(&s.sref.key, &u))
        };
        let target_version = manifest
            .and_then(|m| m.target_version(&channel))
            .map(|v| v.version.clone());
        let versions = manifest
            .map(|m| {
                m.versions
                    .iter()
                    .map(|v| VersionInfo {
                        version: v.version.clone(),
                        title: v.title.clone(),
                        released_at: v.released_at.clone(),
                        channel: v.channel.as_str().to_string(),
                        changelog: v.changelog.clone(),
                        installed: installed.as_ref().is_some_and(|i| i.version == v.version),
                        target: target_version.as_deref() == Some(v.version.as_str()),
                        supported: v.build_for(platform).is_some(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let gallery = manifest
            .map(|m| {
                m.gallery
                    .iter()
                    .filter_map(|g| {
                        let url = resolve(&g.url)?;
                        let thumbnail = g
                            .thumbnail
                            .as_deref()
                            .and_then(resolve)
                            .unwrap_or_else(|| url.clone());
                        Some(GalleryItem {
                            kind: match g.kind {
                                vibe_source_protocol::MediaKind::Image => "image".into(),
                                vibe_source_protocol::MediaKind::Video => "video".into(),
                            },
                            url,
                            thumbnail,
                            caption: g.caption.clone(),
                            width: g.width,
                            height: g.height,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let files = if let Some(i) = &installed {
            Some(FilesInfo {
                origin: "installed".into(),
                version: i.version.clone(),
                platform: i.platform.clone(),
                mode: match i.mode {
                    crate::install::db::InstallMode::Files => "files".into(),
                    crate::install::db::InstallMode::Archive => "archive".into(),
                },
                files: i
                    .files
                    .iter()
                    .map(|f| FileInfo {
                        path: f.path.clone(),
                        size: f.size,
                    })
                    .collect(),
                total_size: i.size(),
                download_size: i.size(),
                install_dir: Some(i.install_dir.display().to_string()),
            })
        } else {
            manifest
                .and_then(|m| m.target_version(&channel))
                .and_then(|v| {
                    let b = v.build_for(platform)?;
                    let archive = b.files.is_empty().then_some(b.archive.as_ref()).flatten();
                    Some(FilesInfo {
                        origin: "target".into(),
                        version: v.version.clone(),
                        platform: b.platform.clone(),
                        mode: if archive.is_some() {
                            "archive".into()
                        } else {
                            "files".into()
                        },
                        files: b
                            .files
                            .iter()
                            .map(|f| FileInfo {
                                path: f.path.clone(),
                                size: f.size,
                            })
                            .collect(),
                        total_size: b.size,
                        download_size: archive.map(|a| a.size).unwrap_or(b.size),
                        install_dir: None,
                    })
                })
        };
        Ok(GameDetail {
            game,
            description: manifest.and_then(|m| m.description.clone()),
            developer: manifest.and_then(|m| m.developer.clone()),
            website: manifest.and_then(|m| m.website.clone()),
            logo: manifest.and_then(|m| m.logo.as_deref()).and_then(resolve),
            links: manifest
                .map(|m| {
                    m.links
                        .iter()
                        .filter_map(|l| {
                            let base = &snap.as_ref()?.sref.base;
                            let u = resolve_url(base, &l.url).ok()?;
                            Some(LinkInfo {
                                label: l.label.clone(),
                                url: u.to_string(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
            gallery,
            versions,
            files,
            platform: platform.to_string(),
            manifest_error: mentry.and_then(|m| m.error.clone()),
            source_url: snap
                .as_ref()
                .map(|s| s.sref.base.to_string())
                .unwrap_or_default(),
        })
    }

    /// Markiert Updates und reiht sie bei „automatisch aktualisieren“ ein.
    pub fn check_updates(&self) -> usize {
        let auto = self.settings.read().auto_update;
        let lib = self.library();
        let mut n = 0;
        for g in lib.iter().filter(|g| g.update_available) {
            n += 1;
            if auto && !g.running && g.job.is_none() {
                if let Err(e) = self.enqueue(&g.key, JobKind::Update) {
                    tracing::info!("Auto-Update {}: {e}", g.key);
                }
            }
        }
        n
    }

    // ---------------------------------------------------------------- Installation

    fn install_root(&self) -> PathBuf {
        self.settings
            .read()
            .install_dir
            .clone()
            .unwrap_or_else(|| self.dirs.default_games_dir())
    }

    /// Wählt einen freien Installationsordner: `<root>/<gameId>`, bei Kollision `<root>/<gameId>-<sourceKey>`.
    pub(crate) fn choose_install_dir(&self, source_key: &str, game_id: &str) -> Result<PathBuf> {
        let root = self.install_root();
        let key = game_key(source_key, game_id);
        let usable = |p: &PathBuf| -> bool {
            if self.installs.lock().dir_in_use(p, &key) {
                return false;
            }
            match std::fs::read_dir(p) {
                Err(_) => true,
                Ok(rd) => rd
                    .flatten()
                    .all(|e| e.file_name() == crate::install::STAGING_DIR),
            }
        };
        for name in [game_id.to_string(), format!("{game_id}-{source_key}")] {
            let p = root.join(&name);
            if usable(&p) {
                return Ok(p);
            }
        }
        Err(Error::new(
            "dir_conflict",
            format!("Kein freier Installationsordner in {}", root.display()),
        ))
    }

    pub fn uninstall(&self, key: &str) -> Result<UninstallReport> {
        if self.is_running(key) {
            return Err(Error::new(
                "game_running",
                "Das Spiel läuft gerade – bitte zuerst beenden",
            ));
        }
        if self
            .queue
            .active
            .lock()
            .as_ref()
            .is_some_and(|a| a.key == key)
        {
            return Err(Error::new(
                "busy",
                "Bitte zuerst den laufenden Download abbrechen",
            ));
        }
        let _ = self.cancel(key);
        let rec = self
            .installs
            .lock()
            .get(key)
            .cloned()
            .ok_or_else(|| Error::new("not_installed", "Das Spiel ist nicht installiert"))?;
        let report = installer::uninstall(&rec.install_dir, &rec.files)?;
        self.installs.lock().remove(key)?;
        self.events
            .emit(events::LIBRARY_CHANGED, serde_json::Value::Null);
        let mut msg = format!("{} wurde deinstalliert", rec.title);
        if report.kept_dir {
            msg.push_str(" – der Ordner enthält noch eigene Dateien und wurde behalten");
        }
        events::notify(self.events.as_ref(), "success", msg);
        Ok(report)
    }

    pub fn install_dir_of(&self, key: &str) -> Result<PathBuf> {
        self.installs
            .lock()
            .get(key)
            .map(|g| g.install_dir.clone())
            .ok_or_else(|| Error::new("not_installed", "Das Spiel ist nicht installiert"))
    }

    // ---------------------------------------------------------------- Einstellungen

    pub fn settings_dto(&self) -> SettingsDto {
        let s = self.settings.read();
        SettingsDto {
            theme: s.theme,
            channel: s.channel.clone(),
            auto_update: s.auto_update,
            install_dir: s
                .install_dir
                .clone()
                .unwrap_or_else(|| self.dirs.default_games_dir())
                .display()
                .to_string(),
            install_dir_is_default: s.install_dir.is_none(),
        }
    }

    pub fn update_settings(&self, patch: SettingsPatch) -> Result<SettingsDto> {
        let mut recheck = false;
        {
            let mut s = self.settings.write();
            if let Some(t) = patch.theme {
                s.theme = t;
            }
            if let Some(c) = patch.channel {
                if c != "stable" && c != "beta" {
                    return Err(Error::new("validation_failed", "Unbekannter Kanal"));
                }
                recheck |= s.channel != c;
                s.channel = c;
            }
            if let Some(a) = patch.auto_update {
                recheck |= a && !s.auto_update;
                s.auto_update = a;
            }
            s.save(&self.dirs.settings_file())?;
        }
        if recheck {
            self.check_updates();
            self.events
                .emit(events::LIBRARY_CHANGED, serde_json::Value::Null);
        }
        Ok(self.settings_dto())
    }

    /// Setzt den Installationsordner für neue Spiele (`None` = Standard). Der Pfad stammt aus dem
    /// Ordner-Dialog des Rust-Kerns, nie direkt aus dem Frontend.
    pub fn set_install_dir(&self, dir: Option<PathBuf>) -> Result<SettingsDto> {
        if let Some(d) = &dir {
            if !d.is_absolute() {
                return Err(Error::new(
                    "validation_failed",
                    "Bitte einen absoluten Ordner wählen",
                ));
            }
            std::fs::create_dir_all(d)?;
            // Schreibrechte prüfen
            let probe = d.join(".vibe-write-test");
            std::fs::write(&probe, b"ok").map_err(|e| {
                Error::new(
                    "not_writable",
                    format!("Ordner ist nicht beschreibbar: {e}"),
                )
            })?;
            let _ = std::fs::remove_file(&probe);
        }
        {
            let mut s = self.settings.write();
            s.install_dir = dir;
            s.save(&self.dirs.settings_file())?;
        }
        Ok(self.settings_dto())
    }

    // ---------------------------------------------------------------- Spielen

    pub async fn launch(self: &Arc<Self>, key: &str) -> Result<()> {
        if self.is_running(key) {
            return Err(Error::new("game_running", "Das Spiel läuft bereits"));
        }
        if self.job(key).is_some() {
            return Err(Error::new(
                "busy",
                "Das Spiel wird gerade heruntergeladen oder geprüft",
            ));
        }
        let rec = self
            .installs
            .lock()
            .get(key)
            .cloned()
            .ok_or_else(|| Error::new("not_installed", "Das Spiel ist nicht installiert"))?;
        let (sk, gid) =
            split_key(key).ok_or_else(|| Error::new("not_found", "Unbekanntes Spiel"))?;
        let snap = self.source(sk);
        let base =
            Url::parse(&rec.source).map_err(|_| Error::msg("Ungültige Source im Datensatz"))?;
        let ctx = snap
            .as_ref()
            .map(|s| s.ctx())
            .unwrap_or_else(|| SourceCtx::public(base.clone()));

        let mut env = launch::base_env(&base, gid, &rec.version);
        if let Some(mp) = snap
            .as_ref()
            .and_then(|s| s.index.as_ref())
            .and_then(|i| i.services.multiplayer.as_deref())
            .and_then(|m| resolve_url(&base, m).ok())
        {
            env.push((
                vibe_source_protocol::launch_env::MULTIPLAYER_URL.into(),
                mp.to_string(),
            ));
        }
        if let Some(user) = self.auth.user(&base) {
            env.push((vibe_source_protocol::launch_env::USER_ID.into(), user.id));
            env.push((
                vibe_source_protocol::launch_env::USERNAME.into(),
                user.username,
            ));
            match tokio::time::timeout(Duration::from_secs(15), self.auth.game_token(&ctx, gid))
                .await
            {
                Ok(Ok(Some(t))) => {
                    env.push((vibe_source_protocol::launch_env::TOKEN.into(), t.token));
                    env.push((
                        vibe_source_protocol::launch_env::TOKEN_EXPIRES.into(),
                        t.expires_at,
                    ));
                    if let Some(mp) = t.multiplayer_url {
                        if !env
                            .iter()
                            .any(|(k, _)| k == vibe_source_protocol::launch_env::MULTIPLAYER_URL)
                        {
                            env.push((
                                vibe_source_protocol::launch_env::MULTIPLAYER_URL.into(),
                                mp,
                            ));
                        }
                    }
                }
                Ok(Ok(None)) => {}
                Ok(Err(e)) => {
                    tracing::warn!("Spiel-Token für {key}: {e}");
                    events::notify(self.events.as_ref(), "warning", "Spiel-Token konnte nicht geholt werden – Online-Funktionen sind evtl. eingeschränkt.");
                }
                Err(_) => tracing::warn!("Spiel-Token für {key}: Zeitüberschreitung"),
            }
        }
        let plan = launch::plan(&rec, env)?;
        let mut child = launch::spawn(&plan)?;
        let started = Instant::now();
        let stop = Arc::new(tokio::sync::Notify::new());
        self.running.lock().insert(
            key.to_string(),
            RunningGame {
                pid: child.id(),
                started,
                stop: stop.clone(),
                stopping: false,
            },
        );
        self.events.emit(
            events::GAME_STATE,
            serde_json::json!({ "key": key, "running": true }),
        );
        self.events
            .emit(events::LIBRARY_CHANGED, serde_json::Value::Null);

        let core = self.clone();
        let key = key.to_string();
        tokio::spawn(async move {
            let mut stopped = false;
            let status = tokio::select! {
                s = child.wait() => s,
                _ = stop.notified() => {
                    stopped = true;
                    if let Some(pid) = child.id() {
                        launch::request_close(pid).await;
                    }
                    match tokio::time::timeout(launch::STOP_GRACE, child.wait()).await {
                        Ok(s) => s,
                        Err(_) => {
                            tracing::info!("{key} reagiert nicht auf Beenden – wird hart beendet");
                            launch::force_kill(&mut child).await;
                            child.wait().await
                        }
                    }
                }
            };
            let secs = started.elapsed().as_secs();
            core.running.lock().remove(&key);
            {
                let mut db = core.installs.lock();
                if let Some(mut g) = db.get(&key).cloned() {
                    g.playtime_secs += secs;
                    g.last_played = Some(store::now_rfc3339());
                    let _ = db.put(key.clone(), g);
                }
            }
            match status {
                Ok(s) if !stopped && !s.success() && secs < 5 => events::notify(
                    core.events.as_ref(),
                    "warning",
                    format!("Das Spiel wurde sofort wieder beendet ({s})"),
                ),
                Err(e) => tracing::warn!("Warten auf {key}: {e}"),
                _ => {}
            }
            let playtime = core
                .installs
                .lock()
                .get(&key)
                .map(|g| g.playtime_secs)
                .unwrap_or(0);
            core.events.emit(
                events::GAME_STATE,
                serde_json::json!({ "key": key, "running": false, "playtimeSecs": playtime }),
            );
            core.events
                .emit(events::LIBRARY_CHANGED, serde_json::Value::Null);
        });
        Ok(())
    }

    /// Beendet ein laufendes Spiel: erst freundlich (Fenster schließen), nach [`launch::STOP_GRACE`] hart.
    pub fn stop_game(&self, key: &str) -> Result<()> {
        let mut running = self.running.lock();
        let g = running
            .get_mut(key)
            .ok_or_else(|| Error::new("not_running", "Das Spiel läuft nicht"))?;
        if !g.stopping {
            g.stopping = true;
            g.stop.notify_one();
        }
        drop(running);
        self.events
            .emit(events::LIBRARY_CHANGED, serde_json::Value::Null);
        Ok(())
    }

    pub fn is_stopping(&self, key: &str) -> bool {
        self.running.lock().get(key).is_some_and(|g| g.stopping)
    }

    /// Sucht für ein Spiel sofort nach Updates (Source + Manifest neu laden). Bei „automatisch
    /// aktualisieren“ wird ein gefundenes Update wie üblich eingereiht.
    pub async fn check_game_update(self: &Arc<Self>, key: &str) -> Result<UpdateCheck> {
        let (sk, _) = split_key(key).ok_or_else(|| Error::new("not_found", "Unbekanntes Spiel"))?;
        self.refresh_source(sk).await?;
        let snap = self.source(sk);
        let offline = snap
            .as_ref()
            .is_none_or(|s| matches!(s.status, SourceStatus::Offline | SourceStatus::Error));
        if offline {
            let why = snap.and_then(|s| s.error).unwrap_or_default();
            return Err(Error::new(
                "source_offline",
                if why.is_empty() {
                    "Die Source ist nicht erreichbar – bitte später erneut versuchen".to_string()
                } else {
                    format!("Die Source ist nicht erreichbar: {why}")
                },
            ));
        }
        let g = self
            .library()
            .into_iter()
            .find(|g| g.key == key)
            .ok_or_else(|| Error::new("not_found", "Unbekanntes Spiel"))?;
        Ok(UpdateCheck {
            update_available: g.update_available,
            installed_version: g.installed_version,
            target_version: g.target_version,
            auto_update: self.settings.read().auto_update && !g.running,
        })
    }

    // ---------------------------------------------------------------- Medien

    /// Ist `url` als Medium dieser Source bekannt (oder liegt auf ihrem Server)?
    pub fn media_allowed(snap: &SourceSnapshot, url: &Url) -> bool {
        if vibe_source_protocol::same_origin(&snap.sref.base, url) {
            return true;
        }
        let base = &snap.sref.base;
        let matches = |r: Option<&str>| {
            r.and_then(|r| resolve_url(base, r).ok())
                .is_some_and(|u| &u == url)
        };
        if let Some(i) = &snap.index {
            if matches(i.icon.as_deref()) {
                return true;
            }
            for g in &i.games {
                if matches(g.icon.as_deref())
                    || matches(g.banner.as_deref())
                    || matches(g.cover.as_deref())
                {
                    return true;
                }
            }
        }
        for m in snap.manifests.values().filter_map(|m| m.manifest.as_ref()) {
            if matches(m.icon.as_deref())
                || matches(m.banner.as_deref())
                || matches(m.cover.as_deref())
                || matches(m.logo.as_deref())
            {
                return true;
            }
            for g in &m.gallery {
                if matches(Some(&g.url)) || matches(g.thumbnail.as_deref()) {
                    return true;
                }
            }
        }
        false
    }
}
