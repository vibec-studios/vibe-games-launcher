//! Katalog-Dokumente: `GET /source.json` und `GET /games/<id>/manifest.json`.
//!
//! Alle URL-Felder dürfen absolut (`https://…`) oder relativ zur Basis-URL der Source sein
//! (siehe [`crate::urls::resolve_url`]). Zeitstempel sind RFC-3339-Strings (UTC empfohlen).
//! Unbekannte Felder werden beim Lesen ignoriert (Vorwärtskompatibilität).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

fn is_false(b: &bool) -> bool {
    !*b
}

/// `GET /source.json` – Beschreibung einer Source und Liste ihrer Spiele.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SourceIndex {
    /// Protokollversion des Dokuments (aktuell `1`).
    pub protocol: u32,
    /// Stabile, kurze Kennung der Source (`[a-z0-9][a-z0-9._-]*`), z. B. `henny-games`.
    pub id: String,
    /// Anzeigename, z. B. „Vibe Games“.
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Quadratisches Icon (PNG/SVG/WebP, empfohlen ≥ 256 px).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    /// Anmeldung/Zugriffsschutz der Source.
    #[serde(default)]
    pub auth: SourceAuth,
    /// Zusatzdienste der Source (z. B. Multiplayer).
    #[serde(default, skip_serializing_if = "Services::is_empty")]
    pub services: Services,
    /// Zeitpunkt der letzten Katalogänderung.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// Sichtbare Spiele der Source (versteckte Spiele fehlen).
    #[serde(default)]
    pub games: Vec<GameSummary>,
}

/// Zugriffsschutz einer Source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SourceAuth {
    /// Art der Anmeldung.
    #[serde(default)]
    pub mode: AuthMode,
    /// Wofür eine Anmeldung nötig ist.
    #[serde(default)]
    pub required: AuthRequired,
    /// Basis der Konto-API relativ zur Source-Basis (Standard `api/v1`), nur bei `mode = "account"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api: Option<String>,
    /// Ob Registrieren über die API möglich ist (`POST <api>/auth/register`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub registration: bool,
    /// Ob die Source Spiel-Tokens ausgibt (`POST <api>/auth/game-token`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub game_tokens: bool,
    /// Optionale Web-Seite für Konto-Verwaltung / Passwort vergessen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_url: Option<String>,
}

impl SourceAuth {
    /// Basis der Konto-API (relativ), Standard `api/v1`.
    pub fn api_base(&self) -> &str {
        self.api.as_deref().unwrap_or("api/v1")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum AuthMode {
    /// Keine Anmeldung.
    #[default]
    None,
    /// Konten mit E-Mail/Nutzername/Passwort über die Konto-API (siehe [`crate::account`]).
    Account,
    /// Zugangsschlüssel, den der Betreiber vergibt; der Launcher schickt ihn als `Authorization: Bearer <key>`.
    Key,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum AuthRequired {
    /// Alles öffentlich.
    #[default]
    None,
    /// Katalog öffentlich, Dateien (`files/…`, Archive) nur mit Anmeldung.
    Downloads,
    /// Auch Manifeste und Medien nur mit Anmeldung (`source.json` bleibt immer öffentlich).
    All,
}

/// Zusatzdienste einer Source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct Services {
    /// Basis-URL der Multiplayer-API (Henny Multiplayer-Services), wird Spielen als `HENNY_MP_URL` übergeben.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multiplayer: Option<String>,
}

impl Services {
    pub fn is_empty(&self) -> bool {
        self.multiplayer.is_none()
    }
}

/// Kurzeintrag eines Spiels in `source.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GameSummary {
    /// Stabile Spiel-ID (`[a-z0-9][a-z0-9._-]*`, max. 64 Zeichen).
    pub id: String,
    pub title: String,
    /// Ein Satz für die Kachel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Breites Hintergrundbild (16:9 oder breiter), auch für die Kachel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banner: Option<String>,
    /// Kachelbild (Hochformat 2:3 oder 16:9); fehlt es, nimmt der Launcher das Banner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    /// Neueste stabile Version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Plattformen, für die es Builds gibt (siehe [`crate::platform`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub platforms: Vec<String>,
    /// URL des Manifests, Standard `games/<id>/manifest.json`.
    pub manifest: String,
    /// Nur für Mitglieder eines Early-Access-Programms sichtbar (persönliches `source.json`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub early_access: bool,
}

/// `GET /games/<id>/manifest.json` – vollständige Beschreibung eines Spiels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GameManifest {
    pub protocol: u32,
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Lange Beschreibung (Markdown, ohne HTML).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub developer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub website: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Großes Hintergrundbild der Detailseite.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banner: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    /// Schriftzug/Logo (transparent), optional über dem Banner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<String>,
    /// Bildergalerie (Screenshots, Videos).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gallery: Vec<MediaItem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Link>,
    /// Neueste stabile Version (muss in `versions` vorkommen).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// Versionen, **neueste zuerst**. Jede Version trägt ihr eigenes Update-Log.
    #[serde(default)]
    pub versions: Vec<GameVersion>,
    /// Spiel im Early Access (nur für freigeschaltete Konten abrufbar).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub early_access: bool,
}

impl GameManifest {
    /// Die Version, auf die der Launcher installiert/aktualisiert (für einen Kanal).
    /// `stable`: `latest`, sonst erste stabile Version. Andere Kanäle: neueste Version des Kanals
    /// oder – falls neuer – die stabile.
    pub fn target_version(&self, channel: &str) -> Option<&GameVersion> {
        let stable = self
            .latest
            .as_deref()
            .and_then(|v| self.version(v))
            .or_else(|| self.versions.iter().find(|v| v.channel == Channel::Stable));
        if channel == "stable" {
            return stable;
        }
        let pos_stable =
            stable.and_then(|s| self.versions.iter().position(|v| v.version == s.version));
        let pos_chan = self
            .versions
            .iter()
            .position(|v| v.channel.as_str() == channel);
        match (pos_chan, pos_stable) {
            (Some(c), Some(s)) if c < s => self.versions.get(c),
            (Some(c), None) => self.versions.get(c),
            _ => stable,
        }
    }

    pub fn version(&self, version: &str) -> Option<&GameVersion> {
        self.versions.iter().find(|v| v.version == version)
    }
}

/// Bild oder Video der Galerie.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct MediaItem {
    #[serde(default)]
    pub kind: MediaKind,
    pub url: String,
    /// Kleine Vorschau (optional; sonst `url`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    #[default]
    Image,
    Video,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Link {
    pub label: String,
    pub url: String,
}

/// Release-Kanal einer Version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    #[default]
    Stable,
    Beta,
    /// Weitere Kanäle (z. B. `nightly`), als freier String.
    #[serde(untagged)]
    Other(String),
}

impl Channel {
    pub fn as_str(&self) -> &str {
        match self {
            Channel::Stable => "stable",
            Channel::Beta => "beta",
            Channel::Other(s) => s,
        }
    }
}

/// Eine veröffentlichte Version mit Update-Log und Builds je Plattform.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GameVersion {
    /// Versionskennung (frei, empfohlen SemVer ohne `v`, z. B. `0.3.0`). Eindeutig je Spiel.
    pub version: String,
    /// Titel der Version, z. B. „Waffen, Nebenmissionen & lebendigere Insel“.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub released_at: Option<String>,
    #[serde(default)]
    pub channel: Channel,
    /// Update-Log dieser Version (Markdown).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changelog: Option<String>,
    #[serde(default)]
    pub builds: Vec<Build>,
}

impl GameVersion {
    /// Bester Build für eine Plattform (exakter Treffer vor `any`).
    pub fn build_for(&self, platform: &str) -> Option<&Build> {
        self.builds
            .iter()
            .find(|b| b.platform == platform)
            .or_else(|| {
                self.builds
                    .iter()
                    .find(|b| crate::platform_matches(&b.platform, platform))
            })
    }
}

/// Build einer Version für eine Plattform.
///
/// Entweder **Dateiliste** (`files`, bevorzugt: inhaltsadressiert, Updates laden nur geänderte
/// Dateien) **oder** **Archiv** (`archive`, z. B. ZIP). Ist beides gesetzt, nutzt der Launcher `files`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct Build {
    /// Plattform-Kennung, z. B. `windows-x86_64` oder `any`.
    pub platform: String,
    /// Gesamtgröße der installierten Dateien in Bytes.
    pub size: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<FileEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive: Option<Archive>,
    pub launch: LaunchConfig,
}

/// Eine Datei des Builds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    /// Relativer Pfad im Installationsordner, `/` als Trenner (siehe [`crate::paths`]).
    pub path: String,
    pub size: u64,
    /// SHA-256 des Inhalts, 64 Hex-Zeichen klein.
    pub sha256: String,
    /// Download-URL; fehlt sie, gilt `files/<sha256>`. Der Server muss Range-Requests unterstützen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Ausführbar-Bit (Linux/macOS).
    #[serde(default, skip_serializing_if = "is_false")]
    pub executable: bool,
}

impl FileEntry {
    /// Download-URL (relativ oder absolut).
    pub fn download_url(&self) -> String {
        self.url
            .clone()
            .unwrap_or_else(|| crate::blob_path(&self.sha256))
    }
}

/// Archiv-Build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct Archive {
    pub url: String,
    #[serde(default)]
    pub format: ArchiveFormat,
    /// Größe des Archivs in Bytes.
    pub size: u64,
    pub sha256: String,
    /// Präfix, das beim Entpacken abgeschnitten wird (z. B. `Salzwind/`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strip_prefix: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum ArchiveFormat {
    #[default]
    Zip,
}

/// Wie das Spiel gestartet wird.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LaunchConfig {
    /// Relativer Pfad der ausführbaren Datei im Installationsordner, z. B. `Salzwind.exe`.
    pub executable: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// Arbeitsverzeichnis relativ zum Installationsordner (Standard: Installationsordner).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_dir: Option<String>,
    /// Zusätzliche Umgebungsvariablen. `VIBE_GAMES_*`/`HENNY_MP_URL` setzt der Launcher selbst und überschreibt sie.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(v: &str, ch: Channel) -> GameVersion {
        GameVersion {
            version: v.into(),
            title: None,
            released_at: None,
            channel: ch,
            changelog: None,
            builds: vec![],
        }
    }

    #[test]
    fn channel_roundtrip() {
        for (c, s) in [
            (Channel::Stable, "\"stable\""),
            (Channel::Beta, "\"beta\""),
            (Channel::Other("nightly".into()), "\"nightly\""),
        ] {
            assert_eq!(serde_json::to_string(&c).unwrap(), s);
            assert_eq!(serde_json::from_str::<Channel>(s).unwrap(), c);
        }
    }

    #[test]
    fn target_version_prefers_latest_and_newer_beta() {
        let m = GameManifest {
            protocol: 1,
            id: "g".into(),
            title: "G".into(),
            summary: None,
            description: None,
            developer: None,
            website: None,
            icon: None,
            banner: None,
            cover: None,
            logo: None,
            gallery: vec![],
            tags: vec![],
            links: vec![],
            latest: Some("1.0.0".into()),
            updated_at: None,
            versions: vec![
                version("1.1.0-beta", Channel::Beta),
                version("1.0.0", Channel::Stable),
                version("0.9.0", Channel::Stable),
            ],
            early_access: false,
        };
        assert_eq!(m.target_version("stable").unwrap().version, "1.0.0");
        assert_eq!(m.target_version("beta").unwrap().version, "1.1.0-beta");
        assert_eq!(m.target_version("nightly").unwrap().version, "1.0.0");
    }

    #[test]
    fn unknown_fields_are_ignored_and_defaults_apply() {
        let s: SourceIndex = serde_json::from_str(
            r#"{"protocol":1,"id":"x","name":"X","future":true,"games":[{"id":"a","title":"A","manifest":"games/a/manifest.json"}]}"#,
        )
        .unwrap();
        assert_eq!(s.auth.mode, AuthMode::None);
        assert_eq!(s.auth.api_base(), "api/v1");
        assert_eq!(s.games.len(), 1);
    }
}
