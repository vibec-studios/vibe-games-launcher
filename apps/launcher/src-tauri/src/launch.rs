//! Spiele starten: Startbefehl aus dem Manifest prüfen und ohne Shell ausführen.
//!
//! * `executable` und `workingDir` werden mit [`join_safe`] aufgelöst und müssen (auch nach Auflösen von
//!   Symlinks) im Installationsordner liegen.
//! * Argumente gehen als Liste an den Prozess – keine Shell, keine Platzhalter.
//! * Umgebungsvariablen: `env` aus dem Manifest, danach die Launcher-Variablen (PROTOCOL.md §3 „Start“),
//!   die Manifest-Werte gleichen Namens überschreiben.
//! * Unter Windows ohne Konsolenfenster (`CREATE_NO_WINDOW`).

use std::path::PathBuf;
use std::process::Stdio;

use url::Url;
use vibe_source_protocol::{join_safe, launch_env};

use crate::error::{Error, Result};
use crate::install::db::InstalledGame;

#[derive(Debug, Clone)]
pub struct LaunchPlan {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
}

/// Variablen, die immer gesetzt werden.
pub fn base_env(source: &Url, game_id: &str, version: &str) -> Vec<(String, String)> {
    vec![
        (launch_env::SOURCE.into(), source.to_string()),
        (launch_env::GAME_ID.into(), game_id.into()),
        (launch_env::VERSION.into(), version.into()),
    ]
}

fn reserved(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    upper.starts_with("VIBE_GAMES_") || upper == launch_env::MULTIPLAYER_URL
}

fn valid_env_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('=') && !name.contains('\0')
}

/// Baut den Startplan und prüft alle Pfade.
pub fn plan(game: &InstalledGame, launcher_env: Vec<(String, String)>) -> Result<LaunchPlan> {
    let dir = &game.install_dir;
    let root = dunce_canonical(dir).map_err(|_| {
        Error::new(
            "not_installed",
            "Installationsordner fehlt – bitte Dateien prüfen",
        )
    })?;
    let program = join_safe(dir, &game.launch.executable)?;
    let program_c = dunce_canonical(&program).map_err(|_| {
        Error::new(
            "missing_executable",
            format!(
                "Startdatei `{}` fehlt – bitte Dateien prüfen",
                game.launch.executable
            ),
        )
    })?;
    if !program_c.starts_with(&root) {
        return Err(Error::new(
            "unsafe_path",
            "Die Startdatei liegt außerhalb des Installationsordners",
        ));
    }
    if !program_c.is_file() {
        return Err(Error::new(
            "missing_executable",
            "Die Startdatei ist keine Datei",
        ));
    }
    let cwd = match game.launch.working_dir.as_deref() {
        None | Some("") | Some(".") => root.clone(),
        Some(wd) => {
            let p = join_safe(dir, wd)?;
            let c = dunce_canonical(&p)
                .map_err(|_| Error::new("missing_dir", format!("Arbeitsordner `{wd}` fehlt")))?;
            if !c.starts_with(&root) || !c.is_dir() {
                return Err(Error::new(
                    "unsafe_path",
                    "Der Arbeitsordner liegt außerhalb des Installationsordners",
                ));
            }
            c
        }
    };
    let mut env: Vec<(String, String)> = game
        .launch
        .env
        .iter()
        .filter(|(k, v)| valid_env_name(k) && !reserved(k) && !v.contains('\0'))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    env.extend(launcher_env);
    if game.launch.args.iter().any(|a| a.contains('\0')) {
        return Err(Error::new("invalid_build", "Ungültige Startargumente"));
    }
    Ok(LaunchPlan {
        program: program_c,
        args: game.launch.args.clone(),
        cwd,
        env,
    })
}

/// Kanonischer Pfad ohne `\\?\`-Präfix unter Windows (damit `starts_with` zuverlässig vergleicht).
fn dunce_canonical(p: &std::path::Path) -> std::io::Result<PathBuf> {
    let c = std::fs::canonicalize(p)?;
    #[cfg(windows)]
    {
        let s = c.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            if !rest.starts_with("UNC\\") {
                return Ok(PathBuf::from(rest));
            }
        }
    }
    Ok(c)
}

/// Startet den Prozess (ohne Shell).
pub fn spawn(plan: &LaunchPlan) -> Result<tokio::process::Child> {
    let mut cmd = tokio::process::Command::new(&plan.program);
    // Launcher-eigene Variablen (VIBE_GAMES_DATA_DIR, …_SECRETS usw.) nicht ans Spiel vererben –
    // das Spiel sieht nur die in §3 definierten Werte aus dem Plan.
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("VIBE_GAMES_")
        {
            cmd.env_remove(&k);
        }
    }
    cmd.args(&plan.args)
        .current_dir(&plan.cwd)
        .envs(plan.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(false);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().map_err(|e| {
        Error::new(
            "launch_failed",
            format!("Spiel konnte nicht gestartet werden: {e}"),
        )
    })
}

/// Zeit, die ein Spiel nach der Bitte zum Beenden bekommt (Speichern beim Schließen), bevor der
/// Launcher es hart beendet.
pub const STOP_GRACE: std::time::Duration = std::time::Duration::from_secs(8);

fn helper(program: &str) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new(program);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Bittet das Spiel, sich selbst zu beenden: unter Windows schließt `taskkill` (ohne `/F`) die Fenster des
/// Prozessbaums – wie ein Klick auf „X“, das Spiel kann noch speichern; unter Unix `SIGTERM`.
pub async fn request_close(pid: u32) {
    #[cfg(windows)]
    let res = helper("taskkill")
        .args(["/PID", &pid.to_string(), "/T"])
        .status()
        .await;
    #[cfg(not(windows))]
    let res = helper("kill")
        .args(["-TERM", &pid.to_string()])
        .status()
        .await;
    if let Err(e) = res {
        tracing::warn!("Beenden von PID {pid} anfragen: {e}");
    }
}

/// Beendet das Spiel hart (unter Windows samt Kindprozessen).
pub async fn force_kill(child: &mut tokio::process::Child) {
    #[cfg(windows)]
    if let Some(pid) = child.id() {
        let _ = helper("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .status()
            .await;
    }
    if let Err(e) = child.start_kill() {
        tracing::debug!("Kill: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install::db::InstallMode;
    use vibe_source_protocol::LaunchConfig;

    fn game(dir: PathBuf, exe: &str) -> InstalledGame {
        InstalledGame {
            source: "http://127.0.0.1:1/".into(),
            game_id: "g".into(),
            title: "G".into(),
            version: "1.0.0".into(),
            platform: "any".into(),
            install_dir: dir,
            mode: InstallMode::Files,
            files: vec![],
            launch: LaunchConfig {
                executable: exe.into(),
                args: vec!["--fullscreen".into(), "a b".into()],
                working_dir: Some("data".into()),
                env: [
                    ("FOO".to_string(), "bar".to_string()),
                    ("VIBE_GAMES_TOKEN".to_string(), "fake".to_string()),
                ]
                .into(),
            },
            installed_at: String::new(),
            updated_at: String::new(),
            playtime_secs: 0,
            last_played: None,
        }
    }

    #[test]
    fn plans_with_checked_paths_and_env() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(t.path().join("bin")).unwrap();
        std::fs::create_dir_all(t.path().join("data")).unwrap();
        std::fs::write(t.path().join("bin/game.exe"), b"x").unwrap();
        let g = game(t.path().to_path_buf(), "bin/game.exe");
        let base = Url::parse("http://127.0.0.1:1/").unwrap();
        let p = plan(&g, base_env(&base, "g", "1.0.0")).unwrap();
        assert!(p.program.ends_with("game.exe"));
        assert!(p.cwd.ends_with("data"));
        assert_eq!(p.args, vec!["--fullscreen", "a b"]);
        assert!(p.env.contains(&("FOO".into(), "bar".into())));
        // Manifest darf Launcher-Variablen nicht vorgeben
        assert!(!p
            .env
            .iter()
            .any(|(k, v)| k == "VIBE_GAMES_TOKEN" && v == "fake"));
        assert!(p.env.contains(&("VIBE_GAMES_GAME_ID".into(), "g".into())));
    }

    #[test]
    fn rejects_unsafe_or_missing() {
        let t = tempfile::tempdir().unwrap();
        let g = game(t.path().to_path_buf(), "../outside.exe");
        assert_eq!(plan(&g, vec![]).unwrap_err().code(), "unsafe_path");
        let g = game(t.path().to_path_buf(), "missing.exe");
        assert_eq!(plan(&g, vec![]).unwrap_err().code(), "missing_executable");
        let mut g = game(t.path().to_path_buf(), "x.exe");
        std::fs::write(t.path().join("x.exe"), b"x").unwrap();
        g.launch.working_dir = Some("../..".into());
        assert_eq!(plan(&g, vec![]).unwrap_err().code(), "unsafe_path");
    }
}
