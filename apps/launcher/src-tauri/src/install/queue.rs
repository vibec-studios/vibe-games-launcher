//! Warteschlange: immer nur **ein** aktives Spiel; innerhalb des Spiels laden bis zu 4 Dateien parallel.
//!
//! Die Warteschlange wird in `queue.json` gespeichert. Nach einem Neustart laufen wartende/aktive Jobs
//! weiter (Range-Resume aus den `.part`-Dateien), pausierte bleiben pausiert.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;
use vibe_source_protocol::current_platform;

use crate::core::Core;
use crate::error::{Error, Result};
use crate::events;
use crate::install::db::{split_key, InstalledGame};
use crate::install::installer::{self, InstallRequest};
use crate::install::progress::{Phase, Snapshot, Tracker};
use crate::store;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JobKind {
    Install,
    Update,
    Repair,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JobState {
    Queued,
    Running,
    Paused,
    Failed,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub key: String,
    pub title: String,
    pub kind: JobKind,
    pub state: JobState,
    pub phase: Phase,
    pub version: Option<String>,
    pub progress: Snapshot,
    pub error: Option<String>,
    #[serde(skip)]
    pub dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedJob {
    key: String,
    title: String,
    kind: JobKind,
    paused: bool,
    #[serde(default)]
    dir: Option<PathBuf>,
}

const REASON_NONE: u8 = 0;
const REASON_PAUSE: u8 = 1;
const REASON_CANCEL: u8 = 2;
const REASON_REQUEUE: u8 = 3;

#[derive(Clone)]
pub struct Active {
    pub key: String,
    cancel: CancellationToken,
    reason: Arc<AtomicU8>,
}

impl Active {
    fn stop(&self, reason: u8) {
        self.reason.store(reason, Ordering::SeqCst);
        self.cancel.cancel();
    }
}

#[derive(Default)]
pub struct Queue {
    pub jobs: parking_lot::Mutex<Vec<Job>>,
    pub active: parking_lot::Mutex<Option<Active>>,
    pub notify: tokio::sync::Notify,
}

impl Core {
    fn persist_queue(&self) {
        let list: Vec<PersistedJob> = self
            .queue
            .jobs
            .lock()
            .iter()
            .map(|j| PersistedJob {
                key: j.key.clone(),
                title: j.title.clone(),
                kind: j.kind,
                paused: matches!(j.state, JobState::Paused | JobState::Failed),
                dir: j.dir.clone(),
            })
            .collect();
        if let Err(e) = store::write_json_atomic(&self.dirs.queue_file(), &list) {
            tracing::warn!("queue.json: {e}");
        }
    }

    fn emit_queue(&self) {
        let jobs = self.queue.jobs.lock().clone();
        self.events.emit(
            events::QUEUE_CHANGED,
            serde_json::to_value(&jobs).unwrap_or_default(),
        );
    }

    fn queue_changed(&self) {
        self.persist_queue();
        self.emit_queue();
        self.events
            .emit(events::LIBRARY_CHANGED, serde_json::Value::Null);
    }

    /// Stellt die gespeicherte Warteschlange wieder her.
    pub(crate) fn restore_queue(&self) {
        let list: Vec<PersistedJob> = store::read_json(&self.dirs.queue_file())
            .ok()
            .flatten()
            .unwrap_or_default();
        let mut jobs = self.queue.jobs.lock();
        for p in list {
            if jobs.iter().any(|j| j.key == p.key) {
                continue;
            }
            jobs.push(Job {
                key: p.key,
                title: p.title,
                kind: p.kind,
                state: if p.paused {
                    JobState::Paused
                } else {
                    JobState::Queued
                },
                phase: Phase::Preparing,
                version: None,
                progress: Snapshot::default(),
                error: None,
                dir: p.dir,
            });
        }
    }

    pub fn jobs(&self) -> Vec<Job> {
        self.queue.jobs.lock().clone()
    }

    pub fn job(&self, key: &str) -> Option<Job> {
        self.queue
            .jobs
            .lock()
            .iter()
            .find(|j| j.key == key)
            .cloned()
    }

    /// Reiht einen Job ein (oder setzt einen pausierten/fehlgeschlagenen fort).
    pub fn enqueue(&self, key: &str, kind: JobKind) -> Result<()> {
        let (source_key, game_id) =
            split_key(key).ok_or_else(|| Error::new("not_found", "Unbekanntes Spiel"))?;
        if self.is_running(key) {
            return Err(Error::new(
                "game_running",
                "Das Spiel läuft gerade – bitte zuerst beenden",
            ));
        }
        let installed = self.installs.lock().get(key).is_some();
        if matches!(kind, JobKind::Update | JobKind::Repair) && !installed {
            return Err(Error::new(
                "not_installed",
                "Das Spiel ist nicht installiert",
            ));
        }
        let title = self.game_title(source_key, game_id);
        {
            let mut jobs = self.queue.jobs.lock();
            if let Some(j) = jobs.iter_mut().find(|j| j.key == key) {
                if matches!(j.state, JobState::Paused | JobState::Failed) {
                    j.state = JobState::Queued;
                    j.error = None;
                }
                if j.kind != JobKind::Install && kind == JobKind::Repair {
                    j.kind = JobKind::Repair;
                }
            } else {
                let kind = if kind == JobKind::Install && installed {
                    JobKind::Update
                } else {
                    kind
                };
                jobs.push(Job {
                    key: key.to_string(),
                    title,
                    kind,
                    state: JobState::Queued,
                    phase: Phase::Preparing,
                    version: None,
                    progress: Snapshot::default(),
                    error: None,
                    dir: None,
                });
            }
        }
        self.queue_changed();
        self.queue.notify.notify_one();
        Ok(())
    }

    pub fn pause(&self, key: &str) -> Result<()> {
        if let Some(a) = self.queue.active.lock().as_ref().filter(|a| a.key == key) {
            a.stop(REASON_PAUSE);
            return Ok(());
        }
        let mut changed = false;
        if let Some(j) = self
            .queue
            .jobs
            .lock()
            .iter_mut()
            .find(|j| j.key == key && j.state == JobState::Queued)
        {
            j.state = JobState::Paused;
            changed = true;
        }
        if changed {
            self.queue_changed();
        }
        Ok(())
    }

    /// Setzt fort und zieht den Job nach vorn (ein anderes aktives Spiel wird zurückgestellt).
    pub fn resume(&self, key: &str) -> Result<()> {
        {
            let mut jobs = self.queue.jobs.lock();
            let Some(pos) = jobs.iter().position(|j| j.key == key) else {
                return Err(Error::new("not_found", "Kein Download für dieses Spiel"));
            };
            let mut job = jobs.remove(pos);
            if job.state != JobState::Running {
                job.state = JobState::Queued;
                job.error = None;
            }
            jobs.insert(0, job);
        }
        if let Some(a) = self.queue.active.lock().as_ref().filter(|a| a.key != key) {
            a.stop(REASON_REQUEUE);
        }
        self.queue_changed();
        self.queue.notify.notify_one();
        Ok(())
    }

    pub fn cancel(&self, key: &str) -> Result<()> {
        if let Some(a) = self.queue.active.lock().as_ref().filter(|a| a.key == key) {
            a.stop(REASON_CANCEL);
            return Ok(());
        }
        let removed = {
            let mut jobs = self.queue.jobs.lock();
            let pos = jobs.iter().position(|j| j.key == key);
            pos.map(|p| jobs.remove(p))
        };
        if let Some(job) = removed {
            if let Some(dir) = &job.dir {
                installer::discard_staging(dir);
            }
            self.queue_changed();
        }
        Ok(())
    }

    fn update_job(&self, key: &str, f: impl FnOnce(&mut Job)) {
        if let Some(j) = self.queue.jobs.lock().iter_mut().find(|j| j.key == key) {
            f(j);
        }
    }

    fn remove_job(&self, key: &str) -> Option<Job> {
        let mut jobs = self.queue.jobs.lock();
        let pos = jobs.iter().position(|j| j.key == key)?;
        Some(jobs.remove(pos))
    }
}

/// Endlosschleife: arbeitet die Warteschlange ab.
pub async fn run_loop(core: Arc<Core>) {
    loop {
        let next = {
            let jobs = core.queue.jobs.lock();
            jobs.iter()
                .find(|j| j.state == JobState::Queued)
                .map(|j| j.key.clone())
        };
        match next {
            Some(key) => run_job(&core, key).await,
            None => core.queue.notify.notified().await,
        }
    }
}

async fn run_job(core: &Arc<Core>, key: String) {
    let cancel = CancellationToken::new();
    let reason = Arc::new(AtomicU8::new(REASON_NONE));
    let tracker = Arc::new(Tracker::default());
    *core.queue.active.lock() = Some(Active {
        key: key.clone(),
        cancel: cancel.clone(),
        reason: reason.clone(),
    });
    let Some(job) = core.job(&key) else {
        *core.queue.active.lock() = None;
        return;
    };
    core.update_job(&key, |j| {
        j.state = JobState::Running;
        j.error = None;
        j.progress = Snapshot::default();
        j.phase = Phase::Preparing;
    });
    core.queue_changed();

    // Fortschritts-Ticker: ~10 Events pro Sekunde.
    let stop = CancellationToken::new();
    let ticker = {
        let (core, key, tracker, stop) = (core.clone(), key.clone(), tracker.clone(), stop.clone());
        tokio::spawn(async move {
            let mut iv = tokio::time::interval(Duration::from_millis(100));
            iv.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = iv.tick() => {}
                    _ = stop.cancelled() => break,
                }
                let snap = tracker.sample();
                let phase = tracker.phase();
                core.update_job(&key, |j| {
                    j.progress = snap;
                    j.phase = phase;
                });
                if let Some(j) = core.job(&key) {
                    core.events.emit(
                        events::DOWNLOAD_PROGRESS,
                        serde_json::to_value(&j).unwrap_or_default(),
                    );
                }
            }
        })
    };

    let result = execute(core, &key, job.kind, &tracker, &cancel).await;
    stop.cancel();
    let _ = ticker.await;
    *core.queue.active.lock() = None;

    match result {
        Ok(message) => {
            core.remove_job(&key);
            events::notify(core.events.as_ref(), "success", message);
        }
        Err(Error::Interrupted) => match reason.load(Ordering::SeqCst) {
            REASON_CANCEL => {
                if let Some(job) = core.remove_job(&key) {
                    if let Some(dir) = &job.dir {
                        installer::discard_staging(dir);
                    }
                }
            }
            REASON_REQUEUE => core.update_job(&key, |j| j.state = JobState::Queued),
            _ => core.update_job(&key, |j| j.state = JobState::Paused),
        },
        Err(e) => {
            tracing::warn!("Job {key} fehlgeschlagen: {e}");
            let msg = e.to_string();
            core.update_job(&key, |j| {
                j.state = JobState::Failed;
                j.error = Some(msg.clone());
            });
            events::notify(
                core.events.as_ref(),
                "error",
                format!("{}: {msg}", job.title),
            );
        }
    }
    core.queue_changed();
}

/// Führt einen Job aus und gibt eine Erfolgsmeldung zurück.
async fn execute(
    core: &Arc<Core>,
    key: &str,
    kind: JobKind,
    tracker: &Tracker,
    cancel: &CancellationToken,
) -> Result<String> {
    let (source_key, game_id) =
        split_key(key).ok_or_else(|| Error::new("not_found", "Unbekanntes Spiel"))?;
    let snap = core.source(source_key).ok_or_else(|| {
        Error::new(
            "source_missing",
            "Die Source dieses Spiels ist nicht (mehr) eingerichtet",
        )
    })?;
    if !snap.sref.enabled {
        return Err(Error::new(
            "source_disabled",
            "Die Source dieses Spiels ist deaktiviert",
        ));
    }
    let ctx = snap.ctx();
    let manifest = core.fresh_manifest(source_key, game_id).await?;
    let prev: Option<InstalledGame> = core.installs.lock().get(key).cloned();
    let channel = core.settings.read().channel.clone();
    let version = match (kind, &prev) {
        (JobKind::Repair, Some(p)) => manifest
            .version(&p.version)
            .or_else(|| manifest.target_version(&channel)),
        _ => manifest.target_version(&channel),
    }
    .ok_or_else(|| Error::new("no_version", "Für dieses Spiel ist keine Version verfügbar"))?;
    let build = version.build_for(current_platform()).ok_or_else(|| {
        Error::new(
            "unsupported",
            "Dieses Spiel ist für dein System nicht verfügbar",
        )
    })?;
    core.update_job(key, |j| j.version = Some(version.version.clone()));

    let dir = match &prev {
        Some(p) => p.install_dir.clone(),
        None => match core.job(key).and_then(|j| j.dir) {
            Some(d) => d,
            None => core.choose_install_dir(source_key, game_id)?,
        },
    };
    core.update_job(key, |j| j.dir = Some(dir.clone()));
    core.persist_queue();
    if core.is_running(key) {
        return Err(Error::new(
            "game_running",
            "Das Spiel läuft gerade – bitte zuerst beenden",
        ));
    }

    let req = InstallRequest {
        ctx: &ctx,
        build,
        dir: &dir,
        prev: prev.as_ref().filter(|p| p.install_dir == dir),
        full_verify: kind == JobKind::Repair,
    };
    let outcome = installer::install_build(&core.auth, req, tracker, cancel).await?;

    let now = store::now_rfc3339();
    let record = InstalledGame {
        source: ctx.base.to_string(),
        game_id: game_id.to_string(),
        title: manifest.title.clone(),
        version: version.version.clone(),
        platform: build.platform.clone(),
        install_dir: dir,
        mode: outcome.mode,
        files: outcome.files,
        launch: build.launch.clone(),
        installed_at: prev
            .as_ref()
            .map(|p| p.installed_at.clone())
            .unwrap_or_else(|| now.clone()),
        updated_at: now,
        playtime_secs: prev.as_ref().map(|p| p.playtime_secs).unwrap_or(0),
        last_played: prev.as_ref().and_then(|p| p.last_played.clone()),
    };
    core.installs.lock().put(key.to_string(), record)?;

    let title = &manifest.title;
    Ok(match kind {
        JobKind::Repair if outcome.replaced == 0 => {
            format!("{title}: alle Dateien sind in Ordnung")
        }
        JobKind::Repair => format!("{title}: {} Datei(en) repariert", outcome.replaced),
        _ if prev.as_ref().is_some_and(|p| p.version != version.version) => {
            format!("{title} wurde auf {} aktualisiert", version.version)
        }
        _ => format!("{title} {} ist installiert", version.version),
    })
}
