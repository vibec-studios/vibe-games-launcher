//! Download-Speicher gegen einen kleinen S3-Nachbau.

mod common;

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use axum::Router;
use common::{make_zip, sha, TestHost};
use serde_json::{json, Value};
use vibe_source_host::{CdnConfig, DownloadAuthMode, SourceHostOptions};

#[derive(Default)]
struct S3 {
    objects: Mutex<BTreeMap<String, Vec<u8>>>,
    parts: Mutex<BTreeMap<u32, Vec<u8>>>,
    down: AtomicBool,
}

async fn s3(
    State(s): State<Arc<S3>>,
    path: Option<Path<String>>,
    Query(q): Query<HashMap<String, String>>,
    method: Method,
    body: Bytes,
) -> Response {
    if s.down.load(Ordering::SeqCst) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let key = path.map(|p| p.0).unwrap_or_default();
    let mut objects = s.objects.lock().unwrap();
    let etag = [
        ("etag", "\"x\""),
        ("last-modified", "Tue, 08 Dec 2026 12:00:00 GMT"),
    ];
    if q.contains_key("list-type") {
        let items: String = objects
            .iter()
            .map(|(k, v)| format!("<Contents><Key>{k}</Key><LastModified>2026-12-08T12:00:00.000Z</LastModified><ETag>x</ETag><Size>{}</Size></Contents>", v.len()))
            .collect();
        return format!(
            "<ListBucketResult><IsTruncated>false</IsTruncated>{items}</ListBucketResult>"
        )
        .into_response();
    }
    match method {
        Method::POST if q.contains_key("uploads") => {
            s.parts.lock().unwrap().clear();
            "<InitiateMultipartUploadResult><UploadId>u</UploadId></InitiateMultipartUploadResult>"
                .into_response()
        }
        Method::PUT if q.contains_key("partNumber") => {
            s.parts
                .lock()
                .unwrap()
                .insert(q["partNumber"].parse().unwrap(), body.to_vec());
            etag.into_response()
        }
        Method::POST => {
            let data: Vec<u8> = std::mem::take(&mut *s.parts.lock().unwrap())
                .into_values()
                .flatten()
                .collect();
            objects.insert(key, data);
            "<CompleteMultipartUploadResult><ETag>x</ETag></CompleteMultipartUploadResult>"
                .into_response()
        }
        Method::PUT => {
            objects.insert(key, body.to_vec());
            etag.into_response()
        }
        Method::DELETE => {
            objects.remove(&key);
            StatusCode::NO_CONTENT.into_response()
        }
        _ => match objects.get(&key) {
            Some(v) => (etag, v.clone()).into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        },
    }
}

async fn start() -> (Arc<S3>, TestHost, String) {
    let fake = Arc::new(S3::default());
    let app = Router::new()
        .route("/bucket", any(s3))
        .route("/bucket/", any(s3))
        .route("/bucket/{*key}", any(s3))
        .layer(axum::extract::DefaultBodyLimit::disable())
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let ep = endpoint.clone();
    let mut t = TestHost::with(
        move |c| {
            c.cdn = Some(CdnConfig {
                endpoint: Some(ep),
                bucket: "bucket".into(),
                region: "auto".into(),
                access_key_id: "k".into(),
                secret_access_key: "s".into(),
                unused_grace_secs: 0,
            })
        },
        SourceHostOptions {
            download_auth: DownloadAuthMode::AccessKeys,
            ..Default::default()
        },
    )
    .await;
    t.login().await;
    (fake, t, endpoint)
}

impl S3 {
    fn has(&self, data: &[u8]) -> bool {
        let s = sha(data);
        self.objects
            .lock()
            .unwrap()
            .get(&format!("downloads/{}/{s}", &s[..2]))
            .map(Vec::as_slice)
            == Some(data)
    }
}

async fn wait(what: &str, mut f: impl FnMut() -> bool) {
    for _ in 0..200 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("Zeitüberschreitung: {what}");
}

async fn status(t: &TestHost) -> Value {
    t.admin(Method::GET, "/admin/api/storage", None)
        .await
        .json()["cdn"]
        .clone()
}

async fn wait_idle(t: &TestHost) -> Value {
    for _ in 0..200 {
        let s = status(t).await;
        let done = s["games"]
            .as_array()
            .unwrap()
            .iter()
            .all(|g| g["enabled"] != true || g["bytes"] == g["readyBytes"]);
        if s["healthy"] == true && s["uploading"] == false && done {
            return s;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("nicht fertig: {}", status(t).await);
}

async fn enable(t: &TestHost, game: &str, on: bool) {
    let r = t
        .admin(
            Method::PUT,
            &format!("/admin/api/storage/cdn/{game}"),
            Some(json!({ "enabled": on })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
}

#[tokio::test(flavor = "multi_thread")]
async fn newest_version_is_served_from_the_bucket() {
    let (fake, t, endpoint) = start().await;
    // unbekannte Dateien im eigenen Ordner verschwinden, fremde Ordner bleiben
    let junk = sha(b"junk");
    fake.objects
        .lock()
        .unwrap()
        .insert(format!("downloads/{}/{junk}", &junk[..2]), b"junk".to_vec());
    fake.objects
        .lock()
        .unwrap()
        .insert(format!("blobs/{}/{junk}", &junk[..2]), b"junk".to_vec());
    let big: Vec<u8> = (0..20_000_000u32)
        .map(|i| (i.wrapping_mul(2654435761) >> 24) as u8)
        .collect();
    for (game, exe) in [("a", b"exe-a-1"), ("b", b"exe-b-1")] {
        t.game_with_version(game, "1.0.0").await;
        let job = t
            .import_zip(
                game,
                "1.0.0",
                "windows-x86_64",
                &make_zip(&[("g.exe", exe), ("shared.dat", b"shared")]),
            )
            .await;
        assert_eq!(job["status"], "succeeded", "{job}");
    }
    let background = t.host.spawn_background();
    enable(&t, "a", true).await;
    let s = wait_idle(&t).await;
    assert!(
        fake.has(b"exe-a-1") && fake.has(b"shared") && !fake.has(b"exe-b-1"),
        "{s}"
    );
    wait("Unbekanntes gelöscht", || !fake.has(b"junk")).await;
    assert!(fake
        .objects
        .lock()
        .unwrap()
        .contains_key(&format!("blobs/{}/{junk}", &junk[..2])));

    // Umleitung nur für Dateien im Bucket; HEAD und Browser nicht
    let file = |d: &[u8]| format!("/files/{}", sha(d));
    let r = t.get(&file(b"exe-a-1"), &[]).await;
    assert_eq!(r.status, StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(r.header("cache-control"), Some("no-store"));
    let link = r.header("location").unwrap().to_string();
    assert!(
        link.starts_with(&format!("{endpoint}/bucket/downloads/"))
            && link.contains("X-Amz-Signature="),
        "{link}"
    );
    let r = t.get(&file(b"exe-b-1"), &[]).await;
    assert_eq!((r.status, &r.body[..]), (StatusCode::OK, &b"exe-b-1"[..]));
    let r = t.request(Method::HEAD, &file(b"shared"), None, &[]).await;
    assert_eq!(r.status, StatusCode::OK);
    let r = t
        .get(&file(b"shared"), &[("origin", "https://x.example")])
        .await;
    assert_eq!(r.status, StatusCode::OK);
    // Weiter hinten fortsetzen wird wieder umgeleitet, dieselbe Stelle noch einmal kommt von hier
    let r = t.get(&file(b"exe-a-1"), &[("range", "bytes=3-")]).await;
    assert_eq!(r.status, StatusCode::TEMPORARY_REDIRECT);
    let r = t.get(&file(b"exe-a-1"), &[("range", "bytes=3-")]).await;
    assert_eq!(
        (r.status, &r.body[..]),
        (StatusCode::PARTIAL_CONTENT, &b"-a-1"[..])
    );
    assert_eq!(t.get(&file(b"shared"), &[]).await.status, StatusCode::OK);

    // Eine neuere Beta ersetzt die stabile Version, Gemeinsames bleibt
    let r = t
        .admin(
            Method::POST,
            "/admin/api/games/a/versions",
            Some(json!({ "version": "1.1.0-beta", "channel": "beta", "published": true })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED);
    let job = t
        .import_zip(
            "a",
            "1.1.0-beta",
            "windows-x86_64",
            &make_zip(&[
                ("g.exe", b"exe-a-2"),
                ("shared.dat", b"shared"),
                ("big.pck", &big),
            ]),
        )
        .await;
    assert_eq!(job["status"], "succeeded", "{job}");
    wait("alte Version gelöscht", || !fake.has(b"exe-a-1")).await;
    let s = wait_idle(&t).await;
    assert!(
        fake.has(b"exe-a-2") && fake.has(b"shared") && fake.has(&big),
        "{s}"
    );
    assert_eq!(
        s["games"][0]["versions"],
        json!([{ "version": "1.1.0-beta", "channel": "beta", "platform": "windows-x86_64" }])
    );
    assert_eq!(s["bytes"], 7 + 6 + big.len());
    // Die stabile Version gibt es weiterhin, jetzt von hier
    let r = t.get(&file(b"exe-a-1"), &[]).await;
    assert_eq!((r.status, &r.body[..]), (StatusCode::OK, &b"exe-a-1"[..]));

    // Ausschalten leert den Bucket
    enable(&t, "a", false).await;
    wait("ausgeschaltet", || {
        !fake.has(b"exe-a-2") && !fake.has(b"shared") && !fake.has(&big)
    })
    .await;
    let r = t
        .admin(
            Method::PUT,
            "/admin/api/storage/cdn/gibtsnicht",
            Some(json!({ "enabled": true })),
        )
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    background.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn downloads_need_access_and_survive_an_outage() {
    let (fake, t, _) = start().await;
    t.game_with_version("a", "1.0.0").await;
    t.import_zip("a", "1.0.0", "any", &make_zip(&[("g.jar", b"jar")]))
        .await;
    enable(&t, "a", true).await;
    let path = format!("/files/{}", sha(b"jar"));

    // Speicher lehnt ab (z. B. Schlüssel gesperrt): alles kommt von hier
    fake.down.store(true, Ordering::SeqCst);
    let background = t.host.spawn_background();
    let mut s = status(&t).await;
    for _ in 0..200 {
        if s["error"].is_string() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        s = status(&t).await;
    }
    assert!(s["healthy"] == false && s["error"].is_string(), "{s}");
    assert_eq!(t.get(&path, &[]).await.status, StatusCode::OK);
    background.shutdown().await;
    fake.down.store(false, Ordering::SeqCst);

    // Ohne Anmeldung gibt es auch keinen Link
    let background = t.host.spawn_background();
    wait_idle(&t).await;
    let r = t
        .admin(
            Method::PATCH,
            "/admin/api/settings",
            Some(json!({ "authRequired": "downloads" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
    let r = t.get(&path, &[]).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert!(r.header("location").is_none());
    background.shutdown().await;
}

#[tokio::test]
async fn without_config_nothing_changes() {
    let mut t = TestHost::new().await;
    t.login().await;
    assert_eq!(status(&t).await, Value::Null);
}
