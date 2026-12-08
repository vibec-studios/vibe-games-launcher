//! Download-Speicher (R2/S3): hält die Dateien der neuesten Version eingeschalteter Spiele. `/files/<sha>` leitet
//! nach der normalen Zugriffsprüfung auf einen kurz gültigen Link um, der Rest kommt wie immer von diesem Server.
//!
//! „Neueste“ heißt: je Plattform der zuletzt veröffentlichte Build, egal ob stabil oder Beta. Was nicht mehr dazu
//! gehört, wird aus dem Download-Speicher gelöscht. Der Hauptspeicher bleibt davon unberührt.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::http::{header, HeaderMap};
use serde::Serialize;
use tokio_util::sync::CancellationToken;

use crate::config::CdnConfig;
use crate::error::AppResult;
use crate::range::{parse_range, RangeResult};
use crate::state::AppState;
use crate::store::{BlobStore, LinkSigner};
use crate::util::{self, ClientIp};

/// Gültigkeit eines Links. Geprüft wird sie nur beim Start des Downloads.
const LINK_VALID: Duration = Duration::from_secs(10 * 60);
const CHECK_INTERVAL: Duration = Duration::from_secs(5 * 60);
const RETRY_INTERVAL: Duration = Duration::from_secs(60);
/// So oft wird der Inhalt des Buckets vollständig abgeglichen.
const RECONCILE_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
/// Fragt ein Launcher dieselbe Stelle einer Datei so bald noch einmal an, kam er beim Download-Speicher nicht durch.
const REPEAT_WINDOW: Duration = Duration::from_secs(3 * 60);
/// So lange bekommt er dann alles direkt von hier.
const DIRECT_FOR: Duration = Duration::from_secs(15 * 60);

/// Neuester veröffentlichter Build je Spiel und Plattform (`n = 1`).
const RANKED: &str =
    "SELECT b.id AS build_id, v.game_id, v.version, v.channel, b.platform, g.cdn, \
     ROW_NUMBER() OVER (PARTITION BY v.game_id, b.platform \
       ORDER BY COALESCE(v.released_at, v.created_at) DESC, v.id DESC, b.id DESC) AS n \
     FROM builds b JOIN versions v ON v.id = b.version_id JOIN games g ON g.id = v.game_id \
     WHERE v.published = 1 AND g.visibility != 'draft'";

fn wanted_sql() -> String {
    format!(
        "SELECT DISTINCT f.sha256 FROM build_files f JOIN ({RANKED}) r ON r.build_id = f.build_id \
         WHERE r.n = 1 AND r.cdn = 1 AND f.size > 0"
    )
}

#[derive(Default)]
struct Client {
    /// Datei → (Startposition, Zeitpunkt) der letzten Umleitung
    files: HashMap<String, (u64, Instant)>,
    direct_until: Option<Instant>,
}

#[derive(Default)]
struct Checks {
    last: Option<Instant>,
    reconciled: Option<Instant>,
}

pub struct Cdn {
    store: BlobStore,
    signer: LinkSigner,
    /// So lange bleiben überholte Dateien noch liegen, damit laufende Downloads fertig werden.
    unused_grace: Duration,
    wake: tokio::sync::Notify,
    /// Erst nach erfolgreicher Prüfung wird umgeleitet – ein gesperrter Schlüssel legt so keine Downloads lahm.
    healthy: AtomicBool,
    error: Mutex<Option<String>>,
    /// Laufender Upload: Größe (0 = keiner) und bisher gelesene Bytes
    upload_size: AtomicU64,
    upload_done: AtomicU64,
    checks: Mutex<Checks>,
    clients: Mutex<HashMap<u64, Client>>,
}

impl Cdn {
    pub fn new(config: &CdnConfig) -> Result<Self, String> {
        let (store, signer) = BlobStore::cdn(config)?;
        Ok(Self {
            store,
            signer,
            unused_grace: Duration::from_secs(config.unused_grace_secs),
            wake: Default::default(),
            healthy: AtomicBool::new(false),
            error: Mutex::new(None),
            upload_size: AtomicU64::new(0),
            upload_done: AtomicU64::new(0),
            checks: Default::default(),
            clients: Default::default(),
        })
    }

    pub fn wake(&self) {
        self.wake.notify_one();
    }

    /// Soll dieser Launcher umgeleitet werden? Merkt sich die Umleitung.
    fn allow(&self, client: u64, sha: &str, start: u64) -> bool {
        let now = Instant::now();
        let mut map = self.clients.lock().expect("cdn lock");
        if map.len() > 5_000 {
            map.retain(|_, c| {
                c.files.retain(|_, f| now - f.1 < REPEAT_WINDOW);
                !c.files.is_empty() || c.direct_until.is_some_and(|t| t > now)
            });
        }
        let c = map.entry(client).or_default();
        if c.direct_until.is_some_and(|t| t > now) {
            return false;
        }
        c.direct_until = None;
        c.files.retain(|_, f| now - f.1 < REPEAT_WINDOW);
        if c.files.get(sha).is_some_and(|f| start <= f.0) {
            c.files.clear();
            c.direct_until = Some(now + DIRECT_FOR);
            return false;
        }
        c.files.insert(sha.to_string(), (start, now));
        true
    }
}

/// Link in den Download-Speicher, wenn die Datei dort liegt. `None`: von hier ausliefern.
pub async fn link(
    state: &AppState,
    headers: &HeaderMap,
    ip: &ClientIp,
    sha: &str,
    size: u64,
) -> Option<String> {
    let cdn = state.cdn.as_ref()?;
    if !cdn.healthy.load(Ordering::Relaxed) {
        return None;
    }
    // Browser (CORS) und bedingte Anfragen (eigener ETag) beantwortet dieser Server selbst.
    if [header::ORIGIN, header::IF_NONE_MATCH, header::IF_RANGE]
        .iter()
        .any(|h| headers.contains_key(h))
    {
        return None;
    }
    let start = match parse_range(
        headers.get(header::RANGE).and_then(|v| v.to_str().ok()),
        size,
    ) {
        RangeResult::Full => 0,
        RangeResult::Partial(r) => r.start,
        RangeResult::Unsatisfiable => return None,
    };
    let ready: Option<(i64,)> =
        sqlx::query_as("SELECT 1 FROM cdn_files WHERE sha256 = ? AND unused_since IS NULL")
            .bind(sha)
            .fetch_optional(&state.db)
            .await
            .unwrap_or_else(|e| {
                tracing::warn!("Download-Speicher: {e}");
                None
            });
    ready?;
    let mut h = DefaultHasher::new();
    ip.to_opt_string().hash(&mut h);
    headers
        .get(header::AUTHORIZATION)
        .map(|v| v.as_bytes())
        .hash(&mut h);
    if !cdn.allow(h.finish(), sha, start) {
        return None;
    }
    match cdn.signer.link(&cdn.store, sha, LINK_VALID).await {
        Ok(l) => Some(l),
        Err(e) => {
            tracing::warn!("Download-Speicher: kein Link für {sha}: {e}");
            None
        }
    }
}

/// Hintergrund-Task: gleicht den Download-Speicher nach jeder Änderung und regelmäßig ab.
pub async fn run(state: AppState, token: CancellationToken) {
    let Some(cdn) = &state.cdn else { return };
    loop {
        let result = tokio::select! {
            _ = token.cancelled() => break,
            r = sync(&state, cdn) => r,
        };
        cdn.upload_size.store(0, Ordering::Relaxed);
        let failed = result.is_err();
        if let Err(e) = &result {
            tracing::warn!("Download-Speicher: {e}");
        }
        *cdn.error.lock().expect("cdn lock") = result.err();
        // Nach einem Fehler nicht bei jeder Änderung sofort wieder anrennen.
        tokio::select! {
            _ = token.cancelled() => break,
            _ = tokio::time::sleep(if failed { RETRY_INTERVAL } else { CHECK_INTERVAL }) => {}
            _ = cdn.wake.notified(), if !failed => {}
        }
    }
}

async fn sync(state: &AppState, cdn: &Cdn) -> Result<(), String> {
    loop {
        check(state, cdn).await?;
        let generation = state.generation();
        remove_unused(state, cdn).await?;
        if upload_missing(state, cdn, generation).await? {
            return Ok(());
        }
    }
}

fn db_err(e: sqlx::Error) -> String {
    e.to_string()
}

/// Ist der Speicher erreichbar und liegt dort, was in der Datenbank steht?
async fn check(state: &AppState, cdn: &Cdn) -> Result<(), String> {
    let due = |t: Option<Instant>, every: Duration| t.is_none_or(|t| t.elapsed() >= every);
    let (check, full) = {
        let c = cdn.checks.lock().expect("cdn lock");
        (
            due(c.last, CHECK_INTERVAL) || !cdn.healthy.load(Ordering::Relaxed),
            due(c.reconciled, RECONCILE_INTERVAL),
        )
    };
    if !check && !full {
        return Ok(());
    }
    let probe = async {
        let one: Option<(String, i64)> =
            sqlx::query_as("SELECT sha256, size FROM cdn_files ORDER BY RANDOM() LIMIT 1")
                .fetch_optional(&state.db)
                .await
                .map_err(db_err)?;
        let present = match &one {
            Some((sha, size)) if !full => {
                cdn.store.head(sha).await.map_err(|e| e.to_string())? == Some(*size as u64)
            }
            _ => false,
        };
        if !present {
            reconcile(state, cdn).await?;
            cdn.checks.lock().expect("cdn lock").reconciled = Some(Instant::now());
        }
        Ok::<(), String>(())
    };
    let res = tokio::time::timeout(Duration::from_secs(30), probe)
        .await
        .unwrap_or_else(|_| Err("keine Antwort".into()));
    cdn.healthy.store(res.is_ok(), Ordering::Relaxed);
    cdn.checks.lock().expect("cdn lock").last = Some(Instant::now());
    res.map_err(|e| format!("nicht erreichbar: {e}"))
}

/// Vergleicht Bucket und Datenbank: fehlende Dateien werden neu hochgeladen, unbekannte gelöscht.
async fn reconcile(state: &AppState, cdn: &Cdn) -> Result<(), String> {
    let objects: HashMap<String, u64> = cdn
        .store
        .list()
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|o| (o.sha256, o.size))
        .collect();
    let rows: Vec<(String, i64)> = sqlx::query_as("SELECT sha256, size FROM cdn_files")
        .fetch_all(&state.db)
        .await
        .map_err(db_err)?;
    let mut known = HashSet::new();
    for (sha, size) in rows {
        if objects.get(&sha) != Some(&(size as u64)) {
            sqlx::query("DELETE FROM cdn_files WHERE sha256 = ?")
                .bind(&sha)
                .execute(&state.db)
                .await
                .map_err(db_err)?;
        }
        known.insert(sha);
    }
    let wanted: Vec<(String,)> = sqlx::query_as(&wanted_sql())
        .fetch_all(&state.db)
        .await
        .map_err(db_err)?;
    known.extend(wanted.into_iter().map(|w| w.0));
    for sha in objects.keys().filter(|s| !known.contains(*s)) {
        cdn.store.delete(sha).await.map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Markiert, was nicht mehr zur neuesten Version gehört, und löscht es nach der Frist.
async fn remove_unused(state: &AppState, cdn: &Cdn) -> Result<(), String> {
    let now = chrono::Utc::now();
    sqlx::query(&format!(
        "UPDATE cdn_files SET unused_since = CASE WHEN sha256 IN ({}) THEN NULL \
         ELSE COALESCE(unused_since, ?) END",
        wanted_sql()
    ))
    .bind(util::fmt_time(now))
    .execute(&state.db)
    .await
    .map_err(db_err)?;
    let old: Vec<(String,)> =
        sqlx::query_as("SELECT sha256 FROM cdn_files WHERE unused_since <= ?")
            .bind(util::fmt_time(now - cdn.unused_grace))
            .fetch_all(&state.db)
            .await
            .map_err(db_err)?;
    for (sha,) in &old {
        cdn.store.delete(sha).await.map_err(|e| e.to_string())?;
        sqlx::query("DELETE FROM cdn_files WHERE sha256 = ?")
            .bind(sha)
            .execute(&state.db)
            .await
            .map_err(db_err)?;
    }
    if !old.is_empty() {
        tracing::info!("Download-Speicher: {} alte Dateien gelöscht", old.len());
    }
    Ok(())
}

/// Lädt fehlende Dateien hoch. `false`: Der Katalog hat sich geändert, neu planen.
async fn upload_missing(state: &AppState, cdn: &Cdn, generation: u64) -> Result<bool, String> {
    let missing: Vec<(String, i64)> = sqlx::query_as(&format!(
        "SELECT sha256, size FROM blobs WHERE sha256 IN ({}) \
         AND sha256 NOT IN (SELECT sha256 FROM cdn_files) ORDER BY size DESC",
        wanted_sql()
    ))
    .fetch_all(&state.db)
    .await
    .map_err(db_err)?;
    if missing.is_empty() {
        return Ok(true);
    }
    tracing::info!("Download-Speicher: {} Dateien hochladen", missing.len());
    for (sha, size) in &missing {
        if state.generation() != generation {
            return Ok(false);
        }
        let size = *size as u64;
        cdn.upload_done.store(0, Ordering::Relaxed);
        cdn.upload_size.store(size, Ordering::Relaxed);
        // Schon da, aber nicht vermerkt (z. B. nach einem Absturz)?
        let head = cdn.store.head(sha).await.map_err(|e| e.to_string())?;
        if head != Some(size) {
            let data = state
                .store
                .get_stream(sha, None)
                .await
                .map_err(|e| e.to_string())?;
            cdn.store
                .put_stream(sha, size, data, |n| {
                    cdn.upload_done.store(n, Ordering::Relaxed)
                })
                .await
                .map_err(|e| format!("Hochladen fehlgeschlagen: {e}"))?;
        }
        sqlx::query(
            "INSERT OR REPLACE INTO cdn_files (sha256, size, uploaded_at) VALUES (?, ?, ?)",
        )
        .bind(sha)
        .bind(size as i64)
        .bind(util::now())
        .execute(&state.db)
        .await
        .map_err(db_err)?;
        cdn.upload_size.store(0, Ordering::Relaxed);
    }
    tracing::info!("Download-Speicher: aktuell");
    Ok(state.generation() == generation)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CdnVersion {
    version: String,
    channel: String,
    platform: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CdnGame {
    game_id: String,
    title: String,
    enabled: bool,
    /// Was im Download-Speicher liegt bzw. liegen würde
    versions: Vec<CdnVersion>,
    bytes: i64,
    ready_bytes: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CdnStatus {
    healthy: bool,
    error: Option<String>,
    bytes: i64,
    /// Teil von `bytes`, der in Kürze gelöscht wird
    unused_bytes: i64,
    uploading: bool,
    /// Vom gerade laufenden Datei-Upload schon gelesen
    upload_bytes: u64,
    games: Vec<CdnGame>,
}

/// Stand für die Admin-UI (`None` = kein Download-Speicher eingerichtet).
pub async fn status(state: &AppState) -> AppResult<Option<CdnStatus>> {
    let Some(cdn) = &state.cdn else {
        return Ok(None);
    };
    let (bytes, unused_bytes): (i64, i64) = sqlx::query_as(
        "SELECT COALESCE(SUM(size), 0), \
         COALESCE(SUM(CASE WHEN unused_since IS NOT NULL THEN size END), 0) FROM cdn_files",
    )
    .fetch_one(&state.db)
    .await?;
    let versions: Vec<(String, String, String, String)> = sqlx::query_as(&format!(
        "SELECT game_id, version, channel, platform FROM ({RANKED}) WHERE n = 1 ORDER BY platform"
    ))
    .fetch_all(&state.db)
    .await?;
    let sizes: Vec<(String, i64, i64)> = sqlx::query_as(&format!(
        "SELECT game_id, SUM(size), SUM(ready) FROM (SELECT DISTINCT r.game_id, f.sha256, f.size, \
           CASE WHEN c.sha256 IS NULL THEN 0 ELSE f.size END AS ready \
           FROM build_files f JOIN ({RANKED}) r ON r.build_id = f.build_id \
           LEFT JOIN cdn_files c ON c.sha256 = f.sha256 WHERE r.n = 1) GROUP BY game_id"
    ))
    .fetch_all(&state.db)
    .await?;
    let games: Vec<(String, String, bool)> = sqlx::query_as(
        "SELECT id, title, cdn FROM games ORDER BY sort_order, title COLLATE NOCASE",
    )
    .fetch_all(&state.db)
    .await?;
    let upload_size = cdn.upload_size.load(Ordering::Relaxed);
    let games = games
        .into_iter()
        .map(|(game_id, title, enabled)| {
            let size = sizes.iter().find(|s| s.0 == game_id);
            CdnGame {
                versions: versions
                    .iter()
                    .filter(|v| v.0 == game_id)
                    .map(|(_, version, channel, platform)| CdnVersion {
                        version: version.clone(),
                        channel: channel.clone(),
                        platform: platform.clone(),
                    })
                    .collect(),
                bytes: size.map_or(0, |s| s.1),
                ready_bytes: size.map_or(0, |s| s.2),
                game_id,
                title,
                enabled,
            }
        })
        .collect();
    Ok(Some(CdnStatus {
        healthy: cdn.healthy.load(Ordering::Relaxed),
        error: cdn.error.lock().expect("cdn lock").clone(),
        bytes,
        unused_bytes,
        uploading: upload_size > 0,
        upload_bytes: cdn.upload_done.load(Ordering::Relaxed).min(upload_size),
        games,
    }))
}
