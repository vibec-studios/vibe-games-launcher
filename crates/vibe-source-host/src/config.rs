//! Konfiguration des Source-Hosts (inkl. [`SourceHostConfig::from_env`]).

use std::fmt;
use std::path::PathBuf;

use url::Url;

/// Speicher-Backend für Blobs und Medien.
#[derive(Clone, PartialEq, Eq)]
pub enum StorageConfig {
    /// Lokales Dateisystem unter `DATA_DIR/blobs`.
    Local,
    /// S3-kompatibler Objektspeicher (AWS S3, Cloudflare R2, MinIO, …).
    S3 {
        /// Endpunkt (leer = AWS). Für R2/MinIO z. B. `https://<account>.r2.cloudflarestorage.com`.
        endpoint: Option<String>,
        bucket: String,
        region: String,
        access_key_id: String,
        secret_access_key: String,
    },
}

impl fmt::Debug for StorageConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StorageConfig::Local => write!(f, "Local"),
            StorageConfig::S3 {
                endpoint,
                bucket,
                region,
                ..
            } => f
                .debug_struct("S3")
                .field("endpoint", endpoint)
                .field("bucket", bucket)
                .field("region", region)
                .field("credentials", &"<redacted>")
                .finish(),
        }
    }
}

/// Download-Speicher (S3-kompatibel, z. B. Cloudflare R2): Launcher laden die neueste Version eingeschalteter
/// Spiele direkt von dort statt über die Leitung dieses Servers.
#[derive(Clone, PartialEq, Eq)]
pub struct CdnConfig {
    pub endpoint: Option<String>,
    pub bucket: String,
    pub region: String,
    pub access_key_id: String,
    pub secret_access_key: String,
    /// So lange bleiben überholte Dateien noch liegen, damit laufende Downloads fertig werden.
    pub unused_grace_secs: u64,
}

impl fmt::Debug for CdnConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CdnConfig")
            .field("endpoint", &self.endpoint)
            .field("bucket", &self.bucket)
            .field("region", &self.region)
            .field("credentials", &"<redacted>")
            .finish()
    }
}

/// Grenzen beim Entpacken von ZIP-Archiven (Schutz vor Zip-Bomben).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipLimits {
    /// Maximale Anzahl Einträge.
    pub max_entries: usize,
    /// Maximale entpackte Gesamtgröße in Bytes.
    pub max_total_bytes: u64,
    /// Maximales Verhältnis entpackt/gepackt – greift erst ab `ratio_min_bytes` entpackter Größe.
    pub max_ratio: u64,
    pub ratio_min_bytes: u64,
}

impl Default for ZipLimits {
    fn default() -> Self {
        Self {
            max_entries: 100_000,
            max_total_bytes: 64 << 30,
            max_ratio: 200,
            ratio_min_bytes: 1 << 30,
        }
    }
}

/// Konfiguration eines [`crate::SourceHost`].
#[derive(Clone)]
pub struct SourceHostConfig {
    /// Datenverzeichnis (`source.db`, `blobs/`, `tmp/`).
    pub data_dir: PathBuf,
    /// Öffentliche Adresse (normalisiert, endet auf `/`). Bestimmt u. a. das `Secure`-Flag des Admin-Cookies.
    pub public_url: Url,
    /// Startwerte der Source (später in der Admin-UI änderbar).
    pub source_id: String,
    pub source_name: String,
    pub source_description: Option<String>,
    pub storage: StorageConfig,
    /// Download-Speicher (`None` = alle Downloads laufen über diesen Server).
    pub cdn: Option<CdnConfig>,
    /// Serverseitiges GitHub-Token (auch für private Repos). Wird nie an Clients oder Redirect-Hosts gegeben.
    pub github_token: Option<String>,
    /// Basis der GitHub-API (für Tests/GitHub Enterprise), Standard `https://api.github.com`.
    pub github_api_url: Url,
    /// Abfrageintervall für Auto-Import in Minuten (0 = aus).
    pub github_poll_minutes: u64,
    /// Secret für `POST /hooks/github` (ohne Secret ist der Webhook deaktiviert).
    pub github_webhook_secret: Option<String>,
    /// Maximale Größe eines Uploads/Downloads in Bytes (`MAX_UPLOAD_MB`).
    pub max_upload_bytes: u64,
    /// Maximale Stückgröße beim gestückelten Upload (≤ 32 MiB).
    pub upload_chunk_bytes: u64,
    /// Maximale Größe eines Bildes.
    pub max_media_bytes: u64,
    pub zip_limits: ZipLimits,
    /// Erster Admin (nur solange noch kein Admin existiert).
    pub admin_username: Option<String>,
    pub admin_password: Option<String>,
    /// Erlaubte Origins für CORS der öffentlichen Endpunkte (leer = `*`).
    pub cors_origins: Vec<String>,
    /// Client-IP aus `CF-Connecting-IP`/`X-Real-IP`/`X-Forwarded-For` übernehmen (nur hinter einem Proxy!).
    pub trust_proxy: bool,
    /// Verzeichnis mit der gebauten Admin-UI (überschreibt eingebettete Dateien).
    pub admin_ui_dir: Option<PathBuf>,
    /// Intervall der automatischen Speicherbereinigung in Minuten (0 = aus).
    pub gc_interval_minutes: u64,
    /// Schonfrist: unreferenzierte Blobs/Medien werden erst nach dieser Zeit gelöscht.
    pub gc_grace_hours: u64,
    /// Erlaubt `http://`-URLs beim URL-Import (nur für Tests/Entwicklung).
    pub allow_insecure_urls: bool,
}

impl fmt::Debug for SourceHostConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SourceHostConfig")
            .field("data_dir", &self.data_dir)
            .field("public_url", &self.public_url.as_str())
            .field("source_id", &self.source_id)
            .field("source_name", &self.source_name)
            .field("storage", &self.storage)
            .field("cdn", &self.cdn)
            .field(
                "github_token",
                &self.github_token.as_ref().map(|_| "<redacted>"),
            )
            .field("github_api_url", &self.github_api_url.as_str())
            .field("github_poll_minutes", &self.github_poll_minutes)
            .field(
                "github_webhook_secret",
                &self.github_webhook_secret.as_ref().map(|_| "<redacted>"),
            )
            .field("max_upload_bytes", &self.max_upload_bytes)
            .field("admin_username", &self.admin_username)
            .field(
                "admin_password",
                &self.admin_password.as_ref().map(|_| "<redacted>"),
            )
            .field("cors_origins", &self.cors_origins)
            .field("trust_proxy", &self.trust_proxy)
            .field("admin_ui_dir", &self.admin_ui_dir)
            .finish_non_exhaustive()
    }
}

/// Fehler beim Lesen der Konfiguration.
#[derive(Debug, thiserror::Error)]
#[error("Konfiguration: {0}")]
pub struct ConfigError(pub String);

impl SourceHostConfig {
    /// Standardkonfiguration für ein Datenverzeichnis (lokaler Speicher, `http://localhost:8080/`).
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
            public_url: Url::parse("http://localhost:8080/").expect("statische URL"),
            source_id: "my-games".into(),
            source_name: "Meine Spiele".into(),
            source_description: None,
            storage: StorageConfig::Local,
            cdn: None,
            github_token: None,
            github_api_url: Url::parse("https://api.github.com/").expect("statische URL"),
            github_poll_minutes: 10,
            github_webhook_secret: None,
            max_upload_bytes: 8192 << 20,
            upload_chunk_bytes: 32 << 20,
            max_media_bytes: 20 << 20,
            zip_limits: ZipLimits::default(),
            admin_username: None,
            admin_password: None,
            cors_origins: Vec::new(),
            trust_proxy: false,
            admin_ui_dir: None,
            gc_interval_minutes: 360,
            gc_grace_hours: 24,
            allow_insecure_urls: false,
        }
    }

    /// Liest die Konfiguration aus Umgebungsvariablen (präfixfrei):
    ///
    /// `DATA_DIR`, `PUBLIC_URL`, `SOURCE_ID`, `SOURCE_NAME`, `SOURCE_DESCRIPTION`, `ADMIN_USERNAME`,
    /// `ADMIN_PASSWORD`, `GITHUB_TOKEN`, `GITHUB_API_URL`, `GITHUB_POLL_MINUTES`, `GITHUB_WEBHOOK_SECRET`,
    /// `MAX_UPLOAD_MB`, `STORAGE` (`local`|`s3`), `S3_ENDPOINT`, `S3_BUCKET`, `S3_REGION`,
    /// `S3_ACCESS_KEY_ID`, `S3_SECRET_ACCESS_KEY`, `CDN_ENDPOINT`, `CDN_BUCKET`, `CDN_REGION`,
    /// `CDN_ACCESS_KEY_ID`, `CDN_SECRET_ACCESS_KEY`, `CORS_ORIGINS` (kommagetrennt), `TRUST_PROXY`,
    /// `ADMIN_UI_DIR`, `GC_INTERVAL_MINUTES`, `GC_GRACE_HOURS`, `ZIP_MAX_EXTRACT_MB`, `ZIP_MAX_ENTRIES`.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    /// Wie [`Self::from_env`], aber mit eigener Quelle (für Tests).
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let var = |k: &str| {
            get(k)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let num = |k: &str, default: u64| -> Result<u64, ConfigError> {
            match var(k) {
                Some(v) => v
                    .parse()
                    .map_err(|_| ConfigError(format!("{k} ist keine Zahl"))),
                None => Ok(default),
            }
        };
        let flag = |k: &str| {
            var(k).is_some_and(|v| {
                matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on")
            })
        };

        let mut c = Self::new(var("DATA_DIR").unwrap_or_else(|| "./data".into()));
        if let Some(u) = var("PUBLIC_URL") {
            c.public_url = vibe_source_protocol::normalize_base_url(&u, true)
                .map_err(|e| ConfigError(format!("PUBLIC_URL: {e}")))?;
        }
        if let Some(id) = var("SOURCE_ID") {
            if !vibe_source_protocol::is_valid_id(&id) {
                return Err(ConfigError(
                    "SOURCE_ID muss [a-z0-9][a-z0-9._-]{0,63} sein".into(),
                ));
            }
            c.source_id = id;
        }
        if let Some(n) = var("SOURCE_NAME") {
            c.source_name = n;
        }
        c.source_description = var("SOURCE_DESCRIPTION");
        c.admin_username = var("ADMIN_USERNAME");
        c.admin_password = var("ADMIN_PASSWORD");
        c.github_token = var("GITHUB_TOKEN");
        if let Some(u) = var("GITHUB_API_URL") {
            let mut url =
                Url::parse(&u).map_err(|e| ConfigError(format!("GITHUB_API_URL: {e}")))?;
            if !url.path().ends_with('/') {
                let p = format!("{}/", url.path());
                url.set_path(&p);
            }
            c.github_api_url = url;
        }
        c.github_poll_minutes = num("GITHUB_POLL_MINUTES", 10)?;
        c.github_webhook_secret = var("GITHUB_WEBHOOK_SECRET");
        c.max_upload_bytes = num("MAX_UPLOAD_MB", 8192)?.saturating_mul(1 << 20);
        c.gc_interval_minutes = num("GC_INTERVAL_MINUTES", 360)?;
        c.gc_grace_hours = num("GC_GRACE_HOURS", 24)?;
        if let Some(mb) = var("ZIP_MAX_EXTRACT_MB") {
            c.zip_limits.max_total_bytes = mb
                .parse::<u64>()
                .map_err(|_| ConfigError("ZIP_MAX_EXTRACT_MB ist keine Zahl".into()))?
                << 20;
        }
        c.zip_limits.max_entries =
            num("ZIP_MAX_ENTRIES", c.zip_limits.max_entries as u64)? as usize;
        c.storage = match var("STORAGE")
            .as_deref()
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            None | Some("local") => StorageConfig::Local,
            Some("s3") => {
                let req =
                    |k: &str| var(k).ok_or_else(|| ConfigError(format!("{k} fehlt (STORAGE=s3)")));
                StorageConfig::S3 {
                    endpoint: var("S3_ENDPOINT"),
                    bucket: req("S3_BUCKET")?,
                    region: var("S3_REGION").unwrap_or_else(|| "auto".into()),
                    access_key_id: req("S3_ACCESS_KEY_ID")?,
                    secret_access_key: req("S3_SECRET_ACCESS_KEY")?,
                }
            }
            Some(other) => {
                return Err(ConfigError(format!(
                    "STORAGE `{other}` unbekannt (local|s3)"
                )))
            }
        };
        if let Some(bucket) = var("CDN_BUCKET") {
            let req = |k: &str| {
                var(k).ok_or_else(|| ConfigError(format!("{k} fehlt (CDN_BUCKET ist gesetzt)")))
            };
            c.cdn = Some(CdnConfig {
                endpoint: var("CDN_ENDPOINT"),
                bucket,
                region: var("CDN_REGION").unwrap_or_else(|| "auto".into()),
                access_key_id: req("CDN_ACCESS_KEY_ID")?,
                secret_access_key: req("CDN_SECRET_ACCESS_KEY")?,
                unused_grace_secs: 3600,
            });
        }
        c.cors_origins = var("CORS_ORIGINS")
            .map(|v| {
                v.split(',')
                    .map(|s| s.trim().trim_end_matches('/').to_string())
                    .filter(|s| !s.is_empty() && s != "*")
                    .collect()
            })
            .unwrap_or_default();
        c.trust_proxy = flag("TRUST_PROXY");
        c.admin_ui_dir = var("ADMIN_UI_DIR").map(PathBuf::from);
        c.allow_insecure_urls = flag("ALLOW_INSECURE_URLS");
        Ok(c)
    }

    /// Admin-Cookie nur über HTTPS (`Secure`), wenn die öffentliche URL `https` ist.
    pub fn secure_cookies(&self) -> bool {
        self.public_url.scheme() == "https"
    }

    /// Öffentliche URL ohne abschließenden `/`.
    pub fn public_origin(&self) -> String {
        self.public_url.as_str().trim_end_matches('/').to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn env_parsing() {
        let env: HashMap<&str, &str> = [
            ("DATA_DIR", "/data"),
            ("PUBLIC_URL", "https://games.example.org"),
            ("SOURCE_ID", "example"),
            ("MAX_UPLOAD_MB", "100"),
            ("STORAGE", "s3"),
            ("S3_BUCKET", "b"),
            ("S3_ACCESS_KEY_ID", "k"),
            ("S3_SECRET_ACCESS_KEY", "s"),
            ("CDN_BUCKET", "d"),
            ("CDN_ACCESS_KEY_ID", "k"),
            ("CDN_SECRET_ACCESS_KEY", "s"),
            ("CORS_ORIGINS", "https://a.de/, https://b.de"),
            ("TRUST_PROXY", "true"),
        ]
        .into_iter()
        .collect();
        let c = SourceHostConfig::from_lookup(|k| env.get(k).map(|s| s.to_string())).unwrap();
        assert_eq!(c.public_url.as_str(), "https://games.example.org/");
        assert_eq!(c.max_upload_bytes, 100 << 20);
        assert!(matches!(c.storage, StorageConfig::S3 { ref region, .. } if region == "auto"));
        assert!(c
            .cdn
            .as_ref()
            .is_some_and(|d| d.bucket == "d" && d.region == "auto"));
        assert_eq!(c.cors_origins, vec!["https://a.de", "https://b.de"]);
        assert!(c.trust_proxy && c.secure_cookies());
        assert!(!format!("{c:?}").contains("\"s\""));
        assert!(
            SourceHostConfig::from_lookup(|k| (k == "SOURCE_ID").then(|| "Bad ID".into())).is_err()
        );
        assert!(
            SourceHostConfig::from_lookup(|k| (k == "CDN_BUCKET").then(|| "d".into())).is_err()
        );
    }
}
