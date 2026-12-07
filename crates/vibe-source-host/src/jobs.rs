//! Hintergrund-Jobs: Build-Import aus Upload, URL oder GitHub-Release (Download → Prüfen → Entpacken →
//! Blob-Speicher → Datenbank) mit Fortschrittsanzeige. Releases mit `manifest.json` werden als
//! Einzeldateien importiert (siehe [`crate::release_manifest`]).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::FromRow;
use tokio::io::AsyncWriteExt;
use vibe_source_protocol::{is_valid_version, Build, FileEntry, LaunchConfig};

use crate::error::{AppError, AppResult};
use crate::media::register_blob;
use crate::model::{BuildRow, FileRow, VersionRow};
use crate::state::AppState;
use crate::util;
use crate::zipx::{self, ExtractedEntry};

/// Herkunft eines Builds.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum BuildSource {
    /// Abgeschlossener gestückelter Upload.
    #[serde(rename_all = "camelCase")]
    Upload { upload_id: String },
    /// Mehrere abgeschlossene Uploads als Einzeldateien mit ihrem Zielpfad (nichts wird entpackt).
    Uploads { files: Vec<UploadedFile> },
    /// Beliebige HTTPS-URL (ZIP oder Einzeldatei).
    Url { url: String },
    /// Release-Asset aus GitHub (`owner/name`).
    #[serde(rename_all = "camelCase")]
    Github { repo: String, asset_id: u64 },
    /// GitHub-Release mit Release-Manifest: `manifest.json` bestimmt Dateiliste und Startkonfiguration,
    /// jede Datei kommt als eigenes Release-Asset. Dateien, deren SHA-256 schon im Blob-Speicher liegt,
    /// werden nicht erneut geladen.
    #[serde(rename_all = "camelCase")]
    GithubManifest {
        repo: String,
        release_id: u64,
        manifest_asset_id: u64,
    },
}

/// Eine hochgeladene Datei und ihr Pfad im Installationsordner.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UploadedFile {
    pub upload_id: String,
    pub path: String,
}

impl BuildSource {
    /// Repo und (Manifest-)Asset-ID bei GitHub-Quellen (für `github_imports`).
    pub fn github_origin(&self) -> Option<(&str, u64)> {
        match self {
            BuildSource::Github { repo, asset_id } => Some((repo, *asset_id)),
            BuildSource::GithubManifest {
                repo,
                manifest_asset_id,
                ..
            } => Some((repo, *manifest_asset_id)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum BuildFormat {
    #[default]
    Auto,
    Zip,
    File,
}

/// Version, die beim Import angelegt wird, falls sie fehlt.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct NewVersion {
    pub title: Option<String>,
    pub changelog: Option<String>,
    pub channel: Option<String>,
    pub released_at: Option<String>,
    /// Version nach erfolgreichem Import veröffentlichen.
    #[serde(default)]
    pub publish: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildImportParams {
    pub game_id: String,
    pub version: String,
    pub platform: String,
    pub source: BuildSource,
    #[serde(default)]
    pub format: BuildFormat,
    #[serde(default)]
    pub launch: Option<LaunchConfig>,
    #[serde(default)]
    pub replace: bool,
    /// Build, auf dem der neue aufbaut: seine Dateien bleiben, die gelieferten ersetzen gleichnamige
    /// oder kommen dazu. Die Startkonfiguration wird übernommen, wenn `launch` fehlt.
    #[serde(default)]
    pub base_build_id: Option<i64>,
    /// Version anlegen (falls nicht vorhanden); ohne diesen Block muss sie existieren.
    #[serde(default)]
    pub create_version: Option<NewVersion>,
    /// GitHub-Tag (für die Doppel-Import-Sperre).
    #[serde(default)]
    pub github_tag: Option<String>,
    #[serde(default)]
    pub github_link_id: Option<String>,
}

#[derive(Debug, Clone, FromRow)]
pub struct JobRow {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub phase: Option<String>,
    pub message: Option<String>,
    pub progress: Option<f64>,
    pub bytes_done: i64,
    pub bytes_total: Option<i64>,
    pub error_code: Option<String>,
    pub error: Option<String>,
    pub result: Option<String>,
    pub game_id: Option<String>,
    pub version: Option<String>,
    pub platform: Option<String>,
    pub created_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
}

pub const JOB_COLS: &str = "id, kind, status, phase, message, progress, bytes_done, bytes_total, error_code, error, result, \
     game_id, version, platform, created_at, started_at, finished_at";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobDto {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub phase: Option<String>,
    pub message: Option<String>,
    pub progress: Option<f64>,
    pub bytes_done: i64,
    pub bytes_total: Option<i64>,
    pub error: Option<Value>,
    pub result: Option<Value>,
    pub game_id: Option<String>,
    pub version: Option<String>,
    pub platform: Option<String>,
    pub created_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
}

impl From<JobRow> for JobDto {
    fn from(r: JobRow) -> Self {
        JobDto {
            error: r.error.map(|m| json!({ "code": r.error_code.unwrap_or_else(|| "internal".into()), "message": m })),
            result: r.result.and_then(|s| serde_json::from_str(&s).ok()),
            id: r.id,
            kind: r.kind,
            status: r.status,
            phase: r.phase,
            message: r.message,
            progress: r.progress,
            bytes_done: r.bytes_done,
            bytes_total: r.bytes_total,
            game_id: r.game_id,
            version: r.version,
            platform: r.platform,
            created_at: r.created_at,
            started_at: r.started_at,
            finished_at: r.finished_at,
        }
    }
}

pub async fn get_job(state: &AppState, id: &str) -> AppResult<JobDto> {
    let row: Option<JobRow> = sqlx::query_as(&format!("SELECT {JOB_COLS} FROM jobs WHERE id = ?"))
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    row.map(Into::into)
        .ok_or_else(|| AppError::not_found("Job nicht gefunden"))
}

/// Markiert beim Start liegengebliebene Jobs als fehlgeschlagen.
pub async fn recover_jobs(state: &AppState) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE jobs SET status = 'failed', error_code = 'interrupted', error = 'Server wurde neu gestartet', finished_at = ? \
         WHERE status IN ('queued', 'running')",
    )
    .bind(util::now())
    .execute(&state.db)
    .await?;
    Ok(())
}

/// Ist für dieses Spiel/Version/Plattform bereits ein Import unterwegs?
pub async fn import_in_progress(
    state: &AppState,
    game_id: &str,
    version: &str,
    platform: &str,
) -> AppResult<bool> {
    let row: Option<(String,)> = sqlx::query_as(
        "SELECT id FROM jobs WHERE kind = 'build_import' AND status IN ('queued','running') AND game_id = ? AND version = ? AND platform = ?",
    )
    .bind(game_id)
    .bind(version)
    .bind(platform)
    .fetch_optional(&state.db)
    .await?;
    Ok(row.is_some())
}

/// Legt einen Build-Import-Job an und startet ihn im Hintergrund.
pub async fn enqueue_build_import(
    state: &AppState,
    params: BuildImportParams,
    created_by: Option<&str>,
) -> AppResult<JobDto> {
    validate_params(state, &params).await?;
    if import_in_progress(state, &params.game_id, &params.version, &params.platform).await? {
        return Err(AppError::conflict(
            "Für diese Version und Plattform läuft bereits ein Import",
        ));
    }
    let id = util::new_id();
    sqlx::query(
        "INSERT INTO jobs (id, kind, status, phase, message, params, game_id, version, platform, created_by, created_at) \
         VALUES (?, 'build_import', 'queued', 'queued', 'Wartet …', ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(serde_json::to_string(&params)?)
    .bind(&params.game_id)
    .bind(&params.version)
    .bind(&params.platform)
    .bind(created_by)
    .bind(util::now())
    .execute(&state.db)
    .await?;
    let st = state.clone();
    let job_id = id.clone();
    tokio::spawn(async move { run_job(st, job_id, params).await });
    get_job(state, &id).await
}

async fn validate_params(state: &AppState, p: &BuildImportParams) -> AppResult<()> {
    if !vibe_source_protocol::platform::is_known_platform(&p.platform) {
        return Err(AppError::validation(format!(
            "Unbekannte Plattform `{}`",
            p.platform
        )));
    }
    if !is_valid_version(&p.version) {
        return Err(AppError::validation(
            "Ungültige Versionskennung (erlaubt: A-Z a-z 0-9 . _ + -, max. 64 Zeichen)",
        ));
    }
    let game: Option<(String,)> = sqlx::query_as("SELECT id FROM games WHERE id = ?")
        .bind(&p.game_id)
        .fetch_optional(&state.db)
        .await?;
    if game.is_none() {
        return Err(AppError::not_found("Spiel nicht gefunden"));
    }
    let version: Option<(i64,)> =
        sqlx::query_as("SELECT id FROM versions WHERE game_id = ? AND version = ?")
            .bind(&p.game_id)
            .bind(&p.version)
            .fetch_optional(&state.db)
            .await?;
    match version {
        None if p.create_version.is_none() => {
            return Err(AppError::not_found("Version nicht gefunden"))
        }
        Some((vid,)) if !p.replace => {
            let b: Option<(i64,)> =
                sqlx::query_as("SELECT id FROM builds WHERE version_id = ? AND platform = ?")
                    .bind(vid)
                    .bind(&p.platform)
                    .fetch_optional(&state.db)
                    .await?;
            if b.is_some() {
                return Err(AppError::conflict(
                    "Für diese Plattform gibt es bereits einen Build (Option „ersetzen“ wählen)",
                ));
            }
        }
        _ => {}
    }
    if let Some(base) = p.base_build_id {
        if matches!(p.source, BuildSource::GithubManifest { .. }) {
            return Err(AppError::validation(
                "Ein Release-Manifest beschreibt immer den ganzen Build – `baseBuildId` geht hier nicht",
            ));
        }
        let row: Option<(String, String)> = sqlx::query_as(
            "SELECT v.game_id, b.platform FROM builds b JOIN versions v ON v.id = b.version_id WHERE b.id = ?",
        )
        .bind(base)
        .fetch_optional(&state.db)
        .await?;
        match row {
            Some((game, platform)) if game == p.game_id && platform == p.platform => {}
            Some(_) => {
                return Err(AppError::validation(
                    "Der Ausgangs-Build gehört zu einem anderen Spiel oder einer anderen Plattform",
                ))
            }
            None => return Err(AppError::not_found("Ausgangs-Build nicht gefunden")),
        }
    }
    match &p.source {
        BuildSource::Upload { upload_id } => check_build_upload(state, upload_id).await?,
        BuildSource::Uploads { files } => {
            if files.is_empty() {
                return Err(AppError::validation("Keine Dateien angegeben"));
            }
            let max = state.config.zip_limits.max_entries;
            if files.len() > max {
                return Err(AppError::validation(format!(
                    "Zu viele Dateien ({} > {max})",
                    files.len()
                )));
            }
            let mut paths = HashSet::new();
            let mut ids = HashSet::new();
            for f in files {
                if let Err(e) = vibe_source_protocol::safe_relative_path(&f.path) {
                    return Err(AppError::validation(format!("Pfad `{}`: {e}", f.path)));
                }
                if !paths.insert(f.path.to_lowercase()) || !ids.insert(&f.upload_id) {
                    return Err(AppError::validation(format!(
                        "`{}` kommt doppelt vor",
                        f.path
                    )));
                }
                check_build_upload(state, &f.upload_id).await?;
            }
        }
        BuildSource::Url { url } => {
            let u = url::Url::parse(url).map_err(|_| AppError::validation("Ungültige URL"))?;
            let ok =
                u.scheme() == "https" || (u.scheme() == "http" && state.config.allow_insecure_urls);
            if !ok {
                return Err(AppError::validation("Nur HTTPS-URLs sind erlaubt"));
            }
        }
        BuildSource::Github { repo, .. } | BuildSource::GithubManifest { repo, .. } => {
            crate::github::validate_repo(repo)?;
        }
    }
    if let Some(l) = &p.launch {
        if let Err(e) = vibe_source_protocol::safe_relative_path(&l.executable) {
            return Err(AppError::validation(format!("Startdatei: {e}")));
        }
    }
    Ok(())
}

/// Der Upload muss fertig und für einen Build gedacht sein.
async fn check_build_upload(state: &AppState, upload_id: &str) -> AppResult<()> {
    let row: Option<(String, String)> =
        sqlx::query_as("SELECT kind, status FROM uploads WHERE id = ?")
            .bind(upload_id)
            .fetch_optional(&state.db)
            .await?;
    match row {
        None => Err(AppError::not_found("Upload nicht gefunden")),
        Some((kind, status)) if kind != "build" || status != "complete" => Err(AppError::conflict(
            "Upload ist nicht abgeschlossen oder kein Build-Upload",
        )),
        _ => Ok(()),
    }
}

/// Fortschrittsmeldungen (gedrosselt) in die Datenbank schreiben.
#[derive(Clone)]
pub struct Progress {
    state: AppState,
    job_id: String,
    last: Arc<Mutex<Instant>>,
    handle: tokio::runtime::Handle,
}

impl Progress {
    fn new(state: &AppState, job_id: &str) -> Self {
        Self {
            state: state.clone(),
            job_id: job_id.to_string(),
            last: Arc::new(Mutex::new(Instant::now() - Duration::from_secs(10))),
            handle: tokio::runtime::Handle::current(),
        }
    }

    /// Meldet Fortschritt; schreibt höchstens alle 400 ms (außer `force`).
    pub fn report(&self, phase: &str, message: &str, done: u64, total: Option<u64>, force: bool) {
        {
            let mut last = self.last.lock().expect("progress lock");
            if !force && last.elapsed() < Duration::from_millis(400) {
                return;
            }
            *last = Instant::now();
        }
        let progress = total
            .filter(|t| *t > 0)
            .map(|t| (done as f64 / t as f64).min(1.0));
        let db = self.state.db.clone();
        let (id, phase, message) = (self.job_id.clone(), phase.to_string(), message.to_string());
        self.handle.spawn(async move {
            let _ = sqlx::query(
                "UPDATE jobs SET phase = ?, message = ?, progress = ?, bytes_done = ?, bytes_total = ? WHERE id = ? AND status = 'running'",
            )
            .bind(phase)
            .bind(message)
            .bind(progress)
            .bind(done as i64)
            .bind(total.map(|t| t as i64))
            .bind(id)
            .execute(&db)
            .await;
        });
    }
}

async fn run_job(state: AppState, job_id: String, params: BuildImportParams) {
    let _permit = match state.job_slots.acquire().await {
        Ok(p) => p,
        Err(_) => return,
    };
    let _ = sqlx::query(
        "UPDATE jobs SET status = 'running', started_at = ?, message = 'Startet …' WHERE id = ?",
    )
    .bind(util::now())
    .bind(&job_id)
    .execute(&state.db)
    .await;
    let work = state.tmp_dir().join("jobs").join(&job_id);
    let progress = Progress::new(&state, &job_id);
    let res = run_build_import(&state, &job_id, &params, &work, &progress).await;
    let _ = tokio::fs::remove_dir_all(&work).await;
    // kleine Pause, damit gedrosselte Fortschritts-Updates vor dem Abschluss landen
    tokio::time::sleep(Duration::from_millis(50)).await;
    match res {
        Ok(result) => {
            let _ = sqlx::query(
                "UPDATE jobs SET status = 'succeeded', phase = 'done', message = 'Fertig', progress = 1.0, result = ?, finished_at = ? WHERE id = ?",
            )
            .bind(result.to_string())
            .bind(util::now())
            .bind(&job_id)
            .execute(&state.db)
            .await;
            tracing::info!(job = %job_id, game = %params.game_id, version = %params.version, "Build importiert");
        }
        Err(e) => {
            tracing::warn!(job = %job_id, "Build-Import fehlgeschlagen: {e}");
            let _ = sqlx::query(
                "UPDATE jobs SET status = 'failed', error_code = ?, error = ?, message = 'Fehlgeschlagen', finished_at = ? WHERE id = ?",
            )
            .bind(&e.code)
            .bind(&e.message)
            .bind(util::now())
            .bind(&job_id)
            .execute(&state.db)
            .await;
            if let Some(link) = &params.github_link_id {
                let _ = sqlx::query("UPDATE github_links SET last_error = ? WHERE id = ?")
                    .bind(format!("Import {}: {}", params.version, e.message))
                    .bind(link)
                    .execute(&state.db)
                    .await;
            }
        }
    }
    state.invalidate_catalog();
}

/// Lädt eine HTTP-Antwort streamend in eine Datei, berechnet dabei SHA-256 und prüft das Größenlimit.
pub(crate) async fn download_response(
    resp: reqwest::Response,
    dest: &Path,
    max_bytes: u64,
    progress: &Progress,
    label: &str,
) -> AppResult<(u64, String)> {
    let total = resp.content_length();
    let message = format!("{label} wird heruntergeladen …");
    download_with(resp, dest, max_bytes, |done| {
        progress.report("download", &message, done, total, false)
    })
    .await
}

/// Wie [`download_response`], meldet den Fortschritt (geladene Bytes dieser Datei) aber an `on_progress`.
pub(crate) async fn download_with(
    resp: reqwest::Response,
    dest: &Path,
    max_bytes: u64,
    mut on_progress: impl FnMut(u64),
) -> AppResult<(u64, String)> {
    let total = resp.content_length();
    if let Some(t) = total {
        if t > max_bytes {
            return Err(AppError::too_large(format!(
                "Datei ist größer als das Limit von {} MB",
                max_bytes >> 20
            )));
        }
    }
    let mut file = tokio::fs::File::create(dest).await?;
    let mut hasher = Sha256::new();
    let mut done: u64 = 0;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| {
            AppError::upstream("upstream_error", format!("Download abgebrochen: {e}"))
        })?;
        done += chunk.len() as u64;
        if done > max_bytes {
            return Err(AppError::too_large(format!(
                "Datei ist größer als das Limit von {} MB",
                max_bytes >> 20
            )));
        }
        hasher.update(&chunk);
        file.write_all(&chunk).await?;
        on_progress(done);
    }
    file.flush().await?;
    file.sync_all().await?;
    if let Some(t) = total {
        if t != done {
            return Err(AppError::upstream(
                "upstream_error",
                "Download unvollständig",
            ));
        }
    }
    Ok((done, hex::encode(hasher.finalize())))
}

fn filename_from_response(resp: &reqwest::Response) -> Option<String> {
    let cd = resp
        .headers()
        .get(reqwest::header::CONTENT_DISPOSITION)?
        .to_str()
        .ok()?;
    let part = cd
        .split(';')
        .map(str::trim)
        .find_map(|p| p.strip_prefix("filename="))?;
    Some(part.trim_matches('"').to_string()).filter(|s| !s.is_empty())
}

fn filename_from_url(u: &url::Url) -> Option<String> {
    let seg = u.path_segments()?.next_back()?.to_string();
    let decoded = percent_encoding::percent_decode_str(&seg)
        .decode_utf8()
        .ok()?
        .to_string();
    (!decoded.is_empty()).then_some(decoded)
}

struct Obtained {
    path: PathBuf,
    filename: String,
    origin: String,
    consumed_uploads: Vec<String>,
}

async fn obtain_file(
    state: &AppState,
    p: &BuildImportParams,
    work: &Path,
    progress: &Progress,
) -> AppResult<Obtained> {
    let max = state.config.max_upload_bytes;
    match &p.source {
        BuildSource::Upload { upload_id } => {
            let row: Option<(String, String)> =
                sqlx::query_as("SELECT filename, status FROM uploads WHERE id = ?")
                    .bind(upload_id)
                    .fetch_optional(&state.db)
                    .await?;
            let Some((filename, status)) = row else {
                return Err(AppError::not_found("Upload nicht gefunden"));
            };
            if status != "complete" {
                return Err(AppError::conflict("Upload ist nicht abgeschlossen"));
            }
            let path = crate::admin::uploads::upload_path(state, upload_id);
            if !path.exists() {
                return Err(AppError::not_found("Upload-Datei fehlt"));
            }
            Ok(Obtained {
                path,
                origin: format!("upload:{filename}"),
                filename,
                consumed_uploads: vec![upload_id.clone()],
            })
        }
        BuildSource::Url { url } => {
            progress.report("download", "Verbinde …", 0, None, true);
            let resp = state.http.get(url).send().await.map_err(|e| {
                AppError::upstream("upstream_error", format!("URL nicht erreichbar: {e}"))
            })?;
            if !resp.status().is_success() {
                return Err(AppError::upstream(
                    "upstream_error",
                    format!("URL antwortet mit HTTP {}", resp.status().as_u16()),
                ));
            }
            let filename = filename_from_response(&resp)
                .or_else(|| filename_from_url(resp.url()))
                .unwrap_or_else(|| "download.bin".into());
            let path = work.join("download");
            download_response(resp, &path, max, progress, &filename).await?;
            Ok(Obtained {
                path,
                filename,
                origin: format!("url:{url}"),
                consumed_uploads: vec![],
            })
        }
        BuildSource::Github { repo, asset_id } => {
            progress.report("download", "Frage GitHub ab …", 0, None, true);
            let asset = state.github.asset(repo, *asset_id).await?;
            if asset.size > max {
                return Err(AppError::too_large(format!(
                    "Asset ist größer als das Limit von {} MB",
                    max >> 20
                )));
            }
            let resp = state.github.open_asset_download(repo, *asset_id).await?;
            let path = work.join("download");
            let (size, sha) = download_response(resp, &path, max, progress, &asset.name).await?;
            progress.report("verify", "Prüfe Prüfsumme …", size, Some(size), true);
            if let Some(d) = asset.digest.as_deref() {
                if let Some(expected) = d.strip_prefix("sha256:") {
                    if !expected.eq_ignore_ascii_case(&sha) {
                        return Err(AppError::new(
                            axum::http::StatusCode::BAD_GATEWAY,
                            "digest_mismatch",
                            format!("SHA-256 stimmt nicht mit GitHub überein (erwartet {expected}, erhalten {sha})"),
                        ));
                    }
                }
            }
            if size != asset.size {
                return Err(AppError::upstream(
                    "github_error",
                    "Größe stimmt nicht mit GitHub überein",
                ));
            }
            let tag = p.github_tag.as_deref().unwrap_or("?");
            Ok(Obtained {
                path,
                origin: format!("github:{repo}@{tag}/{}", asset.name),
                filename: asset.name,
                consumed_uploads: vec![],
            })
        }
        BuildSource::Uploads { .. } | BuildSource::GithubManifest { .. } => Err(
            AppError::internal("Diese Quelle läuft nicht über obtain_file"),
        ),
    }
}

async fn hash_file(path: &Path) -> AppResult<(u64, String)> {
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || -> std::io::Result<(u64, String)> {
        use std::io::Read;
        let mut f = std::fs::File::open(&path)?;
        let mut h = Sha256::new();
        let mut buf = vec![0u8; 1 << 20];
        let mut total = 0u64;
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            total += n as u64;
            h.update(&buf[..n]);
        }
        Ok((total, hex::encode(h.finalize())))
    })
    .await
    .map_err(AppError::internal)?
    .map_err(Into::into)
}

/// Legt eine hochgeladene Datei im Blob-Speicher ab. Die Upload-Datei selbst bleibt liegen, solange der
/// Import noch scheitern könnte.
async fn store_upload(state: &AppState, src: &Path, work: &Path) -> AppResult<(u64, String)> {
    let (size, sha) = hash_file(src).await?;
    let copy = work.join("single");
    tokio::fs::copy(src, &copy).await?;
    state
        .store
        .put_file(&sha, &copy, size)
        .await
        .map_err(AppError::internal)?;
    register_blob(state, &sha, size).await?;
    Ok((size, sha))
}

/// Speichert mehrere Uploads als Einzeldateien.
async fn store_uploads(
    state: &AppState,
    files: &[UploadedFile],
    platform: &str,
    work: &Path,
    progress: &Progress,
) -> AppResult<Vec<ExtractedEntry>> {
    let mut entries = Vec::with_capacity(files.len());
    let mut total: u64 = 0;
    for (i, f) in files.iter().enumerate() {
        progress.report(
            "store",
            &format!("Speichere Datei {} von {} …", i + 1, files.len()),
            i as u64,
            Some(files.len() as u64),
            false,
        );
        let src = crate::admin::uploads::upload_path(state, &f.upload_id);
        if !src.exists() {
            return Err(AppError::not_found(format!(
                "Upload-Datei für `{}` fehlt",
                f.path
            )));
        }
        total += tokio::fs::metadata(&src).await?.len();
        if total > state.config.zip_limits.max_total_bytes {
            return Err(AppError::too_large(format!(
                "Die Dateien sind zusammen größer als das Limit von {} MB",
                state.config.zip_limits.max_total_bytes >> 20
            )));
        }
        let (size, sha256) = store_upload(state, &src, work).await?;
        entries.push(ExtractedEntry {
            executable: !platform.starts_with("windows-") && zipx::looks_executable(&f.path),
            path: f.path.clone(),
            size,
            sha256,
        });
    }
    Ok(entries)
}

/// Legt `new` über die Dateien des Ausgangs-Builds. Pfade werden ohne Groß-/Kleinschreibung verglichen;
/// bei Treffern bleiben Schreibweise und Ausführbar-Bit des Originals.
fn overlay(base: Vec<ExtractedEntry>, new: Vec<ExtractedEntry>) -> Vec<ExtractedEntry> {
    let mut out = base;
    let index: HashMap<String, usize> = out
        .iter()
        .enumerate()
        .map(|(i, e)| (e.path.to_lowercase(), i))
        .collect();
    for e in new {
        match index.get(&e.path.to_lowercase()) {
            Some(&i) => {
                out[i].size = e.size;
                out[i].sha256 = e.sha256;
                out[i].executable |= e.executable;
            }
            None => out.push(e),
        }
    }
    out
}

/// Startkonfiguration des neuesten Builds dieser Plattform – ein hochgeladenes Update behält sie, wenn
/// es die Startdatei noch gibt.
async fn previous_launch(
    state: &AppState,
    game_id: &str,
    platform: &str,
) -> AppResult<Option<LaunchConfig>> {
    let id: Option<(i64,)> = sqlx::query_as(
        "SELECT b.id FROM builds b JOIN versions v ON v.id = b.version_id WHERE v.game_id = ? AND b.platform = ? \
         ORDER BY COALESCE(v.released_at, v.created_at) DESC, b.id DESC LIMIT 1",
    )
    .bind(game_id)
    .bind(platform)
    .fetch_optional(&state.db)
    .await?;
    Ok(match id {
        Some((id,)) => Some(load_base(state, id).await?.1),
        None => None,
    })
}

async fn load_base(
    state: &AppState,
    build_id: i64,
) -> AppResult<(Vec<ExtractedEntry>, LaunchConfig)> {
    let row: BuildRow = sqlx::query_as(&format!(
        "SELECT {} FROM builds WHERE id = ?",
        crate::model::BUILD_COLS
    ))
    .bind(build_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::not_found("Ausgangs-Build nicht gefunden"))?;
    let files: Vec<FileRow> = sqlx::query_as(
        "SELECT build_id, path, size, sha256, executable FROM build_files WHERE build_id = ?",
    )
    .bind(build_id)
    .fetch_all(&state.db)
    .await?;
    let entries = files
        .into_iter()
        .map(|f| ExtractedEntry {
            path: f.path,
            size: f.size as u64,
            sha256: f.sha256,
            executable: f.executable,
        })
        .collect();
    Ok((entries, row.launch()))
}

async fn run_build_import(
    state: &AppState,
    job_id: &str,
    p: &BuildImportParams,
    work: &Path,
    progress: &Progress,
) -> AppResult<Value> {
    tokio::fs::create_dir_all(work).await?;
    if let BuildSource::GithubManifest {
        repo,
        release_id,
        manifest_asset_id,
    } = &p.source
    {
        let imported = crate::release_manifest::import_build(
            state,
            p,
            repo,
            *release_id,
            *manifest_asset_id,
            work,
            progress,
        )
        .await?;
        let build = &imported.build;
        progress.report(
            "store",
            "Speichere in der Datenbank …",
            build.size,
            Some(build.size),
            true,
        );
        let (build_id, version_id) = save_build(state, p, build, &imported.origin).await?;
        tracing::debug!(
            job = job_id,
            files = build.files.len(),
            downloaded = imported.downloaded_files,
            "Build aus Release-Manifest gespeichert"
        );
        return Ok(json!({
            "buildId": build_id,
            "versionId": version_id,
            "version": p.version,
            "platform": p.platform,
            "fileCount": build.files.len(),
            "size": build.size,
            "launchSuggested": false,
            "executable": build.launch.executable,
            "downloadedFiles": imported.downloaded_files,
            "downloadedBytes": imported.downloaded_bytes,
            "reusedFiles": imported.reused_files,
        }));
    }
    let base = match p.base_build_id {
        Some(id) => Some(load_base(state, id).await?),
        None => None,
    };
    let (obtained, uploaded) = match &p.source {
        BuildSource::Uploads { files } => {
            let entries = store_uploads(state, files, &p.platform, work, progress).await?;
            let filename = files[0].path.clone();
            let origin = match files.len() {
                1 => format!("upload:{filename}"),
                n => format!("upload:{n} Dateien"),
            };
            let obtained = Obtained {
                path: PathBuf::new(),
                filename,
                origin,
                consumed_uploads: files.iter().map(|f| f.upload_id.clone()).collect(),
            };
            (obtained, Some(entries))
        }
        _ => (obtain_file(state, p, work, progress).await?, None),
    };
    let is_zip = match p.format {
        _ if uploaded.is_some() => false,
        BuildFormat::Zip => true,
        BuildFormat::File => false,
        BuildFormat::Auto => zipx::looks_like_zip(&obtained.path),
    };

    let mut entries: Vec<ExtractedEntry> = if let Some(entries) = uploaded {
        entries
    } else if is_zip {
        progress.report("extract", "Entpacke …", 0, None, true);
        let st = state.clone();
        let archive = obtained.path.clone();
        let extract_dir = work.join("extract");
        let limits = state.config.zip_limits.clone();
        let pr = progress.clone();
        let handle = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            zipx::extract_zip(
                &archive,
                &extract_dir,
                &limits,
                |sha, tmp, size| {
                    handle.block_on(async {
                        st.store.put_file(sha, tmp, size).await?;
                        register_blob(&st, sha, size)
                            .await
                            .map_err(|e| e.to_string())
                    })
                },
                |done, total| {
                    pr.report(
                        "extract",
                        "Entpacke und speichere Dateien …",
                        done,
                        Some(total),
                        false,
                    )
                },
            )
        })
        .await
        .map_err(AppError::internal)?
        .map_err(|e| AppError::validation(e.0))?
    } else {
        progress.report("store", "Speichere Datei …", 0, None, true);
        let (size, sha) = store_upload(state, &obtained.path, work).await?;
        vec![ExtractedEntry {
            path: zipx::sanitize_filename(&obtained.filename),
            size,
            sha256: sha,
            executable: !p.platform.starts_with("windows-"),
        }]
    };
    let mut base_launch = None;
    match base {
        Some((files, launch)) => {
            // Bei Teil-Updates kann ein einzelner Ordner Teil des Spiels sein (`data/…`)
            if is_zip {
                zipx::strip_to_match(&mut entries, &files);
            }
            entries = overlay(files, entries);
            base_launch = Some(launch);
        }
        None if is_zip => {
            zipx::strip_common_root(&mut entries);
        }
        None => {}
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));

    let archive_stem = obtained
        .filename
        .rsplit_once('.')
        .map(|(s, _)| s)
        .unwrap_or(&obtained.filename)
        .to_string();
    let archive_hint = archive_stem
        .split(['-', '_', ' '])
        .next()
        .unwrap_or("")
        .to_string();
    let title: Option<(String,)> = sqlx::query_as("SELECT title FROM games WHERE id = ?")
        .bind(&p.game_id)
        .fetch_optional(&state.db)
        .await?;
    let title = title.map(|t| t.0).unwrap_or_default();
    let suggested = zipx::suggest_launch(
        &p.platform,
        &entries,
        &[&p.game_id, &title, &archive_stem, &archive_hint],
    );
    let mut given = p.launch.clone().or(base_launch);
    if given.is_none() && p.create_version.is_some() && !obtained.consumed_uploads.is_empty() {
        given = previous_launch(state, &p.game_id, &p.platform)
            .await?
            .filter(|l| entries.iter().any(|e| e.path == l.executable));
    }
    let launch_suggested = given.is_none() && suggested.is_some();
    let launch = match given {
        Some(l) => l,
        None => LaunchConfig {
            executable: suggested.clone().unwrap_or_else(|| entries[0].path.clone()),
            ..Default::default()
        },
    };
    let files: Vec<FileEntry> = entries
        .iter()
        .map(|e| FileEntry {
            path: e.path.clone(),
            size: e.size,
            sha256: e.sha256.clone(),
            url: None,
            executable: e.executable,
        })
        .collect();
    let total: u64 = files.iter().map(|f| f.size).sum();
    let build = Build {
        platform: p.platform.clone(),
        size: total,
        files,
        archive: None,
        launch,
    };
    build
        .validate()
        .map_err(|e| AppError::validation(format!("Build ungültig: {e}")))?;

    progress.report(
        "store",
        "Speichere in der Datenbank …",
        total,
        Some(total),
        true,
    );
    let (build_id, version_id) = save_build(state, p, &build, &obtained.origin).await?;

    for upload_id in &obtained.consumed_uploads {
        crate::admin::uploads::delete_upload(state, upload_id).await;
    }
    tracing::debug!(job = job_id, files = build.files.len(), "Build gespeichert");
    Ok(json!({
        "buildId": build_id,
        "versionId": version_id,
        "version": p.version,
        "platform": p.platform,
        "fileCount": build.files.len(),
        "size": total,
        "launchSuggested": launch_suggested,
        "executable": build.launch.executable,
    }))
}

/// Schreibt Version (falls nötig), Build und Dateiliste in einer Transaktion.
async fn save_build(
    state: &AppState,
    p: &BuildImportParams,
    build: &Build,
    origin: &str,
) -> AppResult<(i64, i64)> {
    let now = util::now();
    let mut tx = state.db.begin_with("BEGIN IMMEDIATE").await?;
    let existing: Option<VersionRow> = sqlx::query_as(&format!(
        "SELECT {} FROM versions WHERE game_id = ? AND version = ?",
        crate::model::VERSION_COLS
    ))
    .bind(&p.game_id)
    .bind(&p.version)
    .fetch_optional(&mut *tx)
    .await?;
    let version_id = match existing {
        Some(v) => {
            if p.create_version.as_ref().is_some_and(|c| c.publish) && !v.published {
                sqlx::query("UPDATE versions SET published = 1, updated_at = ? WHERE id = ?")
                    .bind(&now)
                    .bind(v.id)
                    .execute(&mut *tx)
                    .await?;
            }
            v.id
        }
        None => {
            let nv = p
                .create_version
                .clone()
                .ok_or_else(|| AppError::not_found("Version nicht gefunden"))?;
            let channel = nv
                .channel
                .filter(|c| !c.trim().is_empty())
                .unwrap_or_else(|| "stable".into());
            let released_at = nv
                .released_at
                .as_deref()
                .and_then(util::parse_time)
                .map(util::fmt_time);
            let origin_v = p
                .github_tag
                .as_ref()
                .map(|t| match p.source.github_origin() {
                    Some((repo, _)) => format!("github:{repo}@{t}"),
                    None => t.clone(),
                });
            let r = sqlx::query(
                "INSERT INTO versions (game_id, version, title, channel, changelog, released_at, published, origin, created_at, updated_at) \
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&p.game_id)
            .bind(&p.version)
            .bind(nv.title.filter(|t| !t.trim().is_empty()))
            .bind(channel)
            .bind(nv.changelog.filter(|t| !t.trim().is_empty()))
            .bind(released_at)
            .bind(nv.publish)
            .bind(origin_v)
            .bind(&now)
            .bind(&now)
            .execute(&mut *tx)
            .await?;
            r.last_insert_rowid()
        }
    };
    if p.replace {
        sqlx::query("DELETE FROM builds WHERE version_id = ? AND platform = ?")
            .bind(version_id)
            .bind(&p.platform)
            .execute(&mut *tx)
            .await?;
    }
    let r = sqlx::query(
        "INSERT INTO builds (version_id, platform, size, launch_executable, launch_args, launch_working_dir, launch_env, origin, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(version_id)
    .bind(&build.platform)
    .bind(build.size as i64)
    .bind(&build.launch.executable)
    .bind(serde_json::to_string(&build.launch.args)?)
    .bind(&build.launch.working_dir)
    .bind(serde_json::to_string(&build.launch.env)?)
    .bind(origin)
    .bind(&now)
    .execute(&mut *tx)
    .await
    .map_err(|e| match AppError::from(e) {
        e if e.code == "conflict" => AppError::conflict("Für diese Plattform gibt es bereits einen Build"),
        e => e,
    })?;
    let build_id = r.last_insert_rowid();
    for f in &build.files {
        sqlx::query("INSERT INTO build_files (build_id, path, size, sha256, executable) VALUES (?, ?, ?, ?, ?)")
            .bind(build_id)
            .bind(&f.path)
            .bind(f.size as i64)
            .bind(&f.sha256)
            .bind(f.executable)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("UPDATE versions SET updated_at = ? WHERE id = ?")
        .bind(&now)
        .bind(version_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE games SET updated_at = ? WHERE id = ?")
        .bind(&now)
        .bind(&p.game_id)
        .execute(&mut *tx)
        .await?;
    if let (Some(tag), Some((repo, asset_id))) = (&p.github_tag, p.source.github_origin()) {
        sqlx::query(
            "INSERT OR REPLACE INTO github_imports (game_id, repo, tag, platform, asset_id, version, imported_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&p.game_id)
        .bind(repo.to_lowercase())
        .bind(tag)
        .bind(&p.platform)
        .bind(asset_id as i64)
        .bind(&p.version)
        .bind(&now)
        .execute(&mut *tx)
        .await?;
        if let Some(link) = &p.github_link_id {
            sqlx::query(
                "UPDATE github_links SET last_imported_tag = ?, last_error = NULL WHERE id = ?",
            )
            .bind(tag)
            .bind(link)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    Ok((build_id, version_id))
}
