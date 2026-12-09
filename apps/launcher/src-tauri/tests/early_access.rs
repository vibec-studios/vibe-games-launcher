//! Persönliche Kataloge (Early Access): `source.json` wird mit Anmeldung geladen, freigeschaltete Spiele
//! erscheinen nach dem Anmelden und verschwinden nach dem Abmelden wieder.

mod common;

use common::*;
use serde_json::json;
use vibe_games_launcher_lib::install::queue::JobKind;
use vibe_games_launcher_lib::models::LibraryGame;

/// Öffentliches Spiel `offen` plus Early-Access-Spiel `vorab`, das nur im persönlichen `source.json`
/// angemeldeter Konten steht und dessen Manifest eine Anmeldung verlangt.
fn setup(server: &TestServer) {
    let open = files_build(server, &[file("game.exe", b"offen".to_vec())], "game.exe");
    let auth = json!({ "auth": { "mode": "account", "required": "none", "registration": true } });
    publish(server, auth, "offen", vec![("1.0.0".into(), open)]);

    let ea = files_build(server, &[file("vorab.exe", b"vorab".to_vec())], "vorab.exe");
    server.put_json(
        "games/vorab/manifest.json",
        &json!({
            "protocol": 1, "id": "vorab", "title": "Vorab-Spiel", "latest": "0.1.0", "earlyAccess": true,
            "versions": [{ "version": "0.1.0", "builds": [ea] }]
        }),
    );
    server.state.protected.lock().push("games/vorab/".into());

    let mut personal: serde_json::Value =
        serde_json::from_slice(&server.state.files.lock()["source.json"]).unwrap();
    personal["games"].as_array_mut().unwrap().push(json!({
        "id": "vorab", "title": "Vorab-Spiel", "latestVersion": "0.1.0",
        "manifest": "games/vorab/manifest.json", "earlyAccess": true
    }));
    server.put_personal_json("source.json", &personal);
}

fn ids(lib: &[LibraryGame]) -> Vec<String> {
    let mut v: Vec<String> = lib.iter().map(|g| g.game_id.clone()).collect();
    v.sort();
    v
}

fn find<'a>(lib: &'a [LibraryGame], id: &str) -> &'a LibraryGame {
    lib.iter()
        .find(|g| g.game_id == id)
        .expect("Spiel in Bibliothek")
}

#[tokio::test]
async fn signed_in_user_gets_personal_catalog() {
    let server = TestServer::start().await;
    setup(&server);
    let fx = Fixture::new(&server.base()).await;

    // Abgemeldet: öffentliche Liste, keine Anmeldung an source.json
    assert_eq!(ids(&fx.core.library()), ["offen"]);
    assert!(server
        .requests("source.json")
        .iter()
        .all(|r| r.auth.is_none()));

    let key = fx.key("offen");
    let sk = key.split(':').next().unwrap().to_string();
    let ctx = fx.core.ctx(&sk).unwrap();
    fx.core
        .auth
        .login(&ctx, "kapitaen", "richtig-geheim")
        .await
        .unwrap();

    // Angemeldet: source.json mit Bearer → Early-Access-Spiel erscheint
    server.clear_log();
    fx.core.refresh_source(&sk).await.unwrap();
    let src = server.requests("source.json");
    assert_eq!(src.len(), 1);
    assert!(src[0].auth.is_some(), "angemeldet → Authorization");
    assert!(src[0].if_none_match.is_some(), "weiter bedingte Anfrage");
    assert_eq!(src[0].status, 200, "persönliche Liste hat ein anderes ETag");
    let lib = fx.core.library();
    assert_eq!(ids(&lib), ["offen", "vorab"]);
    let vorab = find(&lib, "vorab");
    assert!(vorab.early_access);
    assert!(vorab.listed);
    assert!(!vorab.needs_auth, "Manifest mit Anmeldung geladen");
    assert!(!find(&lib, "offen").early_access);
    let d = fx.core.game_detail(&vorab.key).unwrap();
    assert!(d.game.early_access);
    assert_eq!(d.game.title, "Vorab-Spiel");

    // Unveränderte persönliche Liste → 304
    server.clear_log();
    fx.core.refresh_source(&sk).await.unwrap();
    let src = server.requests("source.json");
    assert_eq!(src.len(), 1);
    assert_eq!(src[0].status, 304);
    assert_eq!(ids(&fx.core.library()), ["offen", "vorab"]);

    // Installieren klappt (Manifest hinter Anmeldung)
    let vkey = vorab.key.clone();
    fx.core.enqueue(&vkey, JobKind::Install).unwrap();
    assert!(fx.wait_job(&vkey).await.is_none());

    // Abmelden: öffentliche Liste, installiertes Spiel bleibt als „nicht mehr gelistet“
    fx.core.auth.logout(&ctx).await.unwrap();
    server.clear_log();
    fx.core.refresh_source(&sk).await.unwrap();
    let src = server.requests("source.json");
    assert_eq!(src.len(), 1);
    assert!(src[0].auth.is_none(), "abgemeldet → keine Authorization");
    assert_eq!(src[0].status, 200);
    let lib = fx.core.library();
    assert_eq!(ids(&lib), ["offen", "vorab"]);
    let vorab = find(&lib, "vorab");
    assert!(!vorab.listed);
    assert_eq!(vorab.installed_version.as_deref(), Some("0.1.0"));
    let d = fx.core.game_detail(&vkey).unwrap();
    assert!(!d.game.listed);

    // Nach dem Deinstallieren verschwindet es ganz
    fx.core.uninstall(&vkey).unwrap();
    assert_eq!(ids(&fx.core.library()), ["offen"]);
    let e = fx.core.game_detail(&vkey).unwrap_err();
    assert_eq!(e.code(), "not_found");
}

#[tokio::test]
async fn signed_in_without_cache_fetches_personal_catalog() {
    let server = TestServer::start().await;
    setup(&server);
    let fx = Fixture::new(&server.base()).await;
    let key = fx.key("offen");
    let sk = key.split(':').next().unwrap().to_string();
    let ctx = fx.core.ctx(&sk).unwrap();
    fx.core
        .auth
        .login(&ctx, "kapitaen", "richtig-geheim")
        .await
        .unwrap();

    // Ohne Cache ist die Anmelde-Konfiguration unbekannt: erst öffentlich, dann mit Anmeldung
    std::fs::remove_dir_all(fx.core.dirs.source_cache()).unwrap();
    server.clear_log();
    fx.core.refresh_source(&sk).await.unwrap();
    let src = server.requests("source.json");
    assert_eq!(src.len(), 2);
    assert!(src[0].auth.is_none());
    assert!(src[1].auth.is_some());
    assert_eq!(ids(&fx.core.library()), ["offen", "vorab"]);

    // Ungültiges Token: Server liefert die öffentliche Liste (kein 401), Spiel verschwindet
    server.expire_access_tokens();
    server.state.refresh.lock().clear();
    server.clear_log();
    fx.core.refresh_source(&sk).await.unwrap();
    let src = server.requests("source.json");
    assert_eq!(src.len(), 1);
    assert!(src[0].auth.is_some());
    assert_eq!(ids(&fx.core.library()), ["offen"]);
}
