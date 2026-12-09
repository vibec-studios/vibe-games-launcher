//! Early-Access-Programme: Einladungen, Anfragen, Freischaltung und persönliches `source.json`.

mod common;

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Method, StatusCode};
use common::{make_zip, sha, TestHost};
use serde_json::{json, Value};
use vibe_source_host::{
    AuthRejection, DownloadAuth, DownloadAuthMode, DownloadAuthRequest, Principal,
    SourceHostOptions,
};
use vibe_source_protocol::{AuthMode, AuthRequired, SourceAuth};

/// Token = Nutzername (`alice`, `bob`, `carol`), alles andere ist ungültig.
struct NameAuth;

#[async_trait::async_trait]
impl DownloadAuth for NameAuth {
    async fn authenticate(&self, req: DownloadAuthRequest<'_>) -> Result<Principal, AuthRejection> {
        match req.token {
            "alice" | "bob" | "carol" => Ok(Principal {
                id: format!("id-{}", req.token),
                name: Some(req.token.to_string()),
            }),
            _ => Err(AuthRejection::invalid_token("unbekannt")),
        }
    }
}

async fn host() -> TestHost {
    let options = SourceHostOptions {
        download_auth: DownloadAuthMode::Custom(Arc::new(NameAuth)),
        auth_override: Some(SourceAuth {
            mode: AuthMode::Account,
            required: AuthRequired::Downloads,
            api: Some("api/v1".into()),
            registration: true,
            game_tokens: true,
            account_url: None,
        }),
        ..Default::default()
    };
    let mut t = TestHost::with(|_| {}, options).await;
    t.login().await;
    t
}

fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

async fn catalog_ids(t: &TestHost, token: Option<&str>) -> Vec<String> {
    let auth = token.map(bearer);
    let headers: Vec<(&str, &str)> = auth
        .as_deref()
        .map(|a| vec![("authorization", a)])
        .unwrap_or_default();
    let r = t.get("/source.json", &headers).await;
    assert_eq!(r.status, StatusCode::OK);
    r.json()["games"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["id"].as_str().unwrap().to_string())
        .collect()
}

async fn status_of(t: &TestHost, path: &str, token: Option<&str>) -> StatusCode {
    let auth = token.map(bearer);
    let headers: Vec<(&str, &str)> = auth
        .as_deref()
        .map(|a| vec![("authorization", a)])
        .unwrap_or_default();
    t.get(path, &headers).await.status
}

async fn ask(t: &TestHost, code: &str, token: &str, body: Option<Value>) -> (StatusCode, Value) {
    let auth = bearer(token);
    let mut h = vec![("authorization", auth.as_str())];
    let body = body.map(|b| {
        h.push(("content-type", "application/json"));
        Body::from(b.to_string())
    });
    let r = t
        .request(
            Method::POST,
            &format!("/api/early-access/invites/{code}/request"),
            body,
            &h,
        )
        .await;
    (r.status, r.json())
}

#[tokio::test]
async fn invite_request_approve_and_personal_catalog() {
    let t = host().await;
    t.game_with_version("open", "1.0.0").await;
    t.import_zip(
        "open",
        "1.0.0",
        "windows-x86_64",
        &make_zip(&[("o.exe", b"OPEN")]),
    )
    .await;
    t.game_with_version("secret", "0.1.0").await;
    t.import_zip(
        "secret",
        "0.1.0",
        "windows-x86_64",
        &make_zip(&[("s.exe", b"SECRET")]),
    )
    .await;
    let r = t
        .admin(
            Method::PATCH,
            "/admin/api/games/secret",
            Some(json!({ "visibility": "early_access" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());

    let manifest = "/games/secret/manifest.json";
    let file = format!("/files/{}", sha(b"SECRET"));

    // Ohne Freischaltung: nicht im Katalog, Manifest und Dateien gesperrt
    assert_eq!(catalog_ids(&t, None).await, ["open"]);
    assert_eq!(catalog_ids(&t, Some("alice")).await, ["open"]);
    assert_eq!(
        status_of(&t, manifest, None).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        status_of(&t, manifest, Some("alice")).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        status_of(&t, &file, Some("alice")).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        status_of(&t, &format!("/files/{}", sha(b"OPEN")), Some("alice")).await,
        StatusCode::OK
    );
    // Admins sehen alles
    let admin = t.admin(Method::GET, manifest, None).await;
    assert_eq!(admin.status, StatusCode::OK);
    assert_eq!(admin.json()["earlyAccess"], true);

    // Programm und Einladung
    let r = t
        .admin(
            Method::POST,
            "/admin/api/early-access",
            Some(json!({ "name": "Geheimtest", "description": "Erste Runde", "gameIds": ["secret"] })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.json());
    let program = r.json();
    let pid = program["id"].as_str().unwrap().to_string();
    assert_eq!(program["games"][0]["id"], "secret");
    assert_eq!(program["games"][0]["visibility"], "early_access");

    let r = t
        .admin(
            Method::POST,
            &format!("/admin/api/early-access/{pid}/invites"),
            Some(json!({ "label": "Discord" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.json());
    let invite = r.json();
    let code = invite["code"].as_str().unwrap().to_string();
    assert!(invite["url"]
        .as_str()
        .unwrap()
        .ends_with(&format!("/invite/{code}")));
    assert_eq!(invite["active"], true);

    // Einladungsseite und öffentliche Infos
    let page = t.get(&format!("/invite/{code}"), &[]).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.header("content-security-policy").is_some());
    assert!(String::from_utf8_lossy(&page.body).contains("invite.js"));
    assert_eq!(
        t.get("/invite/assets/invite.js", &[]).await.status,
        StatusCode::OK
    );
    let info = t
        .get(&format!("/api/early-access/invites/{code}"), &[])
        .await;
    assert_eq!(info.status, StatusCode::OK);
    let info = info.json();
    assert_eq!(info["program"]["name"], "Geheimtest");
    assert_eq!(info["games"][0]["title"], "Spiel secret");
    assert_eq!(info["active"], true);
    assert_eq!(
        t.get("/api/early-access/invites/gibtsnicht", &[])
            .await
            .status,
        StatusCode::NOT_FOUND
    );

    // Anfrage
    let status_path = format!("/api/early-access/invites/{code}/status");
    assert_eq!(
        status_of(&t, &status_path, None).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        status_of(&t, &status_path, Some("mallory")).await,
        StatusCode::UNAUTHORIZED
    );
    let r = t
        .get(&status_path, &[("authorization", "Bearer alice")])
        .await;
    assert_eq!(r.json()["status"], "none");
    let (s, v) = ask(
        &t,
        &code,
        "alice",
        Some(json!({ "message": "Ich teste gern" })),
    )
    .await;
    assert_eq!((s, v["status"].as_str()), (StatusCode::OK, Some("pending")));
    // doppelte Anfrage zählt nicht doppelt
    let (s, v) = ask(&t, &code, "alice", None).await;
    assert_eq!((s, v["status"].as_str()), (StatusCode::OK, Some("pending")));
    assert_eq!(catalog_ids(&t, Some("alice")).await, ["open"]);

    let list = t
        .admin(Method::GET, "/admin/api/early-access", None)
        .await
        .json();
    assert_eq!(list["pending"], 1);
    assert_eq!(list["programs"][0]["counts"]["pending"], 1);
    assert_eq!(list["programs"][0]["invites"][0]["uses"], 1);
    let overview = t
        .admin(Method::GET, "/admin/api/overview", None)
        .await
        .json();
    assert_eq!(overview["earlyAccess"]["pending"], 1);
    assert_eq!(overview["games"]["earlyAccess"], 1);
    let members = t
        .admin(
            Method::GET,
            &format!("/admin/api/early-access/{pid}/members?status=pending"),
            None,
        )
        .await
        .json();
    assert_eq!(members["members"][0]["principalId"], "id-alice");
    assert_eq!(members["members"][0]["name"], "alice");
    assert_eq!(members["members"][0]["message"], "Ich teste gern");
    assert_eq!(members["members"][0]["inviteLabel"], "Discord");

    // Freischalten
    let r = t
        .admin(
            Method::PUT,
            &format!("/admin/api/early-access/{pid}/members/id-alice"),
            Some(json!({ "status": "approved" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
    assert_eq!(r.json()["status"], "approved");
    assert_eq!(r.json()["decidedBy"], common::ADMIN_USER);

    let r = t
        .get("/source.json", &[("authorization", "Bearer alice")])
        .await;
    assert_eq!(r.header("cache-control"), Some("private, no-cache"));
    assert_eq!(r.header("vary"), Some("Authorization"));
    let games = r.json()["games"].clone();
    assert_eq!(games.as_array().unwrap().len(), 2);
    let secret = games
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["id"] == "secret")
        .unwrap();
    assert_eq!(secret["earlyAccess"], true);
    let public = t.get("/source.json", &[]).await;
    assert_eq!(public.header("cache-control"), Some("public, no-cache"));
    assert_ne!(public.header("etag"), r.header("etag"));
    assert_eq!(catalog_ids(&t, None).await, ["open"]);
    assert_eq!(catalog_ids(&t, Some("bob")).await, ["open"]);
    // ungültiges Token → öffentliche Liste statt Fehler
    assert_eq!(catalog_ids(&t, Some("mallory")).await, ["open"]);

    let m = t.get(manifest, &[("authorization", "Bearer alice")]).await;
    assert_eq!(m.status, StatusCode::OK);
    assert_eq!(m.json()["earlyAccess"], true);
    assert_eq!(m.header("cache-control"), Some("private, no-cache"));
    assert_eq!(status_of(&t, &file, Some("alice")).await, StatusCode::OK);
    assert_eq!(
        status_of(&t, &file, Some("bob")).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(status_of(&t, &file, None).await, StatusCode::UNAUTHORIZED);

    // Begrenzte Einladung: einmal nutzbar
    let r = t
        .admin(
            Method::POST,
            &format!("/admin/api/early-access/{pid}/invites"),
            Some(json!({ "maxUses": 1 })),
        )
        .await;
    let once = r.json()["code"].as_str().unwrap().to_string();
    let once_id = r.json()["id"].as_str().unwrap().to_string();
    let (s, _) = ask(&t, &once, "bob", None).await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = ask(&t, &once, "carol", None).await;
    assert_eq!(
        (s, v["error"]["code"].as_str()),
        (StatusCode::GONE, Some("invite_invalid"))
    );
    let info = t
        .get(&format!("/api/early-access/invites/{once}"), &[])
        .await
        .json();
    assert_eq!(
        (info["active"].as_bool(), info["reason"].as_str()),
        (Some(false), Some("used_up"))
    );

    // Ablehnen
    let r = t
        .admin(
            Method::PUT,
            &format!("/admin/api/early-access/{pid}/members/id-bob"),
            Some(json!({ "status": "rejected" })),
        )
        .await;
    assert_eq!(r.json()["status"], "rejected");
    let r = t
        .get(
            &format!("/api/early-access/invites/{once}/status"),
            &[("authorization", "Bearer bob")],
        )
        .await;
    assert_eq!(r.json()["status"], "rejected");
    assert_eq!(catalog_ids(&t, Some("bob")).await, ["open"]);
    let bad = t
        .admin(
            Method::PUT,
            &format!("/admin/api/early-access/{pid}/members/id-bob"),
            Some(json!({ "status": "vielleicht" })),
        )
        .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);

    // Link zurückziehen
    let r = t
        .admin(
            Method::DELETE,
            &format!("/admin/api/early-access/{pid}/invites/{once_id}"),
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    let info = t
        .get(&format!("/api/early-access/invites/{once}"), &[])
        .await
        .json();
    assert_eq!(info["reason"], "revoked");

    // Mitglied entfernen → Zugang weg
    let r = t
        .admin(
            Method::DELETE,
            &format!("/admin/api/early-access/{pid}/members/id-alice"),
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert_eq!(catalog_ids(&t, Some("alice")).await, ["open"]);
    assert_eq!(
        status_of(&t, &file, Some("alice")).await,
        StatusCode::NOT_FOUND
    );

    // Programm bearbeiten und löschen
    let r = t
        .admin(
            Method::PATCH,
            &format!("/admin/api/early-access/{pid}"),
            Some(json!({ "name": "Zweite Runde", "description": null, "gameIds": ["secret", "open"] })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
    assert_eq!(r.json()["name"], "Zweite Runde");
    assert!(r.json()["description"].is_null());
    assert_eq!(r.json()["games"].as_array().unwrap().len(), 2);
    let r = t
        .admin(
            Method::PATCH,
            &format!("/admin/api/early-access/{pid}"),
            Some(json!({ "gameIds": ["gibtsnicht"] })),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let r = t
        .admin(
            Method::DELETE,
            &format!("/admin/api/early-access/{pid}"),
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert_eq!(
        t.get(&format!("/api/early-access/invites/{code}"), &[])
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    let audit = t.admin(Method::GET, "/admin/api/audit", None).await.json();
    let actions: Vec<&str> = audit["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["action"].as_str())
        .collect();
    for a in [
        "early_access.create",
        "early_access.invite_create",
        "early_access.approve",
        "early_access.reject",
        "early_access.invite_revoke",
        "early_access.remove",
        "early_access.update",
        "early_access.delete",
    ] {
        assert!(actions.contains(&a), "{a} fehlt im Audit-Log: {actions:?}");
    }
}

#[tokio::test]
async fn expired_invite_and_validation() {
    let t = host().await;
    let r = t
        .admin(
            Method::POST,
            "/admin/api/early-access",
            Some(json!({ "name": "  ", "gameIds": [] })),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let r = t
        .admin(
            Method::POST,
            "/admin/api/early-access",
            Some(json!({ "name": "Leer", "gameIds": [] })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED);
    let pid = r.json()["id"].as_str().unwrap().to_string();
    let r = t
        .admin(
            Method::POST,
            &format!("/admin/api/early-access/{pid}/invites"),
            Some(json!({ "expiresAt": "2020-01-01T00:00:00Z" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED);
    assert_eq!(r.json()["active"], false);
    let code = r.json()["code"].as_str().unwrap().to_string();
    let (s, v) = ask(&t, &code, "alice", None).await;
    assert_eq!(
        (s, v["error"]["code"].as_str()),
        (StatusCode::GONE, Some("invite_invalid"))
    );
    for bad in [json!({ "maxUses": 0 }), json!({ "expiresAt": "morgen" })] {
        let r = t
            .admin(
                Method::POST,
                &format!("/admin/api/early-access/{pid}/invites"),
                Some(bad),
            )
            .await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST);
    }
    assert_eq!(
        t.admin(Method::GET, "/admin/api/early-access/nope", None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}
