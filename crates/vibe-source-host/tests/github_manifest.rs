//! Import von GitHub-Releases mit `manifest.json` (Einzeldateien) gegen einen lokalen Fake-GitHub:
//! Erstimport, Update mit nur einer geänderten Datei, fehlendes Asset, SHA-256-Abweichung – sowie ein
//! optionaler Test mit einem echten Release-Ordner (`#[ignore]`).

mod common;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use common::*;
use serde_json::{json, Value};
use vibe_source_host::SourceHostOptions;
use vibe_source_protocol::GameManifest;

#[derive(Clone)]
enum Content {
    Mem(Arc<Vec<u8>>),
    File(PathBuf),
}

#[derive(Clone)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
    content: Content,
}

#[derive(Clone, Default)]
struct Fake {
    cdn: String,
    assets: Arc<Mutex<HashMap<u64, Asset>>>,
    releases: Arc<Mutex<Vec<Value>>>,
    /// Asset-IDs in der Reihenfolge der Downloads (CDN-Abrufe).
    downloads: Arc<Mutex<Vec<u64>>>,
    cdn_auth: Arc<Mutex<Vec<Option<String>>>>,
    api_auth: Arc<Mutex<Vec<Option<String>>>>,
}

impl Fake {
    fn add_asset(&self, id: u64, name: &str, data: &[u8], with_digest: bool) -> Value {
        let a = Asset {
            name: name.into(),
            size: data.len() as u64,
            digest: with_digest.then(|| format!("sha256:{}", sha(data))),
            content: Content::Mem(Arc::new(data.to_vec())),
        };
        let v = asset_json(id, &a);
        self.assets.lock().unwrap().insert(id, a);
        v
    }

    fn add_release(&self, id: u64, tag: &str, assets: Vec<Value>) {
        let r = json!({
            "id": id, "tag_name": tag, "name": format!("Release {tag}"), "body": format!("## {tag}\n- Änderungen"),
            "draft": false, "prerelease": false, "published_at": format!("2026-{id:02}-01T10:00:00Z"), "html_url": "https://github.com/o/r",
            "assets": assets,
        });
        // neueste zuerst
        self.releases.lock().unwrap().insert(0, r);
    }

    fn take_downloads(&self) -> Vec<u64> {
        std::mem::take(&mut *self.downloads.lock().unwrap())
    }
}

fn asset_json(id: u64, a: &Asset) -> Value {
    json!({ "id": id, "name": a.name, "size": a.size, "content_type": "application/octet-stream", "digest": a.digest })
}

fn auth(headers: &HeaderMap) -> Option<String> {
    headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .map(String::from)
}

async fn fake_releases(State(f): State<Fake>, headers: HeaderMap) -> Response {
    f.api_auth.lock().unwrap().push(auth(&headers));
    axum::Json(Value::Array(f.releases.lock().unwrap().clone())).into_response()
}

async fn fake_release(State(f): State<Fake>, Path(id): Path<u64>, headers: HeaderMap) -> Response {
    f.api_auth.lock().unwrap().push(auth(&headers));
    let rel = f
        .releases
        .lock()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id)
        .cloned();
    match rel {
        Some(r) => axum::Json(r).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            axum::Json(json!({ "message": "Not Found" })),
        )
            .into_response(),
    }
}

async fn fake_asset(State(f): State<Fake>, Path(id): Path<u64>, headers: HeaderMap) -> Response {
    f.api_auth.lock().unwrap().push(auth(&headers));
    let Some(a) = f.assets.lock().unwrap().get(&id).cloned() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let accept = headers
        .get("accept")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if accept.contains("octet-stream") {
        return (
            StatusCode::FOUND,
            [("location", format!("{}/dl/{id}?sig=abc", f.cdn))],
        )
            .into_response();
    }
    axum::Json(asset_json(id, &a)).into_response()
}

async fn fake_cdn(State(f): State<Fake>, Path(id): Path<u64>, headers: HeaderMap) -> Response {
    f.cdn_auth.lock().unwrap().push(auth(&headers));
    f.downloads.lock().unwrap().push(id);
    let Some(a) = f.assets.lock().unwrap().get(&id).cloned() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match a.content {
        Content::Mem(d) => (StatusCode::OK, Body::from(d.as_ref().clone())).into_response(),
        Content::File(p) => {
            let file = tokio::fs::File::open(p).await.unwrap();
            let len = file.metadata().await.unwrap().len();
            (
                StatusCode::OK,
                [("content-length", len.to_string())],
                Body::from_stream(tokio_util::io::ReaderStream::new(file)),
            )
                .into_response()
        }
    }
}

async fn serve(router: Router) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, router).await.unwrap() });
    format!("http://{addr}")
}

async fn setup() -> (TestHost, Fake) {
    let base = Fake::default();
    let cdn = serve(
        Router::new()
            .route("/dl/{id}", get(fake_cdn))
            .with_state(base.clone()),
    )
    .await;
    let fake = Fake { cdn, ..base };
    let api = serve(
        Router::new()
            .route("/repos/o/r/releases", get(fake_releases))
            .route("/repos/o/r/releases/{id}", get(fake_release))
            .route("/repos/o/r/releases/assets/{id}", get(fake_asset))
            .with_state(fake.clone()),
    )
    .await;
    let mut t = TestHost::with(
        move |c| {
            c.github_api_url = url::Url::parse(&format!("{api}/")).unwrap();
            c.github_token = Some("ghp_testtoken".into());
        },
        SourceHostOptions::default(),
    )
    .await;
    t.login().await;
    let r = t
        .admin(
            Method::POST,
            "/admin/api/games",
            Some(json!({ "id": "game", "title": "Game", "visibility": "public" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED);
    (t, fake)
}

/// `manifest.json` für eine Dateiliste `(path, content)`.
fn manifest(version: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
    let entries: Vec<Value> = files
        .iter()
        .map(|(p, d)| json!({ "path": p, "size": d.len(), "sha256": sha(d) }))
        .collect();
    let size: usize = files.iter().map(|(_, d)| d.len()).sum();
    serde_json::to_vec_pretty(&json!({
        "id": "game", "title": "Game", "version": version, "engine": "4.7.2-stable (official)",
        "builds": [{
            "platform": "windows-x86_64", "size": size, "files": entries,
            "launch": { "executable": "Game.exe", "args": ["--fullscreen"], "workingDir": ".", "env": { "GAME_MODE": "release" } }
        }]
    }))
    .unwrap()
}

const EXE: &[u8] = b"MZ-fake-game-exe";
const DATA_V1: &[u8] = &[1u8; 4000];
const DATA_V2: &[u8] = &[2u8; 4100];
const HOTFIX: &[u8] = b"hotfix-pck";

async fn import_manifest(t: &TestHost, release_id: u64, asset_id: u64, tag: &str) -> Value {
    let version = tag.trim_start_matches('v');
    let r = t
        .admin(
            Method::POST,
            "/admin/api/games/game/github-import",
            Some(json!({ "repo": "o/r", "mode": "manifest", "releaseId": release_id, "assetId": asset_id, "tag": tag,
                          "platform": "windows-x86_64", "version": version, "publish": true,
                          "releasedAt": format!("2026-{release_id:02}-01T10:00:00Z") })),
        )
        .await;
    assert_eq!(r.status, StatusCode::ACCEPTED, "{:?}", r.json());
    t.wait_job(r.json()["job"]["id"].as_str().unwrap()).await
}

#[tokio::test]
async fn manifest_import_fresh_update_and_errors() {
    let (t, fake) = setup().await;

    // --- Release v1.0.0: Einzeldateien + manifest.json + ZIP (wird ignoriert) ---------------------
    let m1 = manifest(
        "1.0.0",
        &[
            ("Game.exe", EXE),
            ("data.pck", DATA_V1),
            ("patches/hotfix1.pck", HOTFIX),
        ],
    );
    let zip = make_zip(&[("Game/Game.exe", EXE), ("Game/data.pck", DATA_V1)]);
    let assets = vec![
        fake.add_asset(101, "Game.exe", EXE, true),
        fake.add_asset(102, "data.pck", DATA_V1, true),
        // GitHub-Asset-Namen enthalten kein `/`
        fake.add_asset(103, "patches.hotfix1.pck", HOTFIX, false),
        fake.add_asset(104, "manifest.json", &m1, true),
        fake.add_asset(105, "Game-windows.zip", &zip, true),
    ];
    fake.add_release(1, "v1.0.0", assets);

    // Release-Liste kennt das Manifest
    let rel = t
        .admin(Method::GET, "/admin/api/github/releases?repo=o/r", None)
        .await;
    assert_eq!(rel.status, StatusCode::OK, "{:?}", rel.json());
    assert_eq!(rel.json()["items"][0]["manifestAssetId"], 104);

    // Vorschau: 3 Dateien, alle zu laden
    let pv = t
        .admin(
            Method::GET,
            "/admin/api/github/manifest?repo=o/r&releaseId=1",
            None,
        )
        .await;
    assert_eq!(pv.status, StatusCode::OK, "{:?}", pv.json());
    let pv = pv.json();
    assert_eq!(pv["assetId"], 104);
    assert_eq!(pv["version"], "1.0.0");
    let b = &pv["builds"][0];
    assert_eq!(b["platform"], "windows-x86_64");
    assert_eq!(b["fileCount"], 3);
    assert_eq!(b["downloadFiles"], 3);
    assert_eq!(b["reusedFiles"], 0);
    assert_eq!(b["missing"], json!([]));
    assert_eq!(b["executable"], "Game.exe");
    fake.take_downloads();

    // Erstimport
    let job = import_manifest(&t, 1, 104, "v1.0.0").await;
    assert_eq!(job["status"], "succeeded", "{job}");
    assert_eq!(job["result"]["fileCount"], 3);
    assert_eq!(job["result"]["downloadedFiles"], 3);
    assert_eq!(job["result"]["reusedFiles"], 0);
    assert_eq!(job["result"]["executable"], "Game.exe");
    let mut dl = fake.take_downloads();
    dl.sort();
    assert_eq!(
        dl,
        vec![101, 102, 103, 104],
        "ZIP darf nicht geladen werden"
    );
    assert!(
        fake.cdn_auth.lock().unwrap().iter().all(Option::is_none),
        "Token darf nicht an den Redirect-Host gehen"
    );
    assert!(fake
        .api_auth
        .lock()
        .unwrap()
        .iter()
        .all(|a| a.as_deref() == Some("Bearer ghp_testtoken")));

    let m: GameManifest =
        serde_json::from_slice(&t.get("/games/game/manifest.json", &[]).await.body).unwrap();
    m.validate().unwrap();
    let v = m.version("1.0.0").unwrap();
    assert_eq!(v.title.as_deref(), None);
    assert_eq!(v.changelog, None, "ohne Angabe kein Update-Log");
    let build = &v.builds[0];
    let paths: Vec<&str> = build.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, vec!["Game.exe", "data.pck", "patches/hotfix1.pck"]);
    assert_eq!(build.launch.args, vec!["--fullscreen"]);
    assert_eq!(build.launch.env["GAME_MODE"], "release");
    let hot = build
        .files
        .iter()
        .find(|f| f.path == "patches/hotfix1.pck")
        .unwrap();
    let body = t.get(&format!("/files/{}", hot.sha256), &[]).await;
    assert_eq!(body.status, StatusCode::OK);
    assert_eq!(&body.body[..], HOTFIX);

    // --- Release v1.1.0 per Verknüpfung: nur data.pck hat sich geändert ---------------------------
    let m2 = manifest(
        "1.1.0",
        &[
            ("Game.exe", EXE),
            ("data.pck", DATA_V2),
            ("patches/hotfix1.pck", HOTFIX),
        ],
    );
    let assets = vec![
        fake.add_asset(201, "Game.exe", EXE, true),
        fake.add_asset(202, "data.pck", DATA_V2, true),
        fake.add_asset(203, "hotfix1.pck", HOTFIX, true),
        fake.add_asset(204, "manifest.json", &m2, false),
        fake.add_asset(205, "Game-windows.zip", &zip, true),
    ];
    fake.add_release(2, "v1.1.0", assets);

    let link = t
        .admin(
            Method::POST,
            "/admin/api/github/links",
            Some(json!({ "gameId": "game", "repo": "o/r", "assetPattern": "manifest.json", "platform": "windows-x86_64" })),
        )
        .await;
    assert_eq!(link.status, StatusCode::CREATED, "{:?}", link.json());
    let link = link.json();
    assert_eq!(
        link["mode"], "manifest",
        "Muster manifest.json → Manifest-Modus"
    );
    let id = link["id"].as_str().unwrap();
    let r = t
        .admin(
            Method::POST,
            &format!("/admin/api/github/links/{id}/poll"),
            None,
        )
        .await
        .json();
    assert_eq!(r["jobs"].as_array().unwrap().len(), 1, "{r}");
    let job = t.wait_job(r["jobs"][0]["id"].as_str().unwrap()).await;
    assert_eq!(job["status"], "succeeded", "{job}");
    assert_eq!(job["version"], "1.1.0");
    assert_eq!(job["result"]["downloadedFiles"], 1);
    assert_eq!(job["result"]["downloadedBytes"], DATA_V2.len());
    assert_eq!(job["result"]["reusedFiles"], 2);
    let mut dl = fake.take_downloads();
    dl.sort();
    assert_eq!(
        dl,
        vec![202, 204],
        "nur die geänderte Datei (und die manifest.json)"
    );
    let m: GameManifest =
        serde_json::from_slice(&t.get("/games/game/manifest.json", &[]).await.body).unwrap();
    assert_eq!(m.latest.as_deref(), Some("1.1.0"));
    let v = m.version("1.1.0").unwrap();
    assert_eq!(v.changelog.as_deref(), Some("## v1.1.0\n- Änderungen"));
    // Vorschau des schon importierten Releases: nichts mehr zu laden
    let pv = t
        .admin(
            Method::GET,
            "/admin/api/github/manifest?repo=o/r&releaseId=2",
            None,
        )
        .await
        .json();
    assert_eq!(pv["builds"][0]["downloadFiles"], 0);
    assert_eq!(pv["builds"][0]["reusedFiles"], 3);
    // Verknüpfung auf Asset-Modus umstellen und zurück
    let r = t
        .admin(
            Method::PATCH,
            &format!("/admin/api/github/links/{id}"),
            Some(json!({ "mode": "zip" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let r = t
        .admin(
            Method::PATCH,
            &format!("/admin/api/github/links/{id}"),
            Some(json!({ "mode": "asset", "autoImport": false })),
        )
        .await;
    assert_eq!(r.json()["mode"], "asset");

    // --- Release v1.2.0: Asset fehlt ---------------------------------------------------------------
    const EXTRA: &[u8] = b"extra-content";
    let m3 = manifest(
        "1.2.0",
        &[
            ("Game.exe", EXE),
            ("data.pck", DATA_V2),
            ("levels/extra.pck", EXTRA),
        ],
    );
    let assets = vec![
        fake.add_asset(301, "Game.exe", EXE, true),
        fake.add_asset(302, "data.pck", DATA_V2, true),
        fake.add_asset(304, "manifest.json", &m3, true),
    ];
    fake.add_release(3, "v1.2.0", assets);
    let pv = t
        .admin(
            Method::GET,
            "/admin/api/github/manifest?repo=o/r&releaseId=3&assetId=304",
            None,
        )
        .await
        .json();
    assert_eq!(pv["builds"][0]["missing"], json!(["levels/extra.pck"]));
    fake.take_downloads();
    let job = import_manifest(&t, 3, 304, "v1.2.0").await;
    assert_eq!(job["status"], "failed", "{job}");
    assert_eq!(job["error"]["code"], "asset_missing");
    let msg = job["error"]["message"].as_str().unwrap();
    assert!(
        msg.contains("levels/extra.pck") && msg.contains("levels.extra.pck"),
        "{msg}"
    );
    assert_eq!(
        fake.take_downloads(),
        vec![304],
        "bei fehlendem Asset wird nichts geladen"
    );
    let v = t
        .admin(Method::GET, "/admin/api/games/game/versions/1.2.0", None)
        .await;
    assert_eq!(
        v.status,
        StatusCode::NOT_FOUND,
        "fehlgeschlagener Import legt keine Version an"
    );

    // --- Release v1.3.0: Inhalt passt nicht zum SHA-256 im Manifest --------------------------------
    let tampered = vec![9u8; DATA_V1.len()];
    let m4 = manifest(
        "1.3.0",
        &[
            ("Game.exe", EXE),
            ("data.pck", &[3u8; 4000]),
            ("patches/hotfix1.pck", HOTFIX),
        ],
    );
    let assets = vec![
        fake.add_asset(401, "Game.exe", EXE, true),
        // gleiche Größe, anderer Inhalt, kein Digest von GitHub → fällt erst beim Hashen auf
        fake.add_asset(402, "data.pck", &tampered, false),
        fake.add_asset(403, "patches_hotfix1.pck", HOTFIX, true),
        fake.add_asset(404, "manifest.json", &m4, true),
    ];
    fake.add_release(4, "v1.3.0", assets);
    let job = import_manifest(&t, 4, 404, "v1.3.0").await;
    assert_eq!(job["status"], "failed", "{job}");
    assert_eq!(job["error"]["code"], "digest_mismatch");
    assert!(
        job["error"]["message"]
            .as_str()
            .unwrap()
            .contains("data.pck"),
        "{job}"
    );
    let r = t.get(&format!("/files/{}", sha(&tampered)), &[]).await;
    assert_eq!(
        r.status,
        StatusCode::NOT_FOUND,
        "falscher Inhalt landet nicht im Speicher"
    );

    // --- Weitere Prüfungen: Version weicht ab, Plattform fehlt, releaseId fehlt -------------------
    let m5 = manifest("9.9.9", &[("Game.exe", EXE)]);
    let assets = vec![
        fake.add_asset(501, "Game.exe", EXE, true),
        fake.add_asset(504, "manifest.json", &m5, true),
    ];
    fake.add_release(5, "v1.4.0", assets);
    let job = import_manifest(&t, 5, 504, "v1.4.0").await;
    assert_eq!(job["error"]["code"], "version_mismatch", "{job}");

    let r = t
        .admin(
            Method::POST,
            "/admin/api/games/game/github-import",
            Some(json!({ "repo": "o/r", "mode": "manifest", "releaseId": 2, "assetId": 204, "tag": "v1.1.0",
                          "platform": "linux-x86_64", "version": "1.1.0" })),
        )
        .await;
    let job = t.wait_job(r.json()["job"]["id"].as_str().unwrap()).await;
    assert_eq!(job["error"]["code"], "platform_missing", "{job}");

    let r = t
        .admin(
            Method::POST,
            "/admin/api/games/game/github-import",
            Some(json!({ "repo": "o/r", "mode": "manifest", "assetId": 204, "platform": "windows-x86_64", "version": "1.5.0" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn manifest_build_source_and_link_mode_default() {
    let (t, fake) = setup().await;
    let m1 = manifest("2.0.0", &[("Game.exe", EXE), ("data.pck", DATA_V1)]);
    let assets = vec![
        fake.add_asset(11, "Game.exe", EXE, true),
        fake.add_asset(12, "data.pck", DATA_V1, true),
        fake.add_asset(13, "manifest.json", &m1, true),
    ];
    fake.add_release(1, "v2.0.0", assets);
    t.admin(
        Method::POST,
        "/admin/api/games/game/versions",
        Some(json!({ "version": "2.0.0", "published": true })),
    )
    .await;
    // Build-Quelle `githubManifest` direkt über die Build-API, mit eigener Startkonfiguration
    let r = t
        .admin(
            Method::POST,
            "/admin/api/games/game/versions/2.0.0/builds",
            Some(json!({ "platform": "windows-x86_64",
                          "source": { "type": "githubManifest", "repo": "o/r", "releaseId": 1, "manifestAssetId": 13 },
                          "launch": { "executable": "Game.exe", "args": ["--windowed"] } })),
        )
        .await;
    assert_eq!(r.status, StatusCode::ACCEPTED, "{:?}", r.json());
    let job = t.wait_job(r.json()["job"]["id"].as_str().unwrap()).await;
    assert_eq!(job["status"], "succeeded", "{job}");
    let m: GameManifest =
        serde_json::from_slice(&t.get("/games/game/manifest.json", &[]).await.body).unwrap();
    let b = &m.version("2.0.0").unwrap().builds[0];
    assert_eq!(b.launch.args, vec!["--windowed"], "Admin-Vorgabe gewinnt");
    assert!(b.launch.env.is_empty());

    // Verknüpfung mit anderem Muster bleibt im Asset-Modus (Abwärtskompatibilität)
    let link = t
        .admin(
            Method::POST,
            "/admin/api/github/links",
            Some(json!({ "gameId": "game", "repo": "o/r", "assetPattern": "*-windows.zip", "platform": "windows-x86_64" })),
        )
        .await
        .json();
    assert_eq!(link["mode"], "asset");
    let link = t
        .admin(
            Method::POST,
            "/admin/api/github/links",
            Some(json!({ "gameId": "game", "repo": "o/r", "assetPattern": "*.json", "platform": "linux-x86_64", "mode": "manifest" })),
        )
        .await
        .json();
    assert_eq!(link["mode"], "manifest");
}

/// Import eines echten Release-Ordners (alle Dateien + `manifest.json` als Assets). Läuft nur mit
/// `VIBE_RELEASE_DIR=…/build/release/0.4.0 cargo test -p vibe-source-host --test github_manifest -- --ignored`.
#[tokio::test]
#[ignore]
async fn real_release_dir_import() {
    let Ok(dir) = std::env::var("VIBE_RELEASE_DIR") else {
        eprintln!("VIBE_RELEASE_DIR nicht gesetzt – übersprungen");
        return;
    };
    let (t, fake) = setup().await;
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(PathBuf::from(&dir).join("manifest.json")).unwrap())
            .unwrap();
    let version = manifest["version"].as_str().unwrap().to_string();
    let mut assets = Vec::new();
    let mut manifest_id = 0;
    for (i, e) in std::fs::read_dir(&dir).unwrap().enumerate() {
        let e = e.unwrap();
        let name = e.file_name().to_string_lossy().to_string();
        let id = 1000 + i as u64;
        if name == "manifest.json" {
            manifest_id = id;
        }
        let a = Asset {
            size: e.metadata().unwrap().len(),
            name,
            digest: None,
            content: Content::File(e.path()),
        };
        assets.push(asset_json(id, &a));
        fake.assets.lock().unwrap().insert(id, a);
    }
    fake.add_release(1, &format!("v{version}"), assets);
    let pv = t
        .admin(
            Method::GET,
            "/admin/api/github/manifest?repo=o/r&releaseId=1",
            None,
        )
        .await
        .json();
    eprintln!("Vorschau: {pv}");
    assert_eq!(pv["builds"][0]["missing"], json!([]));

    let r = t
        .admin(
            Method::POST,
            "/admin/api/games/game/github-import",
            Some(json!({ "repo": "o/r", "mode": "manifest", "releaseId": 1, "assetId": manifest_id,
                          "tag": format!("v{version}"), "platform": "windows-x86_64", "version": version, "publish": true })),
        )
        .await;
    assert_eq!(r.status, StatusCode::ACCEPTED, "{:?}", r.json());
    let id = r.json()["job"]["id"].as_str().unwrap().to_string();
    let job = loop {
        let j = t
            .admin(Method::GET, &format!("/admin/api/jobs/{id}"), None)
            .await
            .json();
        if j["status"] == "succeeded" || j["status"] == "failed" {
            break j;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    };
    assert_eq!(job["status"], "succeeded", "{job}");
    eprintln!("Ergebnis: {}", job["result"]);
    let m: GameManifest =
        serde_json::from_slice(&t.get("/games/game/manifest.json", &[]).await.body).unwrap();
    m.validate().unwrap();
    let b = &m.versions[0].builds[0];
    assert_eq!(
        b.launch.executable,
        manifest["builds"][0]["launch"]["executable"]
    );
    assert_eq!(b.size, manifest["builds"][0]["size"].as_u64().unwrap());
    // Zweiter Blick: alles liegt jetzt vor
    let pv = t
        .admin(
            Method::GET,
            "/admin/api/github/manifest?repo=o/r&releaseId=1",
            None,
        )
        .await
        .json();
    assert_eq!(pv["builds"][0]["downloadFiles"], 0);
}
