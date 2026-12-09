//! Lokaler Test-Server für die Engine-Tests: statische Dateien mit Range-Support, optional gedrosselt,
//! mit Fehlerinjektion (falsche Inhalte) und einer Mini-Konto-API (Login/Refresh mit Rotation).

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::Response;
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use vibe_games_launcher_lib::config::DataDirs;
use vibe_games_launcher_lib::core::Core;
use vibe_games_launcher_lib::events::RecordingSink;
use vibe_games_launcher_lib::install::queue::{Job, JobState};
use vibe_games_launcher_lib::secrets::MemoryStore;

pub fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

#[derive(Debug, Clone)]
pub struct Logged {
    pub method: String,
    pub path: String,
    pub range: Option<String>,
    pub auth: Option<String>,
    pub if_none_match: Option<String>,
    pub status: u16,
}

#[derive(Default)]
pub struct ServerState {
    pub files: Mutex<HashMap<String, Vec<u8>>>,
    /// Persönliche Varianten (Pfad → Inhalt) für Anfragen mit gültigem Bearer, z. B. `source.json` mit
    /// Early-Access-Spielen. Ohne (gültigen) Bearer gilt `files` – nie 401.
    pub personal: Mutex<HashMap<String, Vec<u8>>>,
    pub log: Mutex<Vec<Logged>>,
    /// Pfad → wie oft noch absichtlich falscher Inhalt ausgeliefert wird.
    pub corrupt: Mutex<HashMap<String, usize>>,
    /// (Chunkgröße, Pause) – langsame Auslieferung für Pause-Tests.
    pub throttle: Mutex<Option<(usize, Duration)>>,
    /// Pfad-Präfixe, die einen gültigen Bearer verlangen.
    pub protected: Mutex<Vec<String>>,
    /// Gültige Zugangsschlüssel (`auth.mode = key`).
    pub keys: Mutex<HashSet<String>>,
    pub access: Mutex<HashSet<String>>,
    pub refresh: Mutex<HashSet<String>>,
    pub refresh_calls: AtomicU64,
    pub counter: AtomicU64,
}

pub struct TestServer {
    pub addr: SocketAddr,
    pub state: Arc<ServerState>,
    handle: tokio::task::JoinHandle<()>,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

impl TestServer {
    pub async fn start() -> TestServer {
        let state = Arc::new(ServerState::default());
        let app = axum::Router::new()
            .fallback(handle)
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        TestServer {
            addr,
            state,
            handle,
        }
    }

    pub fn base(&self) -> String {
        format!("http://127.0.0.1:{}/", self.addr.port())
    }

    pub fn put(&self, path: &str, body: impl Into<Vec<u8>>) {
        self.state
            .files
            .lock()
            .insert(path.trim_start_matches('/').to_string(), body.into());
    }

    pub fn put_json(&self, path: &str, v: &serde_json::Value) {
        self.put(path, serde_json::to_vec(v).unwrap());
    }

    /// Persönliche Variante von `path` für angemeldete Anfragen.
    pub fn put_personal_json(&self, path: &str, v: &serde_json::Value) {
        self.state.personal.lock().insert(
            path.trim_start_matches('/').to_string(),
            serde_json::to_vec(v).unwrap(),
        );
    }

    /// Legt einen Blob unter `files/<sha>` ab und gibt die SHA zurück.
    pub fn put_blob(&self, content: &[u8]) -> String {
        let s = sha(content);
        self.put(&format!("files/{s}"), content.to_vec());
        s
    }

    pub fn requests(&self, prefix: &str) -> Vec<Logged> {
        self.state
            .log
            .lock()
            .iter()
            .filter(|l| l.path.starts_with(prefix))
            .cloned()
            .collect()
    }

    pub fn clear_log(&self) {
        self.state.log.lock().clear();
    }

    pub fn expire_access_tokens(&self) {
        self.state.access.lock().clear();
    }
}

fn token_response(state: &ServerState) -> serde_json::Value {
    let n = state.counter.fetch_add(1, Ordering::SeqCst);
    let access = format!("access-{n}");
    let refresh = format!("refresh-{n}");
    state.access.lock().insert(access.clone());
    state.refresh.lock().insert(refresh.clone());
    serde_json::json!({
        "accessToken": access, "refreshToken": refresh, "expiresIn": 900, "tokenType": "Bearer",
        "user": { "id": "u-1", "username": "kapitaen", "email": "k@example.org", "emailVerified": false, "createdAt": "2026-12-03T00:00:00Z" }
    })
}

fn json(status: StatusCode, v: serde_json::Value) -> Response {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(v.to_string()))
        .unwrap()
}

fn err(status: StatusCode, code: &str) -> Response {
    json(
        status,
        serde_json::json!({ "error": { "code": code, "message": code } }),
    )
}

fn bearer(h: &HeaderMap) -> Option<String> {
    h.get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(String::from)
}

async fn handle(State(state): State<Arc<ServerState>>, req: Request) -> Response {
    let method = req.method().as_str().to_string();
    let path = req.uri().path().trim_start_matches('/').to_string();
    let headers = req.headers().clone();
    let body = axum::body::to_bytes(req.into_body(), 1 << 20)
        .await
        .unwrap_or_default();
    let resp = route(&state, &method, &path, &headers, &body).await;
    state.log.lock().push(Logged {
        method,
        path,
        range: headers
            .get(header::RANGE)
            .and_then(|v| v.to_str().ok())
            .map(String::from),
        auth: bearer(&headers),
        if_none_match: headers
            .get(header::IF_NONE_MATCH)
            .and_then(|v| v.to_str().ok())
            .map(String::from),
        status: resp.status().as_u16(),
    });
    resp
}

async fn route(
    state: &Arc<ServerState>,
    method: &str,
    path: &str,
    headers: &HeaderMap,
    body: &[u8],
) -> Response {
    // --- Konto-API ---
    if let Some(api) = path.strip_prefix("api/v1/") {
        let v: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
        return match (method, api) {
            ("POST", "auth/login") => {
                if v["password"] == "richtig-geheim" {
                    json(StatusCode::OK, token_response(state))
                } else {
                    err(StatusCode::UNAUTHORIZED, "invalid_credentials")
                }
            }
            ("POST", "auth/register") => json(StatusCode::CREATED, token_response(state)),
            ("POST", "auth/refresh") => {
                state.refresh_calls.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(50)).await;
                let rt = v["refreshToken"].as_str().unwrap_or_default().to_string();
                if state.refresh.lock().remove(&rt) {
                    json(StatusCode::OK, token_response(state))
                } else {
                    err(StatusCode::UNAUTHORIZED, "invalid_refresh_token")
                }
            }
            ("POST", "auth/logout") => Response::builder().status(204).body(Body::empty()).unwrap(),
            ("POST", "auth/game-token") | ("GET", "me") => {
                if bearer(headers).is_some_and(|t| state.access.lock().contains(&t)) {
                    if api == "me" {
                        json(StatusCode::OK, token_response(state)["user"].clone())
                    } else {
                        json(
                            StatusCode::OK,
                            serde_json::json!({ "token": "game-token", "expiresAt": "2026-12-04T00:00:00Z" }),
                        )
                    }
                } else {
                    err(StatusCode::UNAUTHORIZED, "invalid_token")
                }
            }
            _ => err(StatusCode::NOT_FOUND, "not_found"),
        };
    }

    // --- geschützte Bereiche ---
    if state
        .protected
        .lock()
        .iter()
        .any(|p| path.starts_with(p.as_str()))
    {
        let ok = bearer(headers)
            .is_some_and(|t| state.access.lock().contains(&t) || state.keys.lock().contains(&t));
        if !ok {
            return err(StatusCode::UNAUTHORIZED, "auth_required");
        }
    }

    let signed_in = bearer(headers)
        .is_some_and(|t| state.access.lock().contains(&t) || state.keys.lock().contains(&t));
    let personal = if signed_in {
        state.personal.lock().get(path).cloned()
    } else {
        None
    };
    let Some(mut content) = personal.or_else(|| state.files.lock().get(path).cloned()) else {
        return err(StatusCode::NOT_FOUND, "not_found");
    };
    {
        let mut c = state.corrupt.lock();
        if let Some(n) = c.get_mut(path) {
            if *n > 0 {
                *n -= 1;
                if let Some(b) = content.last_mut() {
                    *b ^= 0xff;
                }
            }
        }
    }
    let etag = format!("\"{}\"", &sha(&content)[..16]);
    if headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        == Some(etag.as_str())
    {
        return Response::builder()
            .status(304)
            .header(header::ETAG, etag)
            .body(Body::empty())
            .unwrap();
    }
    let len = content.len();
    let mut status = StatusCode::OK;
    let mut start = 0usize;
    let mut end = len;
    if let Some(r) = headers.get(header::RANGE).and_then(|v| v.to_str().ok()) {
        let spec = r.trim_start_matches("bytes=");
        let (a, b) = spec.split_once('-').unwrap_or((spec, ""));
        let a: usize = a.parse().unwrap_or(0);
        let b: usize = if b.is_empty() {
            len.saturating_sub(1)
        } else {
            b.parse().unwrap_or(len - 1)
        };
        if a >= len {
            return Response::builder()
                .status(416)
                .header(header::CONTENT_RANGE, format!("bytes */{len}"))
                .body(Body::empty())
                .unwrap();
        }
        start = a;
        end = (b + 1).min(len);
        status = StatusCode::PARTIAL_CONTENT;
    }
    let slice = content[start..end].to_vec();
    let mut builder = Response::builder()
        .status(status)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::ETAG, etag)
        .header(header::CONTENT_LENGTH, slice.len());
    if path.ends_with(".json") {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
    }
    if status == StatusCode::PARTIAL_CONTENT {
        builder = builder.header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{}/{len}", end - 1),
        );
    }
    let throttle = *state.throttle.lock();
    match throttle {
        Some((chunk, delay)) if path.starts_with("files/") => {
            let chunks: Vec<Vec<u8>> = slice.chunks(chunk).map(|c| c.to_vec()).collect();
            let stream =
                futures_util::stream::unfold(chunks.into_iter(), move |mut it| async move {
                    let next = it.next()?;
                    tokio::time::sleep(delay).await;
                    Some((Ok::<_, std::io::Error>(bytes::Bytes::from(next)), it))
                });
            builder.body(Body::from_stream(stream)).unwrap()
        }
        _ => builder.body(Body::from(slice)).unwrap(),
    }
}

// ------------------------------------------------------------------ Katalog-Helfer

pub struct GameFile {
    pub path: String,
    pub content: Vec<u8>,
}

pub fn file(path: &str, content: impl Into<Vec<u8>>) -> GameFile {
    GameFile {
        path: path.into(),
        content: content.into(),
    }
}

/// Erzeugt einen Build-Eintrag (Dateilisten-Modus) und legt die Blobs auf dem Server ab.
pub fn files_build(server: &TestServer, files: &[GameFile], exe: &str) -> serde_json::Value {
    let entries: Vec<serde_json::Value> = files
        .iter()
        .map(|f| {
            let s = server.put_blob(&f.content);
            serde_json::json!({ "path": f.path, "size": f.content.len(), "sha256": s })
        })
        .collect();
    let size: usize = files.iter().map(|f| f.content.len()).sum();
    serde_json::json!({
        "platform": "any", "size": size, "files": entries,
        "launch": { "executable": exe, "args": [] }
    })
}

/// Veröffentlicht ein Spiel mit den gegebenen Versionen (neueste zuerst).
pub fn publish(
    server: &TestServer,
    source_extra: serde_json::Value,
    game_id: &str,
    versions: Vec<(String, serde_json::Value)>,
) {
    let latest = versions.first().map(|(v, _)| v.clone()).unwrap();
    let vs: Vec<serde_json::Value> = versions
        .into_iter()
        .map(|(v, b)| serde_json::json!({ "version": v, "changelog": format!("## {v}\n- Neu"), "builds": [b] }))
        .collect();
    let manifest = serde_json::json!({
        "protocol": 1, "id": game_id, "title": format!("Spiel {game_id}"), "latest": latest,
        "banner": "media/banner.png", "versions": vs
    });
    server.put_json(&format!("games/{game_id}/manifest.json"), &manifest);
    let mut source = serde_json::json!({
        "protocol": 1, "id": "test", "name": "Test-Source",
        "games": [{ "id": game_id, "title": format!("Spiel {game_id}"), "latestVersion": latest, "manifest": format!("games/{game_id}/manifest.json") }]
    });
    if let (Some(obj), Some(extra)) = (source.as_object_mut(), source_extra.as_object()) {
        for (k, v) in extra {
            obj.insert(k.clone(), v.clone());
        }
    }
    server.put_json("source.json", &source);
}

// ------------------------------------------------------------------ Launcher-Helfer

pub struct Fixture {
    pub core: Arc<Core>,
    pub sink: Arc<RecordingSink>,
    pub tmp: tempfile::TempDir,
    pub secrets: Arc<MemoryStore>,
}

impl Fixture {
    pub async fn new(base: &str) -> Fixture {
        let tmp = tempfile::tempdir().unwrap();
        Fixture::with_dir(base, tmp).await
    }

    pub async fn with_dir(base: &str, tmp: tempfile::TempDir) -> Fixture {
        let dirs = DataDirs::new(tmp.path().join("data")).unwrap();
        let sink = Arc::new(RecordingSink::default());
        let secrets = Arc::new(MemoryStore::default());
        let defaults = vec![url::Url::parse(base).unwrap()];
        let core = Core::new(dirs, secrets.clone(), sink.clone(), defaults).unwrap();
        // Keine automatischen Updates in Tests, außer explizit eingeschaltet
        core.update_settings(vibe_games_launcher_lib::models::SettingsPatch {
            auto_update: Some(false),
            ..Default::default()
        })
        .unwrap();
        tokio::spawn(vibe_games_launcher_lib::install::queue::run_loop(
            core.clone(),
        ));
        core.refresh_all().await;
        Fixture {
            core,
            sink,
            tmp,
            secrets,
        }
    }

    pub fn key(&self, game_id: &str) -> String {
        self.core
            .library()
            .into_iter()
            .find(|g| g.game_id == game_id)
            .expect("Spiel in Bibliothek")
            .key
    }

    pub fn games_dir(&self) -> PathBuf {
        self.tmp.path().join("data").join("games")
    }

    /// Wartet, bis der Job für `key` verschwunden (fertig) oder pausiert/fehlgeschlagen ist.
    pub async fn wait_job(&self, key: &str) -> Option<Job> {
        for _ in 0..600 {
            match self.core.job(key) {
                None => return None,
                Some(j) if matches!(j.state, JobState::Paused | JobState::Failed) => {
                    return Some(j)
                }
                _ => tokio::time::sleep(Duration::from_millis(25)).await,
            }
        }
        panic!("Job {key} wurde nicht fertig: {:?}", self.core.job(key));
    }

    /// Wartet, bis eine Bedingung erfüllt ist.
    pub async fn wait_until(&self, mut f: impl FnMut() -> bool) {
        for _ in 0..800 {
            if f() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("Bedingung nicht erfüllt");
    }
}

/// Baut ein ZIP im Speicher.
pub fn make_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write;
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in entries {
        if name.ends_with('/') {
            w.add_directory(name.to_string(), zip::write::SimpleFileOptions::default())
                .unwrap();
        } else {
            w.start_file(name.to_string(), zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(data).unwrap();
        }
    }
    w.finish().unwrap().into_inner()
}
