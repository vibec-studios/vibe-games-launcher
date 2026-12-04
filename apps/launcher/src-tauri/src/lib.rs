//! Vibe Games – Desktop-Launcher.
//!
//! Aufbau:
//! * [`core`] – Zustand und Logik (Sources, Bibliothek, Installationen, Spielen), ohne Tauri-Abhängigkeit
//! * [`catalog`] – `source.json`/Manifeste laden (ETag, Offline-Cache, Validierung)
//! * [`auth`] – Konten und Zugangsschlüssel (Schlüsselbund, Token-Refresh)
//! * [`install`] – Download-/Installations-Engine mit Warteschlange
//! * [`launch`] – Spiele starten
//! * [`media`] – Medien-Proxy (`vgmedia:`)
//! * [`commands`] – Tauri-Commands für das Frontend

pub mod auth;
pub mod catalog;
pub mod commands;
pub mod config;
pub mod core;
pub mod error;
pub mod events;
pub mod http;
pub mod install;
pub mod launch;
pub mod media;
pub mod models;
pub mod secrets;
pub mod store;
pub mod util;

use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager};

use crate::core::Core;
use crate::events::EventSink;

/// Leitet Kern-Events an das Fenster weiter.
struct TauriSink(AppHandle);

impl EventSink for TauriSink {
    fn emit(&self, event: &str, payload: serde_json::Value) {
        let _ = self.0.emit(event, payload);
    }
}

fn init_logging(dir: &std::path::Path) {
    use tracing_subscriber::EnvFilter;
    let _ = std::fs::create_dir_all(dir);
    let path = dir.join("launcher.log");
    // Einfache Rotation: große Logs beim Start beiseitelegen.
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 5 * 1024 * 1024) {
        let _ = std::fs::rename(&path, dir.join("launcher.old.log"));
    }
    let filter = EnvFilter::try_from_env("VIBE_GAMES_LOG")
        .unwrap_or_else(|_| EnvFilter::new("info,vibe_games_launcher_lib=debug"));
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_target(false);
    match std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        Ok(file) => {
            let _ = builder.with_writer(std::sync::Mutex::new(file)).try_init();
        }
        Err(_) => {
            let _ = builder.try_init();
        }
    }
}

fn media_response(
    status: u16,
    content_type: &str,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
) -> tauri::http::Response<Vec<u8>> {
    let mut b = tauri::http::Response::builder()
        .status(status)
        .header("Content-Type", content_type)
        .header("Cache-Control", "max-age=3600")
        .header("X-Content-Type-Options", "nosniff");
    for (k, v) in headers {
        b = b.header(k, v);
    }
    b.body(body)
        .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()))
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol("vgmedia", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let path = request.uri().path().to_string();
            let range = request
                .headers()
                .get("range")
                .and_then(|v| v.to_str().ok())
                .map(String::from);
            tauri::async_runtime::spawn(async move {
                let Some(core) = app.try_state::<Arc<Core>>().map(|s| s.inner().clone()) else {
                    responder.respond(media_response(503, "text/plain", vec![], vec![]));
                    return;
                };
                let Some((key, url)) = media::parse_media_path(&path) else {
                    responder.respond(media_response(400, "text/plain", vec![], vec![]));
                    return;
                };
                match core.media(&key, &url, range).await {
                    Ok(r) => responder.respond(media_response(
                        r.status,
                        &r.content_type,
                        r.headers,
                        r.body,
                    )),
                    Err(e) => {
                        tracing::debug!("Medium {url}: {e}");
                        let status = if e.code() == "forbidden" { 403 } else { 502 };
                        responder.respond(media_response(status, "text/plain", vec![], vec![]));
                    }
                }
            });
        })
        .setup(|app| {
            let system_dir = app
                .path()
                .app_data_dir()
                .expect("App-Datenordner unbekannt");
            let root = config::resolve_data_root(system_dir);
            let dirs = config::DataDirs::new(&root)?;
            init_logging(&dirs.logs());
            tracing::info!(
                "Vibe Games {} startet, Datenordner {}",
                env!("CARGO_PKG_VERSION"),
                root.display()
            );
            let secrets = secrets::from_env(dirs.secrets_file());
            let sink: Arc<dyn EventSink> = Arc::new(TauriSink(app.handle().clone()));
            let defaults = config::default_sources();
            tracing::info!(
                "Default-Sources: {:?}",
                defaults.iter().map(|u| u.as_str()).collect::<Vec<_>>()
            );
            let core = Core::new(dirs, secrets, sink, defaults)?;
            app.manage(core.clone());
            tauri::async_runtime::spawn(async move { core.start() });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            commands::get_settings,
            commands::update_settings,
            commands::choose_install_dir,
            commands::reset_install_dir,
            commands::get_library,
            commands::refresh_library,
            commands::get_game_detail,
            commands::get_sources,
            commands::refresh_source,
            commands::preview_source,
            commands::add_source,
            commands::remove_source,
            commands::set_source_enabled,
            commands::restore_default_sources,
            commands::install_game,
            commands::update_game,
            commands::verify_game,
            commands::pause_download,
            commands::resume_download,
            commands::cancel_download,
            commands::get_downloads,
            commands::uninstall_game,
            commands::open_install_dir,
            commands::launch_game,
            commands::stop_game,
            commands::check_game_update,
            commands::account_register,
            commands::account_login,
            commands::account_logout,
            commands::account_me,
            commands::account_change_password,
            commands::set_access_key,
            commands::clear_access_key,
            commands::open_external,
        ])
        .run(tauri::generate_context!())
        .expect("Vibe Games konnte nicht gestartet werden");
}
