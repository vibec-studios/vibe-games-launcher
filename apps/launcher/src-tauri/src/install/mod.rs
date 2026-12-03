//! Download- und Installations-Engine.
//!
//! * [`db`] – installierte Spiele (`installed.json`) mit der Liste der verwalteten Dateien
//! * [`progress`] – Fortschritt (Bytes, Geschwindigkeit, Restzeit)
//! * [`download`] – einzelne Datei mit Range-Resume aus `.part`-Dateien und SHA-256-Prüfung
//! * [`archive`] – sicheres Entpacken von ZIP-Archiven
//! * [`installer`] – Installieren/Aktualisieren/Reparieren/Deinstallieren eines Builds
//! * [`queue`] – Warteschlange (ein aktives Spiel), Pause/Fortsetzen/Abbrechen

pub mod archive;
pub mod db;
pub mod download;
pub mod installer;
pub mod progress;
pub mod queue;

/// Name des Staging-Ordners im Installationsordner (Downloads landen erst hier).
pub const STAGING_DIR: &str = ".vibe-staging";
/// Parallele Datei-Downloads innerhalb eines Spiels.
pub const PARALLEL_DOWNLOADS: usize = 4;
