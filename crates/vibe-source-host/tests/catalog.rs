//! Katalog, Dateien (Range), Medien, ZIP-Import, Zugriffsschutz.

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::json;
use vibe_source_host::{
    AuthRejection, DownloadAuth, DownloadAuthMode, DownloadAuthRequest, Principal, Resource,
    SourceHostOptions,
};
use vibe_source_protocol::{AuthMode, AuthRequired, GameManifest, SourceAuth, SourceIndex};

#[tokio::test]
async fn catalog_is_valid_protocol() {
    let mut t = TestHost::new().await;
    t.login().await;
    t.game_with_version("salzwind", "0.3.0").await;

    // Medien: Icon (klein) und Banner (groß → Vorschau)
    let icon = t
        .admin_raw(
            Method::POST,
            "/admin/api/media?filename=icon.png",
            png(256, 256),
        )
        .await;
    assert_eq!(icon.status, StatusCode::CREATED);
    let icon = icon.json();
    assert_eq!(icon["width"], 256);
    assert!(icon["thumbnailUrl"].is_null());
    let banner = t
        .admin_raw(
            Method::POST,
            "/admin/api/media?filename=banner.png",
            png(1920, 1080),
        )
        .await
        .json();
    assert_eq!(
        banner["thumbnailUrl"].as_str().map(|s| s.ends_with(".jpg")),
        Some(true)
    );
    // Ungültiges Bild
    let bad = t
        .admin_raw(Method::POST, "/admin/api/media", b"<svg/>".to_vec())
        .await;
    assert_eq!(bad.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);

    let r = t
        .admin(
            Method::PATCH,
            "/admin/api/games/salzwind",
            Some(json!({
                "summary": "Piraten!", "description": "# Salzwind\nText", "developer": "Vibe Craft Studios",
                "website": "https://example.org", "tags": ["Abenteuer", "abenteuer", " Multiplayer "],
                "links": [{ "label": "Discord", "url": "https://discord.gg/x" }],
                "iconMediaId": icon["id"], "bannerMediaId": banner["id"],
            })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
    assert_eq!(r.json()["tags"], json!(["Abenteuer", "Multiplayer"]));
    let g = t
        .admin(
            Method::POST,
            "/admin/api/games/salzwind/gallery",
            Some(json!({ "mediaId": banner["id"], "caption": "Hafen" })),
        )
        .await;
    assert_eq!(g.status, StatusCode::CREATED);

    // Ungültige Eingaben
    let r = t
        .admin(
            Method::PATCH,
            "/admin/api/games/salzwind",
            Some(json!({ "website": "javascript:alert(1)" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let r = t
        .admin(
            Method::POST,
            "/admin/api/games",
            Some(json!({ "id": "Bad ID", "title": "x" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);

    let zip = make_zip(&[
        ("Salzwind/Salzwind.exe", b"MZ-exe"),
        ("Salzwind/data/game.pck", &[7u8; 5000]),
    ]);
    let job = t
        .import_zip("salzwind", "0.3.0", "windows-x86_64", &zip)
        .await;
    assert_eq!(job["status"], "succeeded", "{job}");
    assert_eq!(job["result"]["executable"], "Salzwind.exe");
    assert_eq!(job["result"]["launchSuggested"], true);

    // Zweite Version als Beta, eine unveröffentlichte Version
    let r = t.admin(Method::POST, "/admin/api/games/salzwind/versions", Some(json!({ "version": "0.4.0-beta", "channel": "beta", "published": true, "releasedAt": "2030-01-01T00:00:00Z" }))).await;
    assert_eq!(r.status, StatusCode::CREATED);
    let job = t
        .import_zip(
            "salzwind",
            "0.4.0-beta",
            "windows-x86_64",
            &make_zip(&[("Salzwind.exe", b"MZ-new"), ("data/game.pck", &[7u8; 5000])]),
        )
        .await;
    assert_eq!(job["status"], "succeeded");
    t.admin(
        Method::POST,
        "/admin/api/games/salzwind/versions",
        Some(json!({ "version": "0.5.0", "published": false })),
    )
    .await;

    let r = t.get("/source.json", &[]).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(content_type_json(&r));
    assert_eq!(r.header("access-control-allow-origin"), Some("*"));
    let etag = r.header("etag").unwrap().to_string();
    let index: SourceIndex = serde_json::from_slice(&r.body).unwrap();
    index.validate().unwrap();
    assert_eq!(index.games.len(), 1);
    let g = &index.games[0];
    assert_eq!(g.latest_version.as_deref(), Some("0.3.0"));
    assert_eq!(g.platforms, vec!["windows-x86_64"]);
    assert!(g.icon.as_deref().unwrap().starts_with("media/"));

    // ETag / 304
    let r = t.get("/source.json", &[("if-none-match", &etag)]).await;
    assert_eq!(r.status, StatusCode::NOT_MODIFIED);

    let r = t.get("/games/salzwind/manifest.json", &[]).await;
    assert_eq!(r.status, StatusCode::OK);
    let m: GameManifest = serde_json::from_slice(&r.body).unwrap();
    m.validate().unwrap();
    assert_eq!(m.latest.as_deref(), Some("0.3.0"));
    assert_eq!(
        m.versions
            .iter()
            .map(|v| v.version.as_str())
            .collect::<Vec<_>>(),
        vec!["0.4.0-beta", "0.3.0"]
    );
    assert_eq!(m.target_version("beta").unwrap().version, "0.4.0-beta");
    let b = &m.versions[1].builds[0];
    assert_eq!(
        b.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
        vec!["Salzwind.exe", "data/game.pck"]
    );
    assert_eq!(m.gallery.len(), 1);
    assert_eq!(m.gallery[0].width, Some(1920));
    assert!(m.gallery[0].thumbnail.is_some());
    // Dedup: gleiche pck-Datei in beiden Versionen → gleicher Hash
    assert_eq!(m.versions[0].builds[0].files[1].sha256, b.files[1].sha256);

    // Medien ausliefern
    let media_url = format!("/{}", g.icon.as_deref().unwrap());
    let r = t.get(&media_url, &[]).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.header("content-type"), Some("image/png"));
    assert!(r.header("cache-control").unwrap().contains("immutable"));

    // latest manuell überschreiben
    let r = t
        .admin(
            Method::PATCH,
            "/admin/api/games/salzwind",
            Some(json!({ "latestOverride": "0.4.0-beta" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    let m: GameManifest =
        serde_json::from_slice(&t.get("/games/salzwind/manifest.json", &[]).await.body).unwrap();
    assert_eq!(m.latest.as_deref(), Some("0.4.0-beta"));
    let r = t
        .admin(
            Method::PATCH,
            "/admin/api/games/salzwind",
            Some(json!({ "latestOverride": "0.5.0" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "unveröffentlicht");

    // Sichtbarkeit: versteckt → nicht gelistet, Manifest erreichbar; Entwurf → 404
    t.admin(
        Method::PATCH,
        "/admin/api/games/salzwind",
        Some(json!({ "visibility": "hidden" })),
    )
    .await;
    let index: SourceIndex =
        serde_json::from_slice(&t.get("/source.json", &[]).await.body).unwrap();
    assert!(index.games.is_empty());
    assert_eq!(
        t.get("/games/salzwind/manifest.json", &[]).await.status,
        StatusCode::OK
    );
    t.admin(
        Method::PATCH,
        "/admin/api/games/salzwind",
        Some(json!({ "visibility": "draft" })),
    )
    .await;
    let r = t.get("/games/salzwind/manifest.json", &[]).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert_eq!(r.json()["error"]["code"], "not_found");
    // Dateien eines Entwurfs sind öffentlich nicht abrufbar, für Admins schon
    let f = &b.files[0].sha256;
    assert_eq!(
        t.get(&format!("/files/{f}"), &[]).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        t.get(&format!("/files/{f}"), &[("cookie", &t.cookie_header())])
            .await
            .status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn range_requests() {
    let mut t = TestHost::new().await;
    t.login().await;
    t.game_with_version("g", "1.0.0").await;
    let data: Vec<u8> = (0..10_000u32).map(|i| (i % 251) as u8).collect();
    let job = t
        .import_zip("g", "1.0.0", "any", &make_zip(&[("game.jar", &data)]))
        .await;
    assert_eq!(job["status"], "succeeded", "{job}");
    let url = format!("/files/{}", sha(&data));

    let r = t.get(&url, &[]).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.header("content-length"), Some("10000"));
    assert_eq!(r.header("accept-ranges"), Some("bytes"));
    assert_eq!(
        r.header("cache-control"),
        Some("public, max-age=31536000, immutable")
    );
    assert_eq!(&r.body[..], &data[..]);

    let r = t.get(&url, &[("range", "bytes=100-199")]).await;
    assert_eq!(r.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(r.header("content-range"), Some("bytes 100-199/10000"));
    assert_eq!(r.header("content-length"), Some("100"));
    assert_eq!(&r.body[..], &data[100..200]);

    let r = t.get(&url, &[("range", "bytes=9990-")]).await;
    assert_eq!(r.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(&r.body[..], &data[9990..]);

    let r = t.get(&url, &[("range", "bytes=-10")]).await;
    assert_eq!(r.header("content-range"), Some("bytes 9990-9999/10000"));

    let r = t.get(&url, &[("range", "bytes=10000-")]).await;
    assert_eq!(r.status, StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(r.header("content-range"), Some("bytes */10000"));
    assert_eq!(r.json()["error"]["code"], "range_not_satisfiable");

    // If-Range mit falschem ETag → ganze Datei
    let r = t
        .get(&url, &[("range", "bytes=0-9"), ("if-range", "\"other\"")])
        .await;
    assert_eq!(r.status, StatusCode::OK);

    let r = t.request(Method::HEAD, &url, None, &[]).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.header("content-length"), Some("10000"));
    assert!(r.body.is_empty());

    let etag = format!("\"{}\"", sha(&data));
    assert_eq!(
        t.get(&url, &[("if-none-match", &etag)]).await.status,
        StatusCode::NOT_MODIFIED
    );
    assert_eq!(
        t.get("/files/not-a-hash", &[]).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        t.get(&format!("/files/{}", "0".repeat(64)), &[])
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn zip_path_traversal_and_symlinks_are_rejected() {
    let mut t = TestHost::new().await;
    t.login().await;
    t.game_with_version("g", "1.0.0").await;
    for bad in [
        "../evil.exe",
        "a/../../evil.exe",
        "/etc/passwd",
        "C:/Windows/evil.exe",
        "a/CON.txt",
        "dir\\..\\..\\x",
    ] {
        let zip = make_zip(&[("ok.exe", b"MZ"), (bad, b"boom")]);
        let job = t.import_zip("g", "1.0.0", "windows-x86_64", &zip).await;
        assert_eq!(job["status"], "failed", "{bad} sollte abgelehnt werden");
        assert_eq!(job["error"]["code"], "validation_failed");
    }
    // Symlink
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    w.start_file("game.x86_64", opts).unwrap();
    std::io::Write::write_all(&mut w, b"ELF").unwrap();
    w.add_symlink("link", "/etc/passwd", opts).unwrap();
    let zip = w.finish().unwrap().into_inner();
    let job = t.import_zip("g", "1.0.0", "linux-x86_64", &zip).await;
    assert_eq!(job["status"], "failed");
    assert!(job["error"]["message"]
        .as_str()
        .unwrap()
        .contains("Symlink"));
    // Kein Build angelegt
    let v = t
        .admin(Method::GET, "/admin/api/games/g/versions/1.0.0", None)
        .await
        .json();
    assert_eq!(v["builds"], json!([]));
}

#[tokio::test]
async fn zip_bombs_are_rejected() {
    let mut t = TestHost::with(
        |c| {
            c.zip_limits.max_total_bytes = 4 << 20;
            c.zip_limits.ratio_min_bytes = 1 << 20;
            c.zip_limits.max_ratio = 50;
            c.zip_limits.max_entries = 100;
        },
        SourceHostOptions::default(),
    )
    .await;
    t.login().await;
    t.game_with_version("g", "1.0.0").await;
    // Verhältnis: 2 MB Nullen packen auf wenige KB
    let zeros = vec![0u8; 2 << 20];
    let job = t
        .import_zip("g", "1.0.0", "any", &make_zip(&[("a.bin", &zeros)]))
        .await;
    assert_eq!(job["status"], "failed");
    assert!(
        job["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Zip-Bombe"),
        "{job}"
    );
    // Gesamtgröße
    let big: Vec<u8> = (0..(5u32 << 20))
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    let job = t
        .import_zip("g", "1.0.0", "any", &make_zip(&[("big.bin", &big)]))
        .await;
    assert_eq!(job["status"], "failed");
    assert!(
        job["error"]["message"].as_str().unwrap().contains("Limit"),
        "{job}"
    );
    // Anzahl Einträge
    let names: Vec<String> = (0..150).map(|i| format!("f{i}.txt")).collect();
    let entries: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), b"x" as &[u8])).collect();
    let job = t.import_zip("g", "1.0.0", "any", &make_zip(&entries)).await;
    assert_eq!(job["status"], "failed");
    assert!(
        job["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Einträge"),
        "{job}"
    );
}

#[tokio::test]
async fn chunked_uploads() {
    let mut t = TestHost::with(
        |c| c.upload_chunk_bytes = 1024,
        SourceHostOptions::default(),
    )
    .await;
    t.login().await;
    let data: Vec<u8> = (0..3000u32).map(|i| i as u8).collect();
    let r = t
        .admin(
            Method::POST,
            "/admin/api/uploads",
            Some(json!({ "kind": "build", "filename": "x.bin", "size": 3000 })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED);
    let u = r.json();
    assert_eq!(u["chunkBytes"], 1024);
    let id = u["id"].as_str().unwrap();
    // Stück zu groß
    let r = t
        .admin_raw(
            Method::PUT,
            &format!("/admin/api/uploads/{id}?offset=0"),
            data[..2000].to_vec(),
        )
        .await;
    assert_eq!(r.status, StatusCode::PAYLOAD_TOO_LARGE);
    let r = t
        .admin_raw(
            Method::PUT,
            &format!("/admin/api/uploads/{id}?offset=0"),
            data[..1024].to_vec(),
        )
        .await;
    assert_eq!(r.json()["received"], 1024);
    // Falscher Offset
    let r = t
        .admin_raw(
            Method::PUT,
            &format!("/admin/api/uploads/{id}?offset=0"),
            data[..1024].to_vec(),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    // Unvollständig abschließen
    let r = t
        .admin(
            Method::POST,
            &format!("/admin/api/uploads/{id}/complete"),
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    t.admin_raw(
        Method::PUT,
        &format!("/admin/api/uploads/{id}?offset=1024"),
        data[1024..2048].to_vec(),
    )
    .await;
    // Mehr als angekündigt
    let mut too_much = data[2048..].to_vec();
    too_much.extend_from_slice(&[0; 10]);
    let r = t
        .admin_raw(
            Method::PUT,
            &format!("/admin/api/uploads/{id}?offset=2048"),
            too_much,
        )
        .await;
    assert_eq!(r.status, StatusCode::PAYLOAD_TOO_LARGE);
    let r = t
        .admin_raw(
            Method::PUT,
            &format!("/admin/api/uploads/{id}?offset=2048"),
            data[2048..].to_vec(),
        )
        .await;
    assert_eq!(r.json()["received"], 3000);
    // Falscher Hash
    let r = t
        .admin(
            Method::POST,
            &format!("/admin/api/uploads/{id}/complete"),
            Some(json!({ "sha256": "0".repeat(64) })),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let r = t
        .admin(
            Method::POST,
            &format!("/admin/api/uploads/{id}/complete"),
            Some(json!({ "sha256": sha(&data) })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json()["status"], "complete");
    assert_eq!(r.json()["sha256"], sha(&data));
    // Einzeldatei als Build verwenden
    t.game_with_version("g", "1.0.0").await;
    let r = t
        .admin(Method::POST, "/admin/api/games/g/versions/1.0.0/builds", Some(json!({ "platform": "linux-x86_64", "source": { "type": "upload", "uploadId": id } })))
        .await;
    let job = t.wait_job(r.json()["job"]["id"].as_str().unwrap()).await;
    assert_eq!(job["status"], "succeeded", "{job}");
    let b = t
        .admin(
            Method::GET,
            &format!("/admin/api/builds/{}", job["result"]["buildId"]),
            None,
        )
        .await
        .json();
    assert_eq!(b["files"][0]["path"], "x.bin");
    assert_eq!(b["files"][0]["executable"], true);
    assert_eq!(b["launch"]["executable"], "x.bin");
    // Upload ist verbraucht
    assert_eq!(
        t.admin(Method::GET, &format!("/admin/api/uploads/{id}"), None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    // Doppelter Build ohne replace → 409
    let up = t.upload("build", "y.bin", b"abc", 1024).await;
    let r = t
        .admin(Method::POST, "/admin/api/games/g/versions/1.0.0/builds", Some(json!({ "platform": "linux-x86_64", "source": { "type": "upload", "uploadId": up["id"] } })))
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    // Limits
    let r = t
        .admin(
            Method::POST,
            "/admin/api/uploads",
            Some(json!({ "kind": "media", "filename": "x.png", "size": 30 << 20 })),
        )
        .await;
    assert_eq!(r.status, StatusCode::PAYLOAD_TOO_LARGE);
    // Medium per gestückeltem Upload
    let m = t.upload("media", "shot.png", &png(800, 600), 1024).await;
    assert_eq!(m["media"]["width"], 800);
    assert!(m["media"]["thumbnailUrl"].as_str().is_some());
}

#[tokio::test]
async fn access_key_auth_modes() {
    let mut t = TestHost::new().await;
    t.login().await;
    t.game_with_version("g", "1.0.0").await;
    let icon = t
        .admin_raw(Method::POST, "/admin/api/media", png(64, 64))
        .await
        .json();
    t.admin(
        Method::PATCH,
        "/admin/api/games/g",
        Some(json!({ "iconMediaId": icon["id"] })),
    )
    .await;
    let job = t
        .import_zip(
            "g",
            "1.0.0",
            "windows-x86_64",
            &make_zip(&[("g.exe", b"MZ")]),
        )
        .await;
    assert_eq!(job["status"], "succeeded");
    let file = format!("/files/{}", sha(b"MZ"));
    let manifest = "/games/g/manifest.json";
    let media = icon["url"].as_str().unwrap().to_string();

    // none
    assert_eq!(t.get(&file, &[]).await.status, StatusCode::OK);
    let idx: SourceIndex = serde_json::from_slice(&t.get("/source.json", &[]).await.body).unwrap();
    assert_eq!(idx.auth.mode, AuthMode::None);

    let k = t
        .admin(
            Method::POST,
            "/admin/api/access-keys",
            Some(json!({ "name": "Freunde" })),
        )
        .await;
    assert_eq!(k.status, StatusCode::CREATED);
    let key = k.json()["key"].as_str().unwrap().to_string();
    assert!(key.starts_with("vgk_"));
    let key_id = k.json()["accessKey"]["id"].as_str().unwrap().to_string();
    let bearer = format!("Bearer {key}");

    // downloads
    let r = t
        .admin(
            Method::PATCH,
            "/admin/api/settings",
            Some(json!({ "authRequired": "downloads" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    let idx: SourceIndex = serde_json::from_slice(&t.get("/source.json", &[]).await.body).unwrap();
    assert_eq!(
        (idx.auth.mode, idx.auth.required),
        (AuthMode::Key, AuthRequired::Downloads)
    );
    let r = t.get(&file, &[]).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.json()["error"]["code"], "auth_required");
    assert_eq!(t.get(manifest, &[]).await.status, StatusCode::OK);
    assert_eq!(t.get(&media, &[]).await.status, StatusCode::OK);
    let r = t.get(&file, &[("authorization", &bearer)]).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.header("cache-control").unwrap().starts_with("private"));
    let r = t
        .get(&file, &[("authorization", "Bearer vgk_falsch")])
        .await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.json()["error"]["code"], "invalid_token");
    // Admin-Sitzung darf immer
    assert_eq!(
        t.get(&file, &[("cookie", &t.cookie_header())]).await.status,
        StatusCode::OK
    );

    // all
    t.admin(
        Method::PATCH,
        "/admin/api/settings",
        Some(json!({ "authRequired": "all" })),
    )
    .await;
    assert_eq!(t.get("/source.json", &[]).await.status, StatusCode::OK);
    assert_eq!(t.get(manifest, &[]).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(t.get(&media, &[]).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        t.get(manifest, &[("authorization", &bearer)]).await.status,
        StatusCode::OK
    );
    assert_eq!(
        t.get(&media, &[("authorization", &bearer)]).await.status,
        StatusCode::OK
    );

    // Widerruf
    let r = t
        .admin(
            Method::POST,
            &format!("/admin/api/access-keys/{key_id}/revoke"),
            None,
        )
        .await;
    assert_eq!(r.json()["active"], false);
    assert_eq!(
        t.get(manifest, &[("authorization", &bearer)]).await.status,
        StatusCode::UNAUTHORIZED
    );
    // Abgelaufener Schlüssel
    let k2 = t
        .admin(
            Method::POST,
            "/admin/api/access-keys",
            Some(json!({ "name": "alt", "expiresAt": "2001-01-01T00:00:00Z" })),
        )
        .await
        .json();
    let b2 = format!("Bearer {}", k2["key"].as_str().unwrap());
    assert_eq!(
        t.get(manifest, &[("authorization", &b2)]).await.status,
        StatusCode::UNAUTHORIZED
    );
    let keys = t
        .admin(Method::GET, "/admin/api/access-keys", None)
        .await
        .json();
    assert_eq!(keys["items"].as_array().unwrap().len(), 2);
    assert!(keys["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|k| k["active"] == false && k.get("keyHash").is_none()));
}

struct CountingAuth(Arc<AtomicUsize>);

#[async_trait::async_trait]
impl DownloadAuth for CountingAuth {
    async fn authenticate(&self, req: DownloadAuthRequest<'_>) -> Result<Principal, AuthRejection> {
        self.0.fetch_add(1, Ordering::SeqCst);
        assert!(matches!(req.resource, Resource::File { .. }));
        if req.token == "good-jwt" {
            Ok(Principal {
                id: "user-1".into(),
                name: Some("henny".into()),
            })
        } else if req.token == "disabled" {
            Err(AuthRejection::account_disabled())
        } else {
            Err(AuthRejection::invalid_token("JWT ungültig"))
        }
    }
}

#[tokio::test]
async fn custom_download_auth_and_overrides() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut features = serde_json::Map::new();
    features.insert("users".into(), json!(true));
    let options = SourceHostOptions {
        download_auth: DownloadAuthMode::Custom(Arc::new(CountingAuth(calls.clone()))),
        auth_override: Some(SourceAuth {
            mode: AuthMode::Account,
            required: AuthRequired::Downloads,
            api: Some("api/v1".into()),
            registration: true,
            game_tokens: true,
            account_url: None,
        }),
        multiplayer_override: Some("https://mp.example.org".into()),
        features,
        ..Default::default()
    };
    let mut t = TestHost::with(|_| {}, options).await;
    t.login().await;
    t.game_with_version("g", "1.0.0").await;
    t.import_zip(
        "g",
        "1.0.0",
        "windows-x86_64",
        &make_zip(&[("g.exe", b"MZ!")]),
    )
    .await;
    let idx: SourceIndex = serde_json::from_slice(&t.get("/source.json", &[]).await.body).unwrap();
    assert_eq!(idx.auth.mode, AuthMode::Account);
    assert!(idx.auth.registration && idx.auth.game_tokens);
    assert_eq!(
        idx.services.multiplayer.as_deref(),
        Some("https://mp.example.org")
    );

    let file = format!("/files/{}", sha(b"MZ!"));
    assert_eq!(t.get(&file, &[]).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        t.get(&file, &[("authorization", "Bearer good-jwt")])
            .await
            .status,
        StatusCode::OK
    );
    let r = t.get(&file, &[("authorization", "Bearer disabled")]).await;
    assert_eq!(
        (r.status, r.json()["error"]["code"].as_str()),
        (StatusCode::FORBIDDEN, Some("account_disabled"))
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    // Admin-UI: read-only
    let meta = t.get("/admin/api/meta", &[]).await.json();
    assert_eq!(meta["features"]["users"], true);
    assert_eq!(meta["features"]["accessKeys"], false);
    assert_eq!(meta["authOverridden"], true);
    let r = t
        .admin(
            Method::PATCH,
            "/admin/api/settings",
            Some(json!({ "authRequired": "none" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    let r = t
        .admin(
            Method::PATCH,
            "/admin/api/settings",
            Some(json!({ "multiplayerUrl": "https://x.de" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(
        t.admin(Method::GET, "/admin/api/access-keys", None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn no_auth_mode_ignores_required() {
    let mut t = TestHost::with(
        |_| {},
        SourceHostOptions {
            download_auth: DownloadAuthMode::None,
            ..Default::default()
        },
    )
    .await;
    t.login().await;
    let r = t
        .admin(
            Method::PATCH,
            "/admin/api/settings",
            Some(json!({ "authRequired": "all" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let idx: SourceIndex = serde_json::from_slice(&t.get("/source.json", &[]).await.body).unwrap();
    assert_eq!(idx.auth.required, AuthRequired::None);
}

#[tokio::test]
async fn garbage_collection_removes_unreferenced_blobs() {
    let mut t = TestHost::with(|c| c.gc_grace_hours = 0, SourceHostOptions::default()).await;
    t.login().await;
    t.game_with_version("g", "1.0.0").await;
    let job = t
        .import_zip(
            "g",
            "1.0.0",
            "any",
            &make_zip(&[("a.jar", b"AAAA"), ("b.dat", b"BBBB")]),
        )
        .await;
    let before = t
        .admin(Method::GET, "/admin/api/storage", None)
        .await
        .json();
    assert_eq!(before["blobCount"], 2);
    assert_eq!(before["unreferencedCount"], 0);
    assert_eq!(before["games"][0]["bytes"], 8);
    let r = t
        .admin(
            Method::DELETE,
            &format!("/admin/api/builds/{}", job["result"]["buildId"]),
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    let mid = t
        .admin(Method::GET, "/admin/api/storage", None)
        .await
        .json();
    assert_eq!(mid["unreferencedCount"], 2);
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let gc = t
        .admin(Method::POST, "/admin/api/storage/gc", None)
        .await
        .json();
    assert_eq!(gc["deletedBlobs"], 2);
    assert_eq!(gc["freedBytes"], 8);
    let after = t
        .admin(Method::GET, "/admin/api/storage", None)
        .await
        .json();
    assert_eq!(after["blobCount"], 0);
    assert!(after["lastGc"]["at"].is_string());
    assert!(!t
        .dir
        .path()
        .join("blobs")
        .join(&sha(b"AAAA")[..2])
        .join(sha(b"AAAA"))
        .exists());
}

#[tokio::test]
async fn old_versions_are_pruned() {
    let mut t = TestHost::with(|c| c.gc_grace_hours = 0, SourceHostOptions::default()).await;
    t.login().await;
    t.game_with_version("g", "1.0.0").await;
    let add = |version: &'static str, channel: &'static str, published: bool, day: u32| {
        let t = &t;
        async move {
            let r = t
                .admin(
                    Method::POST,
                    "/admin/api/games/g/versions",
                    Some(json!({ "version": version, "channel": channel, "published": published,
                                 "changelog": "- neu", "releasedAt": format!("2099-01-{day:02}T00:00:00Z") })),
                )
                .await;
            assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.json());
        }
    };
    add("0.9.0-beta", "beta", true, 1).await;
    add("1.1.0", "stable", true, 2).await;
    add("1.2.0", "stable", true, 3).await;
    add("1.3.0", "stable", true, 4).await;
    add("2.0.0", "stable", false, 5).await;
    for (v, platform) in [
        ("1.0.0", "windows-x86_64"),
        ("1.0.0", "linux-x86_64"),
        ("0.9.0-beta", "windows-x86_64"),
        ("1.1.0", "windows-x86_64"),
        ("1.2.0", "windows-x86_64"),
        ("1.3.0", "windows-x86_64"),
        ("2.0.0", "windows-x86_64"),
    ] {
        let own = format!("{v}-{platform}");
        let zip = make_zip(&[("Spiel.exe", own.as_bytes()), ("gleich.pck", b"geteilt")]);
        assert_eq!(
            t.import_zip("g", v, platform, &zip).await["status"],
            "succeeded"
        );
    }
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let gc = || async {
        let r = t
            .admin(Method::POST, "/admin/api/storage/gc", None)
            .await
            .json();
        assert_eq!(r["pruneSkipped"], false);
        r
    };
    let builds = || async {
        let v = t
            .admin(Method::GET, "/admin/api/games/g/versions", None)
            .await
            .json();
        let mut out = vec![];
        for v in v["items"].as_array().unwrap() {
            for b in v["builds"].as_array().unwrap() {
                out.push(format!(
                    "{} {}",
                    v["version"].as_str().unwrap(),
                    b["platform"].as_str().unwrap()
                ));
            }
        }
        out
    };

    // Standard: aus, nichts verschwindet
    let s = t
        .admin(Method::GET, "/admin/api/storage", None)
        .await
        .json();
    assert_eq!(
        s["retention"],
        json!({ "enabled": false, "keepVersions": 3 })
    );
    assert_eq!(gc().await["prunedVersions"], 0);
    assert_eq!(builds().await.len(), 7);

    for bad in [0, 101] {
        let r = t
            .admin(
                Method::PUT,
                "/admin/api/storage/retention",
                Some(json!({ "enabled": true, "keepVersions": bad })),
            )
            .await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST);
    }

    // Vorschau: 1.1.0 und 1.0.0 (Windows); die gemeinsame Datei zählt nicht
    let p = t
        .admin(
            Method::GET,
            "/admin/api/storage/retention/preview?keepVersions=2",
            None,
        )
        .await
        .json();
    let versions: Vec<_> = p["builds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["version"].clone())
        .collect();
    assert_eq!(versions, vec![json!("1.1.0"), json!("1.0.0")]);
    assert_eq!(
        p["bytes"],
        "1.1.0-windows-x86_64".len() + "1.0.0-windows-x86_64".len()
    );

    // 1.1.0 ist fest als aktuell gewählt und bleibt deshalb
    let r = t
        .admin(
            Method::PATCH,
            "/admin/api/games/g",
            Some(json!({ "latestOverride": "1.1.0" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
    let r = t
        .admin(
            Method::PUT,
            "/admin/api/storage/retention",
            Some(json!({ "enabled": true, "keepVersions": 2 })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
    let res = gc().await;
    assert_eq!(res["prunedVersions"], 1);
    assert_eq!(res["deletedBlobs"], 1);
    assert_eq!(
        builds().await,
        vec![
            "2.0.0 windows-x86_64",
            "1.3.0 windows-x86_64",
            "1.2.0 windows-x86_64",
            "1.1.0 windows-x86_64",
            "0.9.0-beta windows-x86_64",
            "1.0.0 linux-x86_64",
        ]
    );

    // Ohne Festlegung fällt auch 1.1.0 weg; Eintrag und Update-Log bleiben, der Katalog zeigt sie nicht mehr
    t.admin(
        Method::PATCH,
        "/admin/api/games/g",
        Some(json!({ "latestOverride": null })),
    )
    .await;
    t.get("/games/g/manifest.json", &[]).await;
    assert_eq!(gc().await["prunedVersions"], 1);
    let v = t
        .admin(Method::GET, "/admin/api/games/g/versions/1.1.0", None)
        .await
        .json();
    assert!(v["prunedAt"].is_string());
    assert_eq!(v["changelog"], "- neu");
    let m = t.get("/games/g/manifest.json", &[]).await.json();
    assert!(!m["versions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["version"] == "1.1.0"));
    assert_eq!(m["latest"], "1.3.0");
    assert_eq!(gc().await["prunedVersions"], 0);
}

#[tokio::test]
async fn fresh_updates_do_not_push_out_old_versions() {
    let mut t = TestHost::new().await; // Schonfrist 24 h
    t.login().await;
    t.game_with_version("g", "1.0.0").await;
    t.admin(
        Method::POST,
        "/admin/api/games/g/versions",
        Some(
            json!({ "version": "1.1.0", "published": true, "releasedAt": "2099-01-01T00:00:00Z" }),
        ),
    )
    .await;
    for v in ["1.0.0", "1.1.0"] {
        t.import_zip("g", v, "any", &make_zip(&[("a.jar", v.as_bytes())]))
            .await;
    }
    t.admin(
        Method::PUT,
        "/admin/api/storage/retention",
        Some(json!({ "enabled": true, "keepVersions": 1 })),
    )
    .await;
    let r = t
        .admin(Method::POST, "/admin/api/storage/gc", None)
        .await
        .json();
    assert_eq!(r["prunedVersions"], 0);
}
