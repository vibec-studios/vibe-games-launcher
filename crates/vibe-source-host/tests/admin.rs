//! Admin-Anmeldung, CSRF, Rate-Limit, TOTP, Admins, Host-Erweiterungen (require_admin, merge, SPA).

mod common;

use axum::body::Body;
use axum::extract::State;
use axum::http::{Method, StatusCode};
use axum::routing::get;
use axum::{Json, Router};
use common::*;
use serde_json::{json, Value};
use vibe_source_host::{AdminSession, SourceHostOptions};

async fn login_raw(t: &TestHost, user: &str, pass: &str, totp: Option<&str>) -> Resp {
    let mut body = json!({ "username": user, "password": pass });
    if let Some(c) = totp {
        body["totp"] = json!(c);
    }
    t.request(
        Method::POST,
        "/admin/api/auth/login",
        Some(Body::from(body.to_string())),
        &[("x-vibe-admin", "1"), ("content-type", "application/json")],
    )
    .await
}

#[tokio::test]
async fn login_csrf_and_sessions() {
    let mut t = TestHost::new().await;
    // Ohne CSRF-Header
    let r = t
        .request(
            Method::POST,
            "/admin/api/auth/login",
            Some(Body::from(
                json!({ "username": ADMIN_USER, "password": ADMIN_PASS }).to_string(),
            )),
            &[("content-type", "application/json")],
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.json()["error"]["code"], "csrf_failed");
    // Falsches Passwort / unbekannter Nutzer: gleiche Antwort
    let a = login_raw(&t, ADMIN_USER, "falsch-falsch", None).await;
    let b = login_raw(&t, "niemand", "falsch-falsch", None).await;
    assert_eq!(a.status, StatusCode::UNAUTHORIZED);
    assert_eq!(a.json(), b.json());
    // Ohne Sitzung
    let r = t.get("/admin/api/games", &[]).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.json()["error"]["code"], "auth_required");
    t.login().await;
    let me = t.admin(Method::GET, "/admin/api/auth/me", None).await;
    assert_eq!(me.json()["admin"]["username"], ADMIN_USER);
    assert_eq!(me.json()["admin"]["totpEnabled"], false);
    // Mutierend ohne CSRF-Header trotz Sitzung
    let r = t
        .request(
            Method::POST,
            "/admin/api/games",
            Some(Body::from(json!({ "id": "x", "title": "X" }).to_string())),
            &[
                ("cookie", &t.cookie_header()),
                ("content-type", "application/json"),
            ],
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    // Sicherheits-Header
    let r = t.admin(Method::GET, "/admin/api/overview", None).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.header("cache-control"), Some("no-store"));
    assert!(r
        .header("content-security-policy")
        .unwrap()
        .contains("frame-ancestors 'none'"));
    assert!(
        r.header("access-control-allow-origin").is_none(),
        "Admin-API ohne CORS"
    );
    // Logout beendet die Sitzung
    let r = t.admin(Method::POST, "/admin/api/auth/logout", None).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert!(r.header("set-cookie").unwrap().contains("Max-Age=0"));
    assert_eq!(
        t.admin(Method::GET, "/admin/api/auth/me", None)
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    // Audit-Log
    t.login().await;
    let audit = t
        .admin(Method::GET, "/admin/api/audit?limit=50", None)
        .await
        .json();
    let actions: Vec<&str> = audit["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["action"].as_str().unwrap())
        .collect();
    assert!(
        actions.contains(&"auth.login")
            && actions.contains(&"auth.login_failed")
            && actions.contains(&"auth.logout")
    );
}

#[tokio::test]
async fn login_rate_limit() {
    let t = TestHost::new().await;
    for _ in 0..10 {
        assert_eq!(
            login_raw(&t, ADMIN_USER, "falsch-falsch", None)
                .await
                .status,
            StatusCode::UNAUTHORIZED
        );
    }
    let r = login_raw(&t, ADMIN_USER, ADMIN_PASS, None).await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(r.json()["error"]["code"], "rate_limited");
    assert!(r.header("retry-after").unwrap().parse::<u64>().unwrap() > 0);
}

#[tokio::test]
async fn totp_flow_and_password_change() {
    let mut t = TestHost::new().await;
    t.login().await;
    let setup = t
        .admin(Method::POST, "/admin/api/auth/totp/setup", None)
        .await
        .json();
    assert!(setup["qrPng"]
        .as_str()
        .unwrap()
        .starts_with("data:image/png;base64,"));
    assert!(setup["otpauthUrl"]
        .as_str()
        .unwrap()
        .starts_with("otpauth://totp/"));
    let secret = setup["secret"].as_str().unwrap().to_string();
    let totp = totp_rs::TOTP::new(
        totp_rs::Algorithm::SHA1,
        6,
        1,
        30,
        totp_rs::Secret::Encoded(secret).to_bytes().unwrap(),
        Some("Vibe Source".into()),
        ADMIN_USER.into(),
    )
    .unwrap();
    let r = t
        .admin(
            Method::POST,
            "/admin/api/auth/totp/enable",
            Some(json!({ "code": "000000" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let code = totp.generate_current().unwrap();
    let r = t
        .admin(
            Method::POST,
            "/admin/api/auth/totp/enable",
            Some(json!({ "code": code })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
    assert_eq!(r.json()["admin"]["totpEnabled"], true);

    // Login braucht jetzt den Code
    let r = login_raw(&t, ADMIN_USER, ADMIN_PASS, None).await;
    assert_eq!(
        (r.status, r.json()["error"]["code"].as_str()),
        (StatusCode::UNAUTHORIZED, Some("totp_required"))
    );
    let r = login_raw(&t, ADMIN_USER, ADMIN_PASS, Some("123456")).await;
    assert_eq!(r.json()["error"]["code"], "invalid_totp");
    // Derselbe Code wie beim Aktivieren ist verbraucht → nächster Zeitschritt
    let next = totp.generate(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 30,
    );
    let r = login_raw(&t, ADMIN_USER, ADMIN_PASS, Some(&next)).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());

    // Passwort ändern
    let r = t
        .admin(
            Method::POST,
            "/admin/api/auth/password",
            Some(json!({ "currentPassword": "falsch", "newPassword": "neues-passwort-123" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    let r = t
        .admin(
            Method::POST,
            "/admin/api/auth/password",
            Some(json!({ "currentPassword": ADMIN_PASS, "newPassword": "kurz" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let r = t
        .admin(
            Method::POST,
            "/admin/api/auth/password",
            Some(json!({ "currentPassword": ADMIN_PASS, "newPassword": "neues-passwort-123" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    // Aktuelle Sitzung bleibt gültig
    assert_eq!(
        t.admin(Method::GET, "/admin/api/auth/me", None)
            .await
            .status,
        StatusCode::OK
    );
    // 2FA deaktivieren
    let r = t
        .admin(
            Method::POST,
            "/admin/api/auth/totp/disable",
            Some(json!({ "password": "neues-passwort-123" })),
        )
        .await;
    assert_eq!(r.json()["admin"]["totpEnabled"], false);
}

#[tokio::test]
async fn admin_management() {
    let mut t = TestHost::new().await;
    t.login().await;
    let r = t
        .admin(
            Method::POST,
            "/admin/api/admins",
            Some(json!({ "username": "zweiter", "password": "zweites-passwort" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED);
    let id = r.json()["id"].as_str().unwrap().to_string();
    let r = t
        .admin(
            Method::POST,
            "/admin/api/admins",
            Some(json!({ "username": "Zweiter", "password": "zweites-passwort" })),
        )
        .await;
    assert_eq!(
        r.status,
        StatusCode::CONFLICT,
        "Nutzername ohne Groß-/Kleinschreibung eindeutig"
    );
    assert_eq!(
        login_raw(&t, "zweiter", "zweites-passwort", None)
            .await
            .status,
        StatusCode::OK
    );
    let me = t
        .admin(Method::GET, "/admin/api/auth/me", None)
        .await
        .json()["admin"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let r = t
        .admin(Method::DELETE, &format!("/admin/api/admins/{me}"), None)
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let r = t
        .admin(
            Method::POST,
            &format!("/admin/api/admins/{id}/password"),
            Some(json!({ "newPassword": "zurueckgesetzt-1" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert_eq!(
        login_raw(&t, "zweiter", "zweites-passwort", None)
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    let r = t
        .admin(Method::DELETE, &format!("/admin/api/admins/{id}"), None)
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    let list = t.admin(Method::GET, "/admin/api/admins", None).await.json();
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    assert_eq!(list["items"][0]["isSelf"], true);
}

#[tokio::test]
async fn no_bootstrap_with_short_password() {
    let t = TestHost::with(
        |c| c.admin_password = Some("kurz".into()),
        SourceHostOptions::default(),
    )
    .await;
    assert_eq!(
        login_raw(&t, ADMIN_USER, "kurz", None).await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[derive(Clone)]
struct BackendState {
    name: &'static str,
}

async fn list_users(State(s): State<BackendState>, admin: AdminSession) -> Json<Value> {
    Json(json!({ "items": [], "total": 0, "by": admin.username, "host": s.name }))
}

#[tokio::test]
async fn host_extension_points() {
    let mut features = serde_json::Map::new();
    features.insert("users".into(), json!(true));
    let mut t = TestHost::with_extra(
        |_| {},
        SourceHostOptions {
            features,
            product: "henny-backend".into(),
            ..Default::default()
        },
        |host| {
            let users = Router::new()
                .route("/admin/api/users", get(list_users).post(list_users))
                .route_layer(host.require_admin())
                .with_state(BackendState { name: "backend" });
            let api = Router::new()
                .route("/api/v1/me", get(|| async { Json(json!({ "ok": true })) }))
                .route(
                    "/.well-known/jwks.json",
                    get(|| async { Json(json!({ "keys": [] })) }),
                );
            users.merge(api)
        },
    )
    .await;

    let meta = t.get("/admin/api/meta", &[]).await.json();
    assert_eq!(meta["product"], "henny-backend");
    assert_eq!(meta["features"]["users"], true);
    assert_eq!(meta["features"]["accessKeys"], true);

    // Eigene Routen werden nicht vom SPA-Fallback verschluckt
    assert_eq!(t.get("/api/v1/me", &[]).await.json()["ok"], true);
    assert_eq!(
        t.get("/.well-known/jwks.json", &[]).await.json()["keys"],
        json!([])
    );
    let r = t.get("/api/v1/unbekannt", &[]).await;
    assert_eq!(
        (r.status, r.json()["error"]["code"].as_str()),
        (StatusCode::NOT_FOUND, Some("not_found"))
    );
    let r = t.get("/admin/api/unbekannt", &[]).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert!(content_type_json(&r));

    // Admin-Schutz der Host-Route
    assert_eq!(
        t.get("/admin/api/users", &[]).await.status,
        StatusCode::UNAUTHORIZED
    );
    t.login().await;
    let r = t.admin(Method::GET, "/admin/api/users", None).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json()["by"], ADMIN_USER);
    assert_eq!(r.json()["host"], "backend");
    // CSRF auch für Host-Routen
    let r = t
        .request(
            Method::POST,
            "/admin/api/users",
            None,
            &[("cookie", &t.cookie_header())],
        )
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);

    // SPA: /admin/… liefert die UI (hier Platzhalter) mit CSP
    let r = t.get("/admin/games/salzwind", &[]).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.header("content-type").unwrap().starts_with("text/html"));
    assert!(r.header("content-security-policy").is_some());
    assert_eq!(r.header("x-frame-options"), Some("DENY"));
    assert_eq!(
        t.get("/admin", &[]).await.status,
        StatusCode::PERMANENT_REDIRECT
    );
    let r = t.get("/health", &[]).await;
    assert_eq!(r.json()["status"], "ok");
}

#[tokio::test]
async fn admin_ui_from_directory() {
    let ui = tempfile::tempdir().unwrap();
    std::fs::write(
        ui.path().join("index.html"),
        "<!doctype html><title>UI</title>",
    )
    .unwrap();
    std::fs::create_dir_all(ui.path().join("assets")).unwrap();
    std::fs::write(
        ui.path().join("assets").join("app-123.js"),
        "console.log(1)",
    )
    .unwrap();
    let dir = ui.path().to_path_buf();
    let t = TestHost::with(
        move |c| c.admin_ui_dir = Some(dir),
        SourceHostOptions::default(),
    )
    .await;
    let r = t.get("/admin/", &[]).await;
    assert_eq!(&r.body[..], b"<!doctype html><title>UI</title>");
    let r = t.get("/admin/settings", &[]).await;
    assert_eq!(&r.body[..], b"<!doctype html><title>UI</title>");
    let r = t.get("/admin/assets/app-123.js", &[]).await;
    assert!(r.header("content-type").unwrap().contains("javascript"));
    assert!(r.header("cache-control").unwrap().contains("immutable"));
    assert_eq!(
        t.get("/admin/assets/missing.js", &[]).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        t.get("/admin/..%2F..%2Fsource.db", &[]).await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn versions_and_builds_crud() {
    let mut t = TestHost::new().await;
    t.login().await;
    t.game_with_version("g", "1.0.0").await;
    let job = t
        .import_zip(
            "g",
            "1.0.0",
            "windows-x86_64",
            &make_zip(&[("Game.exe", b"MZ"), ("Editor.exe", b"MZMZ")]),
        )
        .await;
    let build_id = job["result"]["buildId"]
        .as_i64()
        .unwrap_or_else(|| panic!("{job}"));
    // Startkonfiguration bearbeiten
    let r = t
        .admin(
            Method::PATCH,
            &format!("/admin/api/builds/{build_id}"),
            Some(json!({ "launch": { "executable": "Editor.exe", "args": ["--fullscreen"], "workingDir": ".", "env": { "A": "1" } } })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
    assert_eq!(r.json()["launch"]["args"], json!(["--fullscreen"]));
    let r = t
        .admin(
            Method::PATCH,
            &format!("/admin/api/builds/{build_id}"),
            Some(json!({ "launch": { "executable": "fehlt.exe" } })),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    // Version umbenennen, Kanal, unveröffentlichen
    let r = t
        .admin(
            Method::PATCH,
            "/admin/api/games/g/versions/1.0.0",
            Some(json!({ "version": "1.0.1", "channel": "beta", "title": "Neu" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
    assert_eq!(r.json()["version"], "1.0.1");
    let versions = t
        .admin(Method::GET, "/admin/api/games/g/versions", None)
        .await
        .json();
    assert_eq!(versions["items"][0]["builds"][0]["fileCount"], 2);
    assert_eq!(
        versions["items"][0]["isLatest"], false,
        "Beta ist nicht latest"
    );
    let r = t
        .admin(
            Method::POST,
            "/admin/api/games/g/versions",
            Some(json!({ "version": "1.0.1" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    let r = t
        .admin(
            Method::POST,
            "/admin/api/games/g/versions",
            Some(json!({ "version": "v 1" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    // Dateiliste + Blob-Download
    let b = t
        .admin(Method::GET, &format!("/admin/api/builds/{build_id}"), None)
        .await
        .json();
    let f = b["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"] == "Game.exe")
        .unwrap()
        .clone();
    let r = t
        .get(
            &format!(
                "/admin/api/blobs/{}?filename=Game.exe",
                f["sha256"].as_str().unwrap()
            ),
            &[("cookie", &t.cookie_header())],
        )
        .await;
    assert_eq!(&r.body[..], b"MZ");
    assert!(r
        .header("content-disposition")
        .unwrap()
        .contains("Game.exe"));
    // Job-Liste
    let jobs = t
        .admin(Method::GET, "/admin/api/jobs?gameId=g", None)
        .await
        .json();
    assert_eq!(jobs["total"], 1);
    // Löschen
    assert_eq!(
        t.admin(Method::DELETE, "/admin/api/games/g/versions/1.0.1", None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        t.admin(Method::GET, &format!("/admin/api/builds/{build_id}"), None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    // Galerie-Reihenfolge
    let a = t
        .admin_raw(Method::POST, "/admin/api/media", png(10, 10))
        .await
        .json();
    let b2 = t
        .admin_raw(Method::POST, "/admin/api/media", png(12, 12))
        .await
        .json();
    let ia = t
        .admin(
            Method::POST,
            "/admin/api/games/g/gallery",
            Some(json!({ "mediaId": a["id"] })),
        )
        .await
        .json();
    let ib = t
        .admin(
            Method::POST,
            "/admin/api/games/g/gallery",
            Some(json!({ "mediaId": b2["id"], "caption": "B" })),
        )
        .await
        .json();
    let r = t
        .admin(
            Method::PUT,
            "/admin/api/games/g/gallery",
            Some(json!({ "order": [ib["id"], ia["id"]] })),
        )
        .await
        .json();
    assert_eq!(r["items"][0]["caption"], "B");
    let r = t
        .admin(
            Method::PATCH,
            &format!("/admin/api/games/g/gallery/{}", ia["id"].as_str().unwrap()),
            Some(json!({ "caption": "A" })),
        )
        .await;
    assert_eq!(r.json()["caption"], "A");
    assert_eq!(
        t.admin(
            Method::DELETE,
            &format!("/admin/api/games/g/gallery/{}", ia["id"].as_str().unwrap()),
            None
        )
        .await
        .status,
        StatusCode::NO_CONTENT
    );
    let g = t
        .admin(Method::GET, "/admin/api/games/g", None)
        .await
        .json();
    assert_eq!(g["gallery"].as_array().unwrap().len(), 1);
    // Übersicht
    let o = t
        .admin(Method::GET, "/admin/api/overview", None)
        .await
        .json();
    assert_eq!(o["games"]["total"], 1);
    assert_eq!(
        t.admin(Method::DELETE, "/admin/api/games/g", None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
}

/// Die Admin-UI braucht `launch.args`/`env` auch dann, wenn sie leer sind.
#[tokio::test]
async fn launch_config_is_complete() {
    let mut t = TestHost::new().await;
    t.login().await;
    t.game_with_version("g", "1.0.0").await;
    let job = t
        .import_zip(
            "g",
            "1.0.0",
            "windows-x86_64",
            &make_zip(&[("G.exe", b"MZ")]),
        )
        .await;
    let expected = json!({ "executable": "G.exe", "args": [], "workingDir": null, "env": {} });
    let versions = t
        .admin(Method::GET, "/admin/api/games/g/versions", None)
        .await
        .json();
    assert_eq!(versions["items"][0]["builds"][0]["launch"], expected);
    let b = t
        .admin(
            Method::GET,
            &format!("/admin/api/builds/{}", job["result"]["buildId"]),
            None,
        )
        .await
        .json();
    assert_eq!(b["launch"], expected);
}

#[tokio::test]
async fn upload_updates() {
    let mut t = TestHost::new().await;
    t.login().await;
    t.game_with_version("g", "1.0.0").await;
    let job = t
        .import_zip(
            "g",
            "1.0.0",
            "windows-x86_64",
            &make_zip(&[
                ("Spiel.exe", b"MZ1"),
                ("data/a.pck", b"a1"),
                ("data/b.pck", b"b1"),
            ]),
        )
        .await;
    let base = job["result"]["buildId"].as_i64().unwrap();
    t.admin(
        Method::PATCH,
        &format!("/admin/api/builds/{base}"),
        Some(json!({ "launch": { "executable": "Spiel.exe", "args": ["--x"] } })),
    )
    .await;

    let files = |b: &serde_json::Value| -> Vec<(String, String)> {
        b["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                (
                    f["path"].as_str().unwrap().to_string(),
                    f["sha256"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    };
    let run = async |version: &str, body: serde_json::Value| {
        let r = t
            .admin(
                Method::POST,
                &format!("/admin/api/games/g/versions/{version}/builds"),
                Some(body),
            )
            .await;
        assert_eq!(r.status, StatusCode::ACCEPTED, "{:?}", r.json());
        let job = t.wait_job(r.json()["job"]["id"].as_str().unwrap()).await;
        assert_eq!(job["status"], "succeeded", "{job}");
        t.admin(
            Method::GET,
            &format!("/admin/api/builds/{}", job["result"]["buildId"]),
            None,
        )
        .await
        .json()
    };

    // Einzelne Dateien auf Basis der Vorversion (eine ersetzt, eine neu, eine leer)
    let u1 = t.upload("build", "A.pck", b"a2", 1024).await;
    let u2 = t.upload("build", "neu.txt", b"neu", 1024).await;
    let u3 = t.upload("build", ".gdignore", b"", 1024).await;
    let body = json!({
        "platform": "windows-x86_64",
        "baseBuildId": base,
        "source": { "type": "uploads", "files": [
            { "uploadId": u1["id"], "path": "data/A.pck" },
            { "uploadId": u2["id"], "path": "neu.txt" },
            { "uploadId": u3["id"], "path": "data/.gdignore" },
        ] },
        "createVersion": { "changelog": "- Fix", "publish": true, "releasedAt": "2099-01-01T00:00:00Z" },
    });
    let b = run("1.0.1", body.clone()).await;
    assert_eq!(
        files(&b),
        vec![
            ("Spiel.exe".into(), sha(b"MZ1")),
            ("data/.gdignore".into(), sha(b"")),
            ("data/a.pck".into(), sha(b"a2")),
            ("data/b.pck".into(), sha(b"b1")),
            ("neu.txt".into(), sha(b"neu")),
        ]
    );
    assert_eq!(b["launch"]["args"], json!(["--x"]));
    let v = t
        .admin(Method::GET, "/admin/api/games/g/versions/1.0.1", None)
        .await
        .json();
    assert_eq!(v["isLatest"], true);
    assert_eq!(v["changelog"], "- Fix");

    // Version gibt es jetzt schon
    let r = t
        .admin(
            Method::POST,
            "/admin/api/games/g/versions/1.0.1/builds",
            Some(body),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);

    // ZIP mit nur einem Ordner als Teil-Update
    let z = t
        .upload(
            "build",
            "patch.zip",
            &make_zip(&[("data/b.pck", b"b3")]),
            1024,
        )
        .await;
    let b = run(
        "1.0.2",
        json!({
            "platform": "windows-x86_64",
            "baseBuildId": b["id"],
            "source": { "type": "upload", "uploadId": z["id"] },
            "createVersion": {},
        }),
    )
    .await;
    assert_eq!(b["fileCount"], 5);
    assert!(files(&b).contains(&("data/b.pck".into(), sha(b"b3"))));
    let v = t
        .admin(Method::GET, "/admin/api/games/g/versions/1.0.2", None)
        .await
        .json();
    assert_eq!(v["published"], false);

    // Ganzes Spiel: nur die neuen Dateien, Startkonfiguration bleibt
    let z = t
        .upload(
            "build",
            "voll.zip",
            &make_zip(&[("Spiel/Spiel.exe", b"MZ4"), ("Spiel/Aaa.exe", b"MZ")]),
            1024,
        )
        .await;
    let full = run(
        "2.0.0",
        json!({
            "platform": "windows-x86_64",
            "source": { "type": "upload", "uploadId": z["id"] },
            "createVersion": { "publish": true },
        }),
    )
    .await;
    assert_eq!(full["fileCount"], 2);
    assert_eq!(full["launch"]["executable"], "Spiel.exe");
    assert_eq!(full["launch"]["args"], json!(["--x"]));

    // Ungültig: Pfad nach außen, falsche Plattform – und es entsteht keine leere Version
    for (path, platform) in [("../x", "windows-x86_64"), ("x", "linux-x86_64")] {
        let u = t.upload("build", "x", b"x", 1024).await;
        let r = t
            .admin(
                Method::POST,
                "/admin/api/games/g/versions/1.0.3/builds",
                Some(json!({
                    "platform": platform,
                    "baseBuildId": base,
                    "source": { "type": "uploads", "files": [{ "uploadId": u["id"], "path": path }] },
                    "createVersion": {},
                })),
            )
            .await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{:?}", r.json());
    }
    let r = t
        .admin(Method::GET, "/admin/api/games/g/versions/1.0.3", None)
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
}
