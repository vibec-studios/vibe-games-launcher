//! Tauri-Commands – dünne Schicht über [`Core`]. Pfade kommen nie ungeprüft aus dem Frontend: Spiele und
//! Sources werden über Schlüssel adressiert, Ordner nur über den nativen Dialog gewählt.

use std::sync::Arc;

use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use url::Url;

use crate::catalog::SourcePreview;
use crate::core::Core;
use crate::error::{Error, Result};
use crate::install::installer::UninstallReport;
use crate::install::queue::{Job, JobKind};
use crate::models::*;

type CoreState<'a> = State<'a, Arc<Core>>;

#[tauri::command]
pub fn get_app_info(core: CoreState<'_>) -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION").into(),
        platform: vibe_source_protocol::current_platform().into(),
        data_dir: core.dirs.root.display().to_string(),
        default_sources: core.defaults.iter().map(|u| u.to_string()).collect(),
        self_update_check: !cfg!(debug_assertions)
            && std::env::var_os("VIBE_GAMES_NO_SELF_UPDATE").is_none(),
    }
}

// ---------------------------------------------------------------- Einstellungen

#[tauri::command]
pub fn get_settings(core: CoreState<'_>) -> SettingsDto {
    core.settings_dto()
}

#[tauri::command]
pub fn update_settings(core: CoreState<'_>, patch: SettingsPatch) -> Result<SettingsDto> {
    core.update_settings(patch)
}

/// Öffnet den nativen Ordner-Dialog und übernimmt die Auswahl (Abbruch → `None`).
#[tauri::command]
pub async fn choose_install_dir(
    app: AppHandle,
    core: CoreState<'_>,
) -> Result<Option<SettingsDto>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let current = core.settings_dto().install_dir;
    app.dialog()
        .file()
        .set_title("Installationsordner wählen")
        .set_directory(&current)
        .pick_folder(move |p| {
            let _ = tx.send(p);
        });
    let picked = rx
        .await
        .map_err(|_| Error::msg("Dialog wurde unerwartet geschlossen"))?;
    let Some(p) = picked else { return Ok(None) };
    let path = p
        .into_path()
        .map_err(|_| Error::new("validation_failed", "Ungültiger Ordner"))?;
    Ok(Some(core.set_install_dir(Some(path))?))
}

#[tauri::command]
pub fn reset_install_dir(core: CoreState<'_>) -> Result<SettingsDto> {
    core.set_install_dir(None)
}

// ---------------------------------------------------------------- Bibliothek

#[tauri::command]
pub fn get_library(core: CoreState<'_>) -> Vec<LibraryGame> {
    core.library()
}

#[tauri::command]
pub async fn refresh_library(core: CoreState<'_>) -> Result<Vec<LibraryGame>> {
    let c = core.inner().clone();
    c.refresh_all().await;
    Ok(c.library())
}

#[tauri::command]
pub fn get_game_detail(core: CoreState<'_>, key: String) -> Result<GameDetail> {
    core.game_detail(&key)
}

// ---------------------------------------------------------------- Sources

#[tauri::command]
pub async fn get_sources(core: CoreState<'_>) -> Result<Vec<SourceInfo>> {
    Ok(core.sources_info().await)
}

#[tauri::command]
pub async fn refresh_source(core: CoreState<'_>, key: String) -> Result<SourceInfo> {
    let c = core.inner().clone();
    c.refresh_source(&key).await?;
    c.source_info(&key).await
}

#[tauri::command]
pub async fn preview_source(core: CoreState<'_>, url: String) -> Result<SourcePreview> {
    core.preview_source(&url).await
}

#[tauri::command]
pub async fn add_source(core: CoreState<'_>, url: String) -> Result<SourceInfo> {
    core.inner().clone().add_source(&url).await
}

#[tauri::command]
pub async fn remove_source(core: CoreState<'_>, key: String) -> Result<()> {
    core.inner().clone().remove_source(&key).await
}

#[tauri::command]
pub async fn set_source_enabled(core: CoreState<'_>, key: String, enabled: bool) -> Result<()> {
    core.inner().clone().set_source_enabled(&key, enabled).await
}

#[tauri::command]
pub async fn restore_default_sources(core: CoreState<'_>) -> Result<()> {
    core.inner().clone().restore_default_sources().await
}

// ---------------------------------------------------------------- Downloads

#[tauri::command]
pub fn install_game(core: CoreState<'_>, key: String) -> Result<()> {
    core.enqueue(&key, JobKind::Install)
}

#[tauri::command]
pub fn update_game(core: CoreState<'_>, key: String) -> Result<()> {
    core.enqueue(&key, JobKind::Update)
}

#[tauri::command]
pub fn verify_game(core: CoreState<'_>, key: String) -> Result<()> {
    core.enqueue(&key, JobKind::Repair)
}

#[tauri::command]
pub fn pause_download(core: CoreState<'_>, key: String) -> Result<()> {
    core.pause(&key)
}

#[tauri::command]
pub fn resume_download(core: CoreState<'_>, key: String) -> Result<()> {
    core.resume(&key)
}

#[tauri::command]
pub fn cancel_download(core: CoreState<'_>, key: String) -> Result<()> {
    core.cancel(&key)
}

#[tauri::command]
pub fn get_downloads(core: CoreState<'_>) -> Vec<Job> {
    core.jobs()
}

#[tauri::command]
pub fn uninstall_game(core: CoreState<'_>, key: String) -> Result<UninstallReport> {
    core.uninstall(&key)
}

#[tauri::command]
pub fn open_install_dir(app: AppHandle, core: CoreState<'_>, key: String) -> Result<()> {
    let dir = core.install_dir_of(&key)?;
    app.opener()
        .open_path(dir.display().to_string(), None::<&str>)
        .map_err(|e| Error::msg(format!("Ordner konnte nicht geöffnet werden: {e}")))
}

#[tauri::command]
pub async fn launch_game(core: CoreState<'_>, key: String) -> Result<()> {
    core.inner().clone().launch(&key).await
}

#[tauri::command]
pub fn stop_game(core: CoreState<'_>, key: String) -> Result<()> {
    core.stop_game(&key)
}

#[tauri::command]
pub async fn check_game_update(core: CoreState<'_>, key: String) -> Result<UpdateCheck> {
    core.inner().clone().check_game_update(&key).await
}

// ---------------------------------------------------------------- Konten

async fn after_auth_change(core: &Arc<Core>, source_key: &str) {
    // Manifeste/Medien hinter Anmeldung neu laden.
    let c = core.clone();
    let k = source_key.to_string();
    tokio::spawn(async move {
        let _ = c.refresh_source(&k).await;
    });
}

#[tauri::command]
pub async fn account_register(
    core: CoreState<'_>,
    source_key: String,
    email: String,
    username: String,
    password: String,
) -> Result<AccountInfo> {
    let ctx = core.ctx(&source_key)?;
    let u = core
        .auth
        .register(&ctx, &email, &username, &password)
        .await?;
    after_auth_change(core.inner(), &source_key).await;
    Ok(AccountInfo {
        id: u.id,
        username: u.username,
        email: u.email,
    })
}

#[tauri::command]
pub async fn account_login(
    core: CoreState<'_>,
    source_key: String,
    login: String,
    password: String,
) -> Result<AccountInfo> {
    let ctx = core.ctx(&source_key)?;
    let u = core.auth.login(&ctx, &login, &password).await?;
    after_auth_change(core.inner(), &source_key).await;
    Ok(AccountInfo {
        id: u.id,
        username: u.username,
        email: u.email,
    })
}

#[tauri::command]
pub async fn account_logout(core: CoreState<'_>, source_key: String) -> Result<()> {
    let ctx = core.ctx(&source_key)?;
    core.auth.logout(&ctx).await?;
    after_auth_change(core.inner(), &source_key).await;
    Ok(())
}

#[tauri::command]
pub async fn account_me(core: CoreState<'_>, source_key: String) -> Result<AccountInfo> {
    let ctx = core.ctx(&source_key)?;
    let u = core.auth.me(&ctx).await?;
    Ok(AccountInfo {
        id: u.id,
        username: u.username,
        email: u.email,
    })
}

#[tauri::command]
pub async fn account_change_password(
    core: CoreState<'_>,
    source_key: String,
    current: String,
    new: String,
) -> Result<()> {
    let ctx = core.ctx(&source_key)?;
    core.auth.change_password(&ctx, &current, &new).await
}

#[tauri::command]
pub async fn set_access_key(core: CoreState<'_>, source_key: String, key: String) -> Result<()> {
    let ctx = core.ctx(&source_key)?;
    if ctx.auth.mode != vibe_source_protocol::AuthMode::Key {
        return Err(Error::new(
            "no_keys",
            "Diese Source verwendet keine Zugangsschlüssel",
        ));
    }
    core.auth.set_key(&ctx, &key).await?;
    after_auth_change(core.inner(), &source_key).await;
    Ok(())
}

#[tauri::command]
pub async fn clear_access_key(core: CoreState<'_>, source_key: String) -> Result<()> {
    let ctx = core.ctx(&source_key)?;
    core.auth.clear_key(&ctx).await?;
    after_auth_change(core.inner(), &source_key).await;
    Ok(())
}

// ---------------------------------------------------------------- Sonstiges

/// Öffnet einen Link im System-Browser (nur `http(s)`/`mailto`).
#[tauri::command]
pub fn open_external(app: AppHandle, url: String) -> Result<()> {
    let u = Url::parse(&url).map_err(|_| Error::new("invalid_url", "Ungültiger Link"))?;
    if !matches!(u.scheme(), "http" | "https" | "mailto") {
        return Err(Error::new(
            "invalid_url",
            "Nur Web-Links können geöffnet werden",
        ));
    }
    app.opener()
        .open_url(u.as_str(), None::<&str>)
        .map_err(|e| Error::msg(format!("Link konnte nicht geöffnet werden: {e}")))
}
