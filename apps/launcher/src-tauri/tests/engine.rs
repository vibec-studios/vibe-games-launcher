//! Integrationstests der Download-/Installations-Engine gegen einen lokalen HTTP-Server.

mod common;

use std::sync::atomic::Ordering;
use std::time::Duration;

use common::*;
use serde_json::json;
use vibe_games_launcher_lib::catalog::SourceStatus;
use vibe_games_launcher_lib::install::queue::{JobKind, JobState};
use vibe_games_launcher_lib::install::STAGING_DIR;

fn big(n: usize, seed: u8) -> Vec<u8> {
    (0..n)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed))
        .collect()
}

#[tokio::test]
async fn install_update_and_uninstall_files_mode() {
    let server = TestServer::start().await;
    let v1 = files_build(
        &server,
        &[
            file("game.exe", b"exe-v1".to_vec()),
            file("data/big.bin", big(300_000, 1)),
            file("data/sub/old.txt", b"wird entfernt".to_vec()),
            file("data/dup1.txt", b"gleicher inhalt".to_vec()),
            file("data/dup2.txt", b"gleicher inhalt".to_vec()),
        ],
        "game.exe",
    );
    publish(
        &server,
        json!({}),
        "salzwind",
        vec![("1.0.0".into(), v1.clone())],
    );
    let fx = Fixture::new(&server.base()).await;
    let key = fx.key("salzwind");
    let lib = fx.core.library();
    assert_eq!(lib.len(), 1);
    assert!(lib[0].supported);
    assert!(lib[0]
        .banner
        .as_deref()
        .is_some_and(|b| b.contains("vgmedia")));

    fx.core.enqueue(&key, JobKind::Install).unwrap();
    assert!(
        fx.wait_job(&key).await.is_none(),
        "Installation sollte erfolgreich sein"
    );
    let dir = fx.games_dir().join("salzwind");
    assert_eq!(std::fs::read(dir.join("game.exe")).unwrap(), b"exe-v1");
    assert_eq!(
        std::fs::read(dir.join("data/big.bin")).unwrap(),
        big(300_000, 1)
    );
    assert_eq!(
        std::fs::read(dir.join("data/dup2.txt")).unwrap(),
        b"gleicher inhalt"
    );
    assert!(
        !dir.join(STAGING_DIR).exists(),
        "Staging muss aufgeräumt sein"
    );
    // Gleicher Inhalt wurde nur einmal geladen
    assert_eq!(server.requests("files/").len(), 4);
    let g = fx
        .core
        .library()
        .into_iter()
        .find(|g| g.key == key)
        .unwrap();
    assert_eq!(g.installed_version.as_deref(), Some("1.0.0"));
    assert!(!g.update_available);

    // Fremde Datei des Nutzers
    std::fs::write(dir.join("data/user.cfg"), b"meins").unwrap();

    // v2: game.exe geändert, big.bin gleich, old.txt entfernt, new.txt neu
    let v2 = files_build(
        &server,
        &[
            file("game.exe", b"exe-v2!".to_vec()),
            file("data/big.bin", big(300_000, 1)),
            file("data/new.txt", b"neu".to_vec()),
            file("data/dup1.txt", b"gleicher inhalt".to_vec()),
            file("data/dup2.txt", b"gleicher inhalt".to_vec()),
        ],
        "game.exe",
    );
    publish(
        &server,
        json!({}),
        "salzwind",
        vec![("2.0.0".into(), v2), ("1.0.0".into(), v1)],
    );
    fx.core.refresh_all().await;
    let g = fx
        .core
        .library()
        .into_iter()
        .find(|g| g.key == key)
        .unwrap();
    assert!(g.update_available);
    assert_eq!(g.target_version.as_deref(), Some("2.0.0"));

    server.clear_log();
    fx.core.enqueue(&key, JobKind::Update).unwrap();
    assert!(fx.wait_job(&key).await.is_none());
    let downloaded: Vec<String> = server
        .requests("files/")
        .into_iter()
        .map(|l| l.path)
        .collect();
    assert_eq!(
        downloaded.len(),
        2,
        "nur geänderte Dateien laden: {downloaded:?}"
    );
    assert!(downloaded.contains(&format!("files/{}", sha(b"exe-v2!"))));
    assert!(downloaded.contains(&format!("files/{}", sha(b"neu"))));
    assert_eq!(std::fs::read(dir.join("game.exe")).unwrap(), b"exe-v2!");
    assert!(
        !dir.join("data/sub/old.txt").exists(),
        "nicht mehr verwaltete Datei gelöscht"
    );
    assert!(!dir.join("data/sub").exists(), "leerer Ordner entfernt");
    assert_eq!(
        std::fs::read(dir.join("data/user.cfg")).unwrap(),
        b"meins",
        "fremde Datei bleibt"
    );

    // Detailansicht
    let d = fx.core.game_detail(&key).unwrap();
    assert_eq!(d.versions.len(), 2);
    assert!(d.versions[0].installed && d.versions[0].target);
    let files = d.files.unwrap();
    assert_eq!(files.origin, "installed");
    assert_eq!(files.files.len(), 5);

    // Deinstallieren: fremde Datei und ihr Ordner bleiben
    let report = fx.core.uninstall(&key).unwrap();
    assert_eq!(report.removed, 5);
    assert!(report.kept_dir);
    assert!(!dir.join("game.exe").exists());
    assert!(!dir.join("data/big.bin").exists());
    assert_eq!(std::fs::read(dir.join("data/user.cfg")).unwrap(), b"meins");
    assert!(fx.core.library()[0].installed_version.is_none());
}

#[tokio::test]
async fn resumes_from_part_file_with_range() {
    let server = TestServer::start().await;
    let content = big(1_000_000, 7);
    let b = files_build(&server, &[file("game.exe", content.clone())], "game.exe");
    publish(&server, json!({}), "resume", vec![("1.0.0".into(), b)]);
    let fx = Fixture::new(&server.base()).await;
    let key = fx.key("resume");

    // Simuliert einen abgebrochenen Download aus einem früheren Launcher-Lauf.
    let staging = fx.games_dir().join("resume").join(STAGING_DIR);
    std::fs::create_dir_all(&staging).unwrap();
    std::fs::write(
        staging.join(format!("{}.part", sha(&content))),
        &content[..400_000],
    )
    .unwrap();

    fx.core.enqueue(&key, JobKind::Install).unwrap();
    assert!(fx.wait_job(&key).await.is_none());
    let reqs = server.requests("files/");
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].range.as_deref(), Some("bytes=400000-"));
    assert_eq!(reqs[0].status, 206);
    assert_eq!(
        std::fs::read(fx.games_dir().join("resume/game.exe")).unwrap(),
        content
    );
}

#[tokio::test]
async fn pause_resume_and_cancel() {
    let server = TestServer::start().await;
    let content = big(600_000, 3);
    let b = files_build(&server, &[file("game.exe", content.clone())], "game.exe");
    publish(&server, json!({}), "langsam", vec![("1.0.0".into(), b)]);
    *server.state.throttle.lock() = Some((16 * 1024, Duration::from_millis(15)));
    let fx = Fixture::new(&server.base()).await;
    let key = fx.key("langsam");

    fx.core.enqueue(&key, JobKind::Install).unwrap();
    let core = fx.core.clone();
    let k = key.clone();
    fx.wait_until(|| core.job(&k).is_some_and(|j| j.progress.done > 100_000))
        .await;
    fx.core.pause(&key).unwrap();
    let j = fx.wait_job(&key).await.expect("Job pausiert");
    assert_eq!(j.state, JobState::Paused);
    let part = fx
        .games_dir()
        .join("langsam")
        .join(STAGING_DIR)
        .join(format!("{}.part", sha(&content)));
    let part_len = std::fs::metadata(&part).unwrap().len();
    assert!(
        part_len > 0 && part_len < content.len() as u64,
        "Teil-Download bleibt erhalten ({part_len})"
    );
    assert!(
        fx.sink.count("download-progress") > 0,
        "Fortschritts-Events wurden gesendet"
    );

    fx.core.resume(&key).unwrap();
    assert!(fx.wait_job(&key).await.is_none());
    assert_eq!(
        std::fs::read(fx.games_dir().join("langsam/game.exe")).unwrap(),
        content
    );
    let reqs = server.requests("files/");
    assert!(reqs.len() >= 2);
    assert!(
        reqs.last()
            .unwrap()
            .range
            .as_deref()
            .is_some_and(|r| r.starts_with("bytes=")),
        "Fortsetzen per Range"
    );

    // Abbrechen eines neuen Downloads entfernt Staging und leeren Ordner
    let b2 = files_build(&server, &[file("game.exe", big(600_000, 9))], "game.exe");
    publish(&server, json!({}), "abbruch", vec![("1.0.0".into(), b2)]);
    fx.core.refresh_all().await;
    let key2 = fx.key("abbruch");
    fx.core.enqueue(&key2, JobKind::Install).unwrap();
    let core = fx.core.clone();
    let k2 = key2.clone();
    fx.wait_until(|| core.job(&k2).is_some_and(|j| j.progress.done > 50_000))
        .await;
    fx.core.cancel(&key2).unwrap();
    let core = fx.core.clone();
    fx.wait_until(|| core.job(&k2).is_none()).await;
    assert!(
        !fx.games_dir().join("abbruch").exists(),
        "abgebrochene Installation hinterlässt nichts"
    );
}

#[tokio::test]
async fn checksum_mismatch_retries_once_then_fails() {
    let server = TestServer::start().await;
    let content = big(50_000, 5);
    let b = files_build(&server, &[file("game.exe", content.clone())], "game.exe");
    publish(&server, json!({}), "kaputt", vec![("1.0.0".into(), b)]);
    let blob = format!("files/{}", sha(&content));
    server.state.corrupt.lock().insert(blob.clone(), 1);
    let fx = Fixture::new(&server.base()).await;
    let key = fx.key("kaputt");

    fx.core.enqueue(&key, JobKind::Install).unwrap();
    assert!(
        fx.wait_job(&key).await.is_none(),
        "einmal falsch → zweiter Versuch klappt"
    );
    assert_eq!(server.requests(&blob).len(), 2);
    assert_eq!(
        std::fs::read(fx.games_dir().join("kaputt/game.exe")).unwrap(),
        content
    );

    // Dauerhaft falsch → Fehler, nichts installiert
    fx.core.uninstall(&key).unwrap();
    server.clear_log();
    server.state.corrupt.lock().insert(blob.clone(), 10);
    fx.core.enqueue(&key, JobKind::Install).unwrap();
    let j = fx.wait_job(&key).await.expect("Job schlägt fehl");
    assert_eq!(j.state, JobState::Failed);
    assert!(j.error.unwrap().contains("Prüfsumme"));
    assert_eq!(
        server.requests(&blob).len(),
        2,
        "genau ein kompletter Neuversuch"
    );
    assert!(!fx.games_dir().join("kaputt/game.exe").exists());
    assert!(fx.core.library()[0].installed_version.is_none());
}

#[tokio::test]
async fn archive_install_with_strip_prefix_and_update() {
    let server = TestServer::start().await;
    let zip1 = make_zip(&[
        ("Game/", b""),
        ("Game/game.exe", b"zip-exe"),
        ("Game/data/a.txt", b"A"),
        ("Game/data/b.txt", b"B"),
    ]);
    let s1 = sha(&zip1);
    server.put("dl/game-1.zip", zip1.clone());
    let build1 = json!({
        "platform": "any", "size": 9,
        "archive": { "url": "dl/game-1.zip", "format": "zip", "size": zip1.len(), "sha256": s1, "stripPrefix": "Game/" },
        "launch": { "executable": "game.exe" }
    });
    publish(
        &server,
        json!({}),
        "zippy",
        vec![("1.0.0".into(), build1.clone())],
    );
    let fx = Fixture::new(&server.base()).await;
    let key = fx.key("zippy");
    fx.core.enqueue(&key, JobKind::Install).unwrap();
    assert!(fx.wait_job(&key).await.is_none());
    let dir = fx.games_dir().join("zippy");
    assert_eq!(std::fs::read(dir.join("game.exe")).unwrap(), b"zip-exe");
    assert_eq!(std::fs::read(dir.join("data/a.txt")).unwrap(), b"A");
    assert!(!dir.join("Game").exists());

    // Update: b.txt entfällt
    let zip2 = make_zip(&[("Game/game.exe", b"zip-exe2"), ("Game/data/a.txt", b"A")]);
    server.put("dl/game-2.zip", zip2.clone());
    let build2 = json!({
        "platform": "any", "size": 9,
        "archive": { "url": "dl/game-2.zip", "size": zip2.len(), "sha256": sha(&zip2), "stripPrefix": "Game" },
        "launch": { "executable": "game.exe" }
    });
    publish(
        &server,
        json!({}),
        "zippy",
        vec![("2.0.0".into(), build2), ("1.0.0".into(), build1)],
    );
    fx.core.refresh_all().await;
    fx.core.enqueue(&key, JobKind::Update).unwrap();
    assert!(fx.wait_job(&key).await.is_none());
    assert_eq!(std::fs::read(dir.join("game.exe")).unwrap(), b"zip-exe2");
    assert!(!dir.join("data/b.txt").exists());
    assert!(dir.join("data/a.txt").exists());
}

#[tokio::test]
async fn archive_with_malicious_paths_is_rejected() {
    let server = TestServer::start().await;
    let evil = make_zip(&[("game.exe", b"x"), ("../evil.txt", b"boom")]);
    server.put("dl/evil.zip", evil.clone());
    let build = json!({
        "platform": "any", "size": 5,
        "archive": { "url": "dl/evil.zip", "size": evil.len(), "sha256": sha(&evil) },
        "launch": { "executable": "game.exe" }
    });
    publish(&server, json!({}), "evil", vec![("1.0.0".into(), build)]);
    let fx = Fixture::new(&server.base()).await;
    let key = fx.key("evil");
    fx.core.enqueue(&key, JobKind::Install).unwrap();
    let j = fx.wait_job(&key).await.expect("Job schlägt fehl");
    assert_eq!(j.state, JobState::Failed);
    assert!(j.error.unwrap().contains("unsicheren Pfad"));
    assert!(!fx.games_dir().join("evil.txt").exists());
    assert!(
        !fx.games_dir().join("evil/game.exe").exists(),
        "nichts eingesetzt"
    );

    // Weitere bösartige Einträge direkt gegen den Entpacker
    let tmp = tempfile::tempdir().unwrap();
    for name in [
        "/abs.txt",
        "C:/win.txt",
        "a\\..\\b.txt",
        "dir/../../x.txt",
        "NUL.txt",
        "a/./b.txt",
    ] {
        let z = make_zip(&[("ok.txt", b"1"), (name, b"2")]);
        let zp = tmp.path().join("t.zip");
        std::fs::write(&zp, z).unwrap();
        let out = tmp.path().join("out");
        let r = vibe_games_launcher_lib::install::archive::extract_zip(
            &zp,
            &out,
            None,
            1 << 20,
            &tokio_util::sync::CancellationToken::new(),
            |_| {},
        );
        assert!(r.is_err(), "{name} muss abgelehnt werden");
        assert!(
            !out.join("ok.txt").exists(),
            "{name}: vor der Prüfung wird nichts geschrieben"
        );
    }
    // Zip-Bombe (Größenlimit)
    let z = make_zip(&[("big.bin", &vec![0u8; 200_000])]);
    let zp = tmp.path().join("bomb.zip");
    std::fs::write(&zp, z).unwrap();
    let r = vibe_games_launcher_lib::install::archive::extract_zip(
        &zp,
        &tmp.path().join("bomb"),
        None,
        100_000,
        &tokio_util::sync::CancellationToken::new(),
        |_| {},
    );
    assert!(r.is_err());
}

#[tokio::test]
async fn repair_restores_corrupted_and_missing_files() {
    let server = TestServer::start().await;
    let b = files_build(
        &server,
        &[
            file("game.exe", b"original".to_vec()),
            file("data/x.txt", b"xxxx".to_vec()),
        ],
        "game.exe",
    );
    publish(&server, json!({}), "heil", vec![("1.0.0".into(), b)]);
    let fx = Fixture::new(&server.base()).await;
    let key = fx.key("heil");
    fx.core.enqueue(&key, JobKind::Install).unwrap();
    assert!(fx.wait_job(&key).await.is_none());
    let dir = fx.games_dir().join("heil");

    // Alles in Ordnung → nichts laden
    server.clear_log();
    fx.core.enqueue(&key, JobKind::Repair).unwrap();
    assert!(fx.wait_job(&key).await.is_none());
    assert!(server.requests("files/").is_empty());

    std::fs::write(dir.join("game.exe"), b"ORIGINAL").unwrap(); // gleiche Größe, anderer Inhalt
    std::fs::remove_file(dir.join("data/x.txt")).unwrap();
    fx.core.enqueue(&key, JobKind::Repair).unwrap();
    assert!(fx.wait_job(&key).await.is_none());
    assert_eq!(std::fs::read(dir.join("game.exe")).unwrap(), b"original");
    assert_eq!(std::fs::read(dir.join("data/x.txt")).unwrap(), b"xxxx");
    assert_eq!(server.requests("files/").len(), 2);
    let msgs = fx
        .sink
        .events
        .lock()
        .iter()
        .filter(|(e, _)| e == "notify")
        .map(|(_, p)| p["message"].to_string())
        .collect::<Vec<_>>();
    assert!(
        msgs.iter().any(|m| m.contains("2 Datei(en) repariert")),
        "{msgs:?}"
    );
}

#[tokio::test]
async fn token_refresh_on_expired_access_token() {
    let server = TestServer::start().await;
    let b = files_build(
        &server,
        &[
            file("game.exe", b"secret-exe".to_vec()),
            file("a.bin", big(10_000, 1)),
            file("b.bin", big(10_000, 2)),
        ],
        "game.exe",
    );
    let auth = json!({ "auth": { "mode": "account", "required": "downloads", "registration": true, "gameTokens": true } });
    publish(&server, auth, "geschuetzt", vec![("1.0.0".into(), b)]);
    server.state.protected.lock().push("files/".into());
    let fx = Fixture::new(&server.base()).await;
    let key = fx.key("geschuetzt");
    let sk = key.split(':').next().unwrap().to_string();
    let ctx = fx.core.ctx(&sk).unwrap();

    // Ohne Anmeldung: 401 → verständlicher Fehler
    fx.core.enqueue(&key, JobKind::Install).unwrap();
    let j = fx.wait_job(&key).await.unwrap();
    assert_eq!(j.state, JobState::Failed);
    assert!(j.error.unwrap().contains("anmelden"));
    fx.core.cancel(&key).unwrap();

    // Falsches Passwort
    let e = fx
        .core
        .auth
        .login(&ctx, "kapitaen", "falsch")
        .await
        .unwrap_err();
    assert_eq!(e.code(), "invalid_credentials");
    // Anmelden (Nutzername), Refresh-Token landet im Schlüsselbund (hier: Speicher)
    let user = fx
        .core
        .auth
        .login(&ctx, "kapitaen", "richtig-geheim")
        .await
        .unwrap();
    assert_eq!(user.username, "kapitaen");
    assert!(fx.core.auth.is_signed_in(&ctx).await);

    // Access-Token serverseitig ungültig machen → Engine erneuert genau einmal (3 parallele Downloads)
    server.expire_access_tokens();
    fx.core.enqueue(&key, JobKind::Install).unwrap();
    assert!(fx.wait_job(&key).await.is_none());
    assert_eq!(
        server.state.refresh_calls.load(Ordering::SeqCst),
        1,
        "Refresh nur einmal trotz paralleler Anfragen"
    );
    assert_eq!(
        std::fs::read(fx.games_dir().join("geschuetzt/game.exe")).unwrap(),
        b"secret-exe"
    );
    // Rotiertes Refresh-Token wurde gespeichert: ein weiterer Refresh funktioniert
    server.expire_access_tokens();
    let me = fx.core.auth.me(&ctx).await.unwrap();
    assert_eq!(me.username, "kapitaen");
    assert_eq!(server.state.refresh_calls.load(Ordering::SeqCst), 2);
    // Spiel-Token
    let gt = fx
        .core
        .auth
        .game_token(&ctx, "geschuetzt")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(gt.token, "game-token");

    // Refresh-Token widerrufen → lokal abgemeldet
    server.expire_access_tokens();
    server.state.refresh.lock().clear();
    let e = fx.core.auth.me(&ctx).await.unwrap_err();
    assert_eq!(e.code(), "invalid_token");
    assert!(!fx.core.auth.is_signed_in(&ctx).await);
    assert!(fx.core.auth.user(&ctx.base).is_none());

    // Abmelden löscht Geheimnisse
    fx.core
        .auth
        .login(&ctx, "k@example.org", "richtig-geheim")
        .await
        .unwrap();
    fx.core.auth.logout(&ctx).await.unwrap();
    assert!(!fx.core.auth.is_signed_in(&ctx).await);
}

#[tokio::test]
async fn credentials_only_go_to_source_origin() {
    let server = TestServer::start().await;
    let cdn = TestServer::start().await;
    let content = b"vom cdn".to_vec();
    let s = cdn.put_blob(&content);
    let build = json!({
        "platform": "any", "size": content.len(),
        "files": [{ "path": "game.exe", "size": content.len(), "sha256": s, "url": format!("{}files/{s}", cdn.base()) }],
        "launch": { "executable": "game.exe" }
    });
    let auth = json!({ "auth": { "mode": "key", "required": "all" } });
    publish(&server, auth, "cdn", vec![("1.0.0".into(), build)]);
    server.state.protected.lock().push("games/".into());
    server
        .state
        .keys
        .lock()
        .insert("geheimer-schluessel".into());
    let fx = Fixture::new(&server.base()).await;
    let lib = fx.core.library();
    assert!(lib[0].needs_auth, "Manifest braucht Schlüssel");
    let key = lib[0].key.clone();
    let sk = key.split(':').next().unwrap().to_string();
    let ctx = fx.core.ctx(&sk).unwrap();
    fx.core
        .auth
        .set_key(&ctx, "geheimer-schluessel")
        .await
        .unwrap();
    fx.core.refresh_all().await;
    assert!(!fx.core.library()[0].needs_auth);
    let man = server.requests("games/");
    assert_eq!(
        man.last().unwrap().auth.as_deref(),
        Some("geheimer-schluessel")
    );

    fx.core.enqueue(&key, JobKind::Install).unwrap();
    assert!(fx.wait_job(&key).await.is_none());
    let cdn_reqs = cdn.requests("files/");
    assert_eq!(cdn_reqs.len(), 1);
    assert!(
        cdn_reqs[0].auth.is_none(),
        "fremder Host bekommt keinen Schlüssel"
    );
}

#[tokio::test]
async fn catalog_uses_etag_and_offline_cache() {
    let server = TestServer::start().await;
    let b = files_build(&server, &[file("game.exe", b"x".to_vec())], "game.exe");
    publish(&server, json!({}), "offline", vec![("1.0.0".into(), b)]);
    let fx = Fixture::new(&server.base()).await;
    fx.core.refresh_all().await;
    let src = server.requests("source.json");
    assert_eq!(src.len(), 2);
    assert!(src[1].if_none_match.is_some(), "bedingte Anfrage");
    assert_eq!(src[1].status, 304);
    let Fixture { tmp, .. } = fx;
    let base = server.base();
    drop(server); // Source offline
                  // Neuer Launcher-Lauf mit demselben Datenordner
    let dirs = vibe_games_launcher_lib::config::DataDirs::new(tmp.path().join("data")).unwrap();
    let core = vibe_games_launcher_lib::core::Core::new(
        dirs,
        std::sync::Arc::new(vibe_games_launcher_lib::secrets::MemoryStore::default()),
        std::sync::Arc::new(vibe_games_launcher_lib::events::NullSink),
        vec![url::Url::parse(&base).unwrap()],
    )
    .unwrap();
    assert_eq!(core.library().len(), 1, "sofort aus dem Cache");
    core.refresh_all().await;
    let lib = core.library();
    assert_eq!(lib.len(), 1);
    assert_eq!(lib[0].title, "Spiel offline");
    let s = core.sources_info().await;
    assert_eq!(s[0].status, SourceStatus::Offline);
}

#[tokio::test]
async fn rejects_newer_protocol_and_invalid_manifests() {
    let server = TestServer::start().await;
    server.put_json(
        "source.json",
        &json!({ "protocol": 2, "id": "neu", "name": "Zukunft", "games": [] }),
    );
    let fx = Fixture::new(&server.base()).await;
    let s = fx.core.sources_info().await;
    assert_eq!(s[0].status, SourceStatus::Incompatible);
    assert!(s[0].error.as_deref().unwrap().contains("neueren Launcher"));

    // Manifest mit Pfad-Traversal wird nicht übernommen
    let server2 = TestServer::start().await;
    let s1 = server2.put_blob(b"x");
    let bad = json!({ "platform": "any", "size": 1, "files": [{ "path": "../x.exe", "size": 1, "sha256": s1 }], "launch": { "executable": "../x.exe" } });
    publish(&server2, json!({}), "boese", vec![("1.0.0".into(), bad)]);
    let fx2 = Fixture::new(&server2.base()).await;
    let lib = fx2.core.library();
    assert_eq!(lib.len(), 1);
    let d = fx2.core.game_detail(&lib[0].key).unwrap();
    assert!(d.manifest_error.is_some());
    assert!(fx2.core.enqueue(&lib[0].key, JobKind::Install).is_ok());
    let j = fx2.wait_job(&lib[0].key).await.unwrap();
    assert_eq!(j.state, JobState::Failed);
}

#[tokio::test]
async fn sources_can_be_added_disabled_and_restored() {
    let server = TestServer::start().await;
    let other = TestServer::start().await;
    let b = files_build(&server, &[file("game.exe", b"x".to_vec())], "game.exe");
    publish(&server, json!({}), "eins", vec![("1.0.0".into(), b)]);
    let b2 = files_build(&other, &[file("game.exe", b"y".to_vec())], "game.exe");
    publish(
        &other,
        json!({ "id": "andere", "name": "Andere Source" }),
        "zwei",
        vec![("1.0.0".into(), b2)],
    );
    let fx = Fixture::new(&server.base()).await;

    let p = fx
        .core
        .preview_source(&format!("{}source.json", other.base()))
        .await
        .unwrap();
    assert_eq!(p.name, "Andere Source");
    assert_eq!(p.game_count, 1);
    assert!(fx.core.preview_source("http://127.0.0.1:1/").await.is_err());
    assert!(
        fx.core.preview_source("http://example.com/").await.is_err(),
        "unverschlüsseltes http nur lokal"
    );

    let info = fx.core.add_source(&other.base()).await.unwrap();
    assert_eq!(info.name, "Andere Source");
    assert_eq!(fx.core.library().len(), 2);
    assert!(fx.core.add_source(&other.base()).await.is_err(), "doppelt");

    let default_key = fx
        .core
        .sources_info()
        .await
        .into_iter()
        .find(|s| s.is_default)
        .unwrap()
        .key;
    fx.core.remove_source(&default_key).await.unwrap(); // Default → nur deaktiviert
    let s = fx.core.sources_info().await;
    assert_eq!(s.len(), 2);
    assert!(!s.iter().find(|s| s.is_default).unwrap().enabled);
    assert_eq!(fx.core.library().len(), 1);
    fx.core.restore_default_sources().await.unwrap();
    assert_eq!(fx.core.library().len(), 2);

    fx.core.remove_source(&info.key).await.unwrap();
    assert_eq!(fx.core.sources_info().await.len(), 1);
    assert_eq!(fx.core.library().len(), 1);
}

#[tokio::test]
async fn auto_update_enqueues_updates() {
    let server = TestServer::start().await;
    let v1 = files_build(&server, &[file("game.exe", b"v1".to_vec())], "game.exe");
    publish(
        &server,
        json!({}),
        "auto",
        vec![("1.0.0".into(), v1.clone())],
    );
    let fx = Fixture::new(&server.base()).await;
    let key = fx.key("auto");
    fx.core.enqueue(&key, JobKind::Install).unwrap();
    assert!(fx.wait_job(&key).await.is_none());

    let v2 = files_build(&server, &[file("game.exe", b"v2".to_vec())], "game.exe");
    let mut beta = v2.clone();
    beta["files"][0]["sha256"] = json!(server.put_blob(b"b3"));
    let beta_ver = json!({ "version": "3.0.0-beta", "channel": "beta", "builds": [beta] });
    publish(
        &server,
        json!({}),
        "auto",
        vec![("2.0.0".into(), v2), ("1.0.0".into(), v1)],
    );
    // Beta-Version vorn einfügen
    let mut m: serde_json::Value =
        serde_json::from_slice(&server.state.files.lock()["games/auto/manifest.json"]).unwrap();
    m["versions"].as_array_mut().unwrap().insert(0, beta_ver);
    server.put_json("games/auto/manifest.json", &m);

    fx.core
        .update_settings(vibe_games_launcher_lib::models::SettingsPatch {
            auto_update: Some(true),
            ..Default::default()
        })
        .unwrap();
    fx.core.refresh_all().await;
    assert!(fx.wait_job(&key).await.is_none());
    assert_eq!(
        fx.core.library()[0].installed_version.as_deref(),
        Some("2.0.0")
    );

    // Kanal beta → Beta-Version
    fx.core
        .update_settings(vibe_games_launcher_lib::models::SettingsPatch {
            channel: Some("beta".into()),
            ..Default::default()
        })
        .unwrap();
    let core = fx.core.clone();
    let k = key.clone();
    fx.wait_until(|| {
        core.library()[0].installed_version.as_deref() == Some("3.0.0-beta")
            && core.job(&k).is_none()
    })
    .await;
    assert_eq!(
        std::fs::read(fx.games_dir().join("auto/game.exe")).unwrap(),
        b"b3"
    );
}
