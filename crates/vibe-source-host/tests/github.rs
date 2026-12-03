//! GitHub-Import gegen einen lokalen Fake-GitHub (inkl. Redirect ohne Token-Weitergabe), Auto-Import,
//! Webhook-Signatur – sowie ein optionaler echter Import (`#[ignore]`).

mod common;

use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use common::*;
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use vibe_source_host::SourceHostOptions;
use vibe_source_protocol::GameManifest;

#[derive(Default)]
struct Seen {
    api_auth: Vec<Option<String>>,
    cdn_auth: Vec<Option<String>>,
    release_etag_hits: usize,
}

#[derive(Clone)]
struct Fake {
    seen: Arc<Mutex<Seen>>,
    zip: Arc<Vec<u8>>,
    cdn: String,
    digest: Arc<Mutex<String>>,
    releases: Arc<Mutex<Value>>,
}

async fn fake_releases(State(f): State<Fake>, headers: HeaderMap) -> Response {
    f.seen.lock().unwrap().api_auth.push(
        headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .map(String::from),
    );
    let body = f.releases.lock().unwrap().clone();
    let etag = format!("\"{}\"", sha(body.to_string().as_bytes()));
    if headers.get("if-none-match").and_then(|v| v.to_str().ok()) == Some(etag.as_str()) {
        f.seen.lock().unwrap().release_etag_hits += 1;
        return StatusCode::NOT_MODIFIED.into_response();
    }
    ([("etag", etag)], axum::Json(body)).into_response()
}

async fn fake_asset(State(f): State<Fake>, Path(id): Path<u64>, headers: HeaderMap) -> Response {
    f.seen.lock().unwrap().api_auth.push(
        headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .map(String::from),
    );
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
    axum::Json(json!({
        "id": id, "name": format!("Game-{id}-windows.zip"), "size": f.zip.len(), "content_type": "application/zip",
        "digest": f.digest.lock().unwrap().clone(),
    }))
    .into_response()
}

async fn fake_cdn(State(f): State<Fake>, headers: HeaderMap) -> Response {
    f.seen.lock().unwrap().cdn_auth.push(
        headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .map(String::from),
    );
    (StatusCode::OK, Body::from(f.zip.as_ref().clone())).into_response()
}

async fn serve(router: Router) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, router).await.unwrap() });
    format!("http://{addr}")
}

fn release(id: u64, tag: &str, prerelease: bool, asset_id: u64, size: usize) -> Value {
    json!({
        "id": id, "tag_name": tag, "name": format!("Release {tag}"), "body": format!("## {tag}\n- Änderungen"),
        "draft": false, "prerelease": prerelease, "published_at": "2026-12-01T10:00:00Z", "html_url": "https://github.com/o/r",
        "assets": [
            { "id": asset_id, "name": "Game-windows.zip", "size": size, "content_type": "application/zip", "digest": null },
            { "id": asset_id + 1000, "name": "Game-linux.zip", "size": 1, "content_type": "application/zip", "digest": null }
        ]
    })
}

async fn setup() -> (TestHost, Fake) {
    let zip = make_zip(&[
        ("Game/Game.exe", b"MZ-fake-game"),
        ("Game/Game.pck", &[1u8; 1000]),
    ]);
    let cdn_state = Fake {
        seen: Arc::new(Mutex::new(Seen::default())),
        zip: Arc::new(zip.clone()),
        cdn: String::new(),
        digest: Arc::new(Mutex::new(format!("sha256:{}", sha(&zip)))),
        releases: Arc::new(Mutex::new(json!([release(
            1,
            "v1.0.0",
            false,
            11,
            zip.len()
        )]))),
    };
    // CDN auf eigenem Port = anderer Ursprung
    let cdn = serve(
        Router::new()
            .route("/dl/{id}", get(fake_cdn))
            .with_state(cdn_state.clone()),
    )
    .await;
    let fake = Fake { cdn, ..cdn_state };
    let api = serve(
        Router::new()
            .route("/repos/o/r/releases", get(fake_releases))
            .route("/repos/o/r/releases/assets/{id}", get(fake_asset))
            .with_state(fake.clone()),
    )
    .await;
    let mut t = TestHost::with(
        move |c| {
            c.github_api_url = url::Url::parse(&format!("{api}/")).unwrap();
            c.github_token = Some("ghp_testtoken".into());
            c.github_webhook_secret = Some("webhook-secret".into());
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

#[tokio::test]
async fn import_from_fake_github_without_leaking_token() {
    let (t, fake) = setup().await;
    let meta = t.get("/admin/api/meta", &[]).await.json();
    assert_eq!(meta["features"]["github"]["tokenConfigured"], true);

    let rel = t
        .admin(Method::GET, "/admin/api/github/releases?repo=o/r", None)
        .await;
    assert_eq!(rel.status, StatusCode::OK, "{:?}", rel.json());
    let rel = rel.json();
    assert_eq!(rel["items"][0]["version"], "1.0.0");
    assert_eq!(
        rel["items"][0]["assets"][0]["platformGuess"],
        "windows-x86_64"
    );
    assert_eq!(
        rel["items"][0]["assets"][1]["platformGuess"],
        "linux-x86_64"
    );

    let r = t
        .admin(
            Method::POST,
            "/admin/api/games/game/github-import",
            Some(json!({ "repo": "o/r", "assetId": 11, "tag": "v1.0.0", "platform": "windows-x86_64", "version": "1.0.0",
                          "title": "Erste Version", "changelog": "- neu", "publish": true })),
        )
        .await;
    assert_eq!(r.status, StatusCode::ACCEPTED, "{:?}", r.json());
    let job = t.wait_job(r.json()["job"]["id"].as_str().unwrap()).await;
    assert_eq!(job["status"], "succeeded", "{job}");
    assert_eq!(job["result"]["executable"], "Game.exe");

    {
        let seen = fake.seen.lock().unwrap();
        assert!(
            seen.api_auth
                .iter()
                .all(|a| a.as_deref() == Some("Bearer ghp_testtoken")),
            "{:?}",
            seen.api_auth
        );
        assert_eq!(
            seen.cdn_auth,
            vec![None],
            "Token darf nicht an den Redirect-Host gehen"
        );
    }

    let m: GameManifest =
        serde_json::from_slice(&t.get("/games/game/manifest.json", &[]).await.body).unwrap();
    m.validate().unwrap();
    assert_eq!(m.latest.as_deref(), Some("1.0.0"));
    assert_eq!(m.versions[0].title.as_deref(), Some("Erste Version"));
    assert_eq!(m.versions[0].builds[0].files.len(), 2);

    // Release-Liste zeigt den Import, zweiter Import → 409
    let rel = t
        .admin(Method::GET, "/admin/api/github/releases?repo=o/r", None)
        .await
        .json();
    assert_eq!(rel["items"][0]["imported"][0]["version"], "1.0.0");
    let r = t
        .admin(Method::POST, "/admin/api/games/game/github-import", Some(json!({ "repo": "o/r", "assetId": 11, "platform": "windows-x86_64", "version": "1.0.0" })))
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);

    // Falscher Digest → Job schlägt fehl
    *fake.digest.lock().unwrap() = format!("sha256:{}", "0".repeat(64));
    let r = t
        .admin(Method::POST, "/admin/api/games/game/github-import", Some(json!({ "repo": "o/r", "assetId": 11, "platform": "windows-x86_64", "version": "1.0.1" })))
        .await;
    let job = t.wait_job(r.json()["job"]["id"].as_str().unwrap()).await;
    assert_eq!(job["status"], "failed");
    assert_eq!(job["error"]["code"], "digest_mismatch");
    let v = t
        .admin(Method::GET, "/admin/api/games/game/versions/1.0.1", None)
        .await;
    assert_eq!(
        v.status,
        StatusCode::NOT_FOUND,
        "fehlgeschlagener Import legt keine Version an"
    );

    // Unbekanntes Repo
    let r = t
        .admin(
            Method::GET,
            "/admin/api/github/releases?repo=o/unknown",
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    let r = t
        .admin(
            Method::GET,
            "/admin/api/github/releases?repo=nonsense",
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn auto_import_polling_with_etag() {
    let (t, fake) = setup().await;
    let zip_len = fake.zip.len();
    let link = t
        .admin(
            Method::POST,
            "/admin/api/github/links",
            Some(json!({ "gameId": "game", "repo": "o/r", "assetPattern": "*-windows.zip", "platform": "windows-x86_64", "prereleasesAsBeta": true })),
        )
        .await;
    assert_eq!(link.status, StatusCode::CREATED, "{:?}", link.json());
    let id = link.json()["id"].as_str().unwrap().to_string();

    // Asset-Metadaten ohne Digest (älteres GitHub-Verhalten)
    *fake.digest.lock().unwrap() = String::new();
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

    // Neues Pre-Release + neues stabiles Release
    *fake.releases.lock().unwrap() = json!([
        release(3, "v1.2.0-beta.1", true, 31, zip_len),
        release(2, "v1.1.0", false, 21, zip_len),
        release(1, "v1.0.0", false, 11, zip_len),
    ]);
    let r = t
        .admin(
            Method::POST,
            &format!("/admin/api/github/links/{id}/poll"),
            None,
        )
        .await
        .json();
    let jobs: Vec<String> = r["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|j| j["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(jobs.len(), 2, "{r}");
    for j in &jobs {
        assert_eq!(t.wait_job(j).await["status"], "succeeded");
    }
    let m: GameManifest =
        serde_json::from_slice(&t.get("/games/game/manifest.json", &[]).await.body).unwrap();
    let versions: Vec<(&str, &str)> = m
        .versions
        .iter()
        .map(|v| (v.version.as_str(), v.channel.as_str()))
        .collect();
    assert!(
        versions.contains(&("1.2.0-beta.1", "beta")) && versions.contains(&("1.1.0", "stable")),
        "{versions:?}"
    );
    assert_eq!(m.latest.as_deref(), Some("1.1.0"));

    // Nichts Neues → keine Jobs; ETag wird beim Hintergrund-Poll genutzt
    let r = t
        .admin(
            Method::POST,
            &format!("/admin/api/github/links/{id}/poll"),
            None,
        )
        .await
        .json();
    assert_eq!(r["jobs"], json!([]));
    assert_eq!(r["link"]["lastPollStatus"], "ok");
    let last = r["link"]["lastImportedTag"].as_str().unwrap();
    assert!(last == "v1.2.0-beta.1" || last == "v1.1.0", "{last}");
    let links = t
        .admin(Method::GET, "/admin/api/github/links?gameId=game", None)
        .await
        .json();
    assert_eq!(links["items"].as_array().unwrap().len(), 1);

    // Verknüpfung bearbeiten / löschen
    let r = t
        .admin(
            Method::PATCH,
            &format!("/admin/api/github/links/{id}"),
            Some(json!({ "autoImport": false, "platform": "nope" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let r = t
        .admin(
            Method::PATCH,
            &format!("/admin/api/github/links/{id}"),
            Some(json!({ "autoImport": false })),
        )
        .await;
    assert_eq!(r.json()["autoImport"], false);
    assert_eq!(
        t.admin(
            Method::DELETE,
            &format!("/admin/api/github/links/{id}"),
            None
        )
        .await
        .status,
        StatusCode::NO_CONTENT
    );
}

fn sign(secret: &str, body: &[u8]) -> String {
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

#[tokio::test]
async fn webhook_signature_and_release_event() {
    let (t, fake) = setup().await;
    *fake.digest.lock().unwrap() = format!("sha256:{}", sha(&fake.zip));
    t.admin(
        Method::POST,
        "/admin/api/github/links",
        Some(json!({ "gameId": "game", "repo": "o/r", "assetPattern": "*-windows.zip", "platform": "windows-x86_64" })),
    )
    .await;
    let payload = json!({
        "action": "published",
        "release": release(5, "v2.0.0", false, 11, fake.zip.len()),
        "repository": { "full_name": "O/R" }
    })
    .to_string();

    let post = |sig: Option<String>, event: &'static str, body: String| {
        let t = &t;
        async move {
            let mut h: Vec<(&str, String)> = vec![
                ("x-github-event", event.to_string()),
                ("content-type", "application/json".into()),
            ];
            if let Some(s) = sig {
                h.push(("x-hub-signature-256", s));
            }
            let hr: Vec<(&str, &str)> = h.iter().map(|(k, v)| (*k, v.as_str())).collect();
            t.request(Method::POST, "/hooks/github", Some(Body::from(body)), &hr)
                .await
        }
    };

    let r = post(None, "release", payload.clone()).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    let r = post(
        Some(sign("falsch", payload.as_bytes())),
        "release",
        payload.clone(),
    )
    .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.json()["error"]["code"], "invalid_signature");
    let ping = json!({ "zen": "Keep it logically awesome." }).to_string();
    let r = post(Some(sign("webhook-secret", ping.as_bytes())), "ping", ping).await;
    assert_eq!(r.status, StatusCode::OK);

    let r = post(
        Some(sign("webhook-secret", payload.as_bytes())),
        "release",
        payload.clone(),
    )
    .await;
    assert_eq!(r.status, StatusCode::ACCEPTED, "{:?}", r.json());
    let jobs = r.json()["jobs"].as_array().unwrap().clone();
    assert_eq!(jobs.len(), 1);
    let job = t.wait_job(jobs[0].as_str().unwrap()).await;
    assert_eq!(job["status"], "succeeded", "{job}");
    assert_eq!(job["version"], "2.0.0");
    // Nochmal derselbe Webhook → kein Doppel-Import
    let r = post(
        Some(sign("webhook-secret", payload.as_bytes())),
        "release",
        payload,
    )
    .await;
    assert_eq!(r.json()["jobs"], json!([]));
}

/// Echter Import aus dem privaten Test-Repo. Läuft nur mit
/// `VIBE_GITHUB_IT=1 GITHUB_TOKEN=… cargo test -p vibe-source-host --test github -- --ignored`.
#[tokio::test]
#[ignore]
async fn real_github_import_salzwind() {
    if std::env::var("VIBE_GITHUB_IT").as_deref() != Ok("1") {
        eprintln!("VIBE_GITHUB_IT nicht gesetzt – übersprungen");
        return;
    }
    let token = std::env::var("GITHUB_TOKEN").expect("GITHUB_TOKEN");
    let mut t = TestHost::with(
        move |c| c.github_token = Some(token),
        SourceHostOptions::default(),
    )
    .await;
    t.login().await;
    t.admin(
        Method::POST,
        "/admin/api/games",
        Some(json!({ "id": "salzwind", "title": "Salzwind", "visibility": "public" })),
    )
    .await;
    let rel = t
        .admin(
            Method::GET,
            "/admin/api/github/releases?repo=vibec-studios/salzwind",
            None,
        )
        .await
        .json();
    let r = rel["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["tag"] == "v0.3.0")
        .expect("v0.3.0")
        .clone();
    let asset = r["assets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == "Salzwind-windows.zip")
        .expect("Asset")
        .clone();
    let res = t
        .admin(
            Method::POST,
            "/admin/api/games/salzwind/github-import",
            Some(json!({ "repo": "vibec-studios/salzwind", "assetId": asset["id"], "tag": "v0.3.0", "platform": "windows-x86_64",
                          "version": r["version"], "title": r["name"], "changelog": r["body"], "publish": true })),
        )
        .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{:?}", res.json());
    let job = t.wait_job(res.json()["job"]["id"].as_str().unwrap()).await;
    assert_eq!(job["status"], "succeeded", "{job}");
    let m: GameManifest =
        serde_json::from_slice(&t.get("/games/salzwind/manifest.json", &[]).await.body).unwrap();
    m.validate().unwrap();
    let b = &m.versions[0].builds[0];
    assert_eq!(b.launch.executable, "Salzwind.exe");
    let exe = b.files.iter().find(|f| f.path == "Salzwind.exe").unwrap();
    let part = t
        .get(&format!("/files/{}", exe.sha256), &[("range", "bytes=0-1")])
        .await;
    assert_eq!(part.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(&part.body[..], b"MZ");
    eprintln!(
        "Salzwind importiert: {} Dateien, {} Bytes",
        b.files.len(),
        b.size
    );
}
