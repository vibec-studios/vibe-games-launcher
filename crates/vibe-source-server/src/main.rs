//! `vibe-source-server` – Mini-Source-Server für den Vibe Games Launcher.
//!
//! Startet [`vibe_source_host`] mit Zugangsschlüssel-Anmeldung (`auth.mode = "key"`). Konfiguration über
//! Umgebungsvariablen (siehe `docs/SELF-HOSTING.md`), zusätzlich `BIND` (Standard `0.0.0.0:8080`).
//!
//! `vibe-source-server healthcheck` prüft `GET /health` des laufenden Servers (für Docker-`HEALTHCHECK`).

#![forbid(unsafe_code)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::process::ExitCode;
use std::time::Duration;

use tracing_subscriber::EnvFilter;
use vibe_source_host::{DownloadAuthMode, SourceHost, SourceHostConfig, SourceHostOptions};

#[cfg(feature = "embed-admin-ui")]
mod embedded {
    use std::borrow::Cow;

    use rust_embed::RustEmbed;

    #[derive(RustEmbed)]
    // Pfad relativ zum Crate-Verzeichnis
    #[folder = "../../admin-ui/dist"]
    struct Dist;

    pub struct EmbeddedUi;

    impl vibe_source_host::AdminUiAssets for EmbeddedUi {
        fn get(&self, path: &str) -> Option<Cow<'static, [u8]>> {
            Dist::get(path).map(|f| f.data)
        }
    }
}

fn bind_addr() -> String {
    std::env::var("BIND")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "0.0.0.0:8080".into())
}

/// Minimaler HTTP-Check ohne zusätzliche Abhängigkeiten (das Runtime-Image hat kein curl).
fn healthcheck() -> ExitCode {
    let bind = bind_addr();
    let port = bind.rsplit(':').next().unwrap_or("8080");
    let addr = format!("127.0.0.1:{port}");
    let run = || -> std::io::Result<bool> {
        let sock = addr
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| std::io::Error::other("Adresse"))?;
        let mut s = TcpStream::connect_timeout(&sock, Duration::from_secs(3))?;
        s.set_read_timeout(Some(Duration::from_secs(5)))?;
        s.write_all(format!("GET /health HTTP/1.0\r\nHost: {addr}\r\n\r\n").as_bytes())?;
        let mut buf = String::new();
        s.read_to_string(&mut buf)?;
        Ok(buf.starts_with("HTTP/1.0 200") || buf.starts_with("HTTP/1.1 200"))
    };
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = term => {},
    }
    tracing::info!("Fahre herunter …");
}

#[tokio::main]
async fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("healthcheck") {
        return healthcheck();
    }
    tracing_subscriber::fmt()
        // Keine Farbcodes in `docker logs`/Dateien
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stdout()))
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let config = match SourceHostConfig::from_env() {
        Ok(c) => c,
        Err(e) => {
            tracing::error!("{e}");
            return ExitCode::FAILURE;
        }
    };
    #[allow(unused_mut)]
    let mut options = SourceHostOptions {
        product: "vibe-source-server".into(),
        product_name: "Vibe Source".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        download_auth: DownloadAuthMode::AccessKeys,
        ..Default::default()
    };
    #[cfg(feature = "embed-admin-ui")]
    {
        options.admin_ui = Some(std::sync::Arc::new(embedded::EmbeddedUi));
    }

    tracing::info!(data_dir = %config.data_dir.display(), public_url = %config.public_url, storage = ?config.storage, "Starte vibe-source-server {}", env!("CARGO_PKG_VERSION"));
    let host = match SourceHost::new(config, options).await {
        Ok(h) => h,
        Err(e) => {
            tracing::error!("Start fehlgeschlagen: {e}");
            return ExitCode::FAILURE;
        }
    };
    let background = host.spawn_background();
    let bind = bind_addr();
    let listener = match tokio::net::TcpListener::bind(&bind).await {
        Ok(l) => l,
        Err(e) => {
            tracing::error!("Kann {bind} nicht binden: {e}");
            return ExitCode::FAILURE;
        }
    };
    tracing::info!("Lausche auf http://{bind} – Admin-UI unter /admin/");
    let app = host.router();
    let res = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await;
    host.shutdown();
    background.shutdown().await;
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("Server-Fehler: {e}");
            ExitCode::FAILURE
        }
    }
}
