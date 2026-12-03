//! URL-Hilfen: Basis-URL einer Source normalisieren und relative Verweise auflösen.

use url::Url;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UrlError {
    #[error("ungültige URL: {0}")]
    Invalid(String),
    #[error("nur http(s) erlaubt")]
    Scheme,
    #[error("unverschlüsseltes http ist nur für localhost erlaubt")]
    InsecureHttp,
}

/// Normalisiert die Basis-URL einer Source: Schema/Host klein, Query/Fragment entfernt,
/// `source.json` am Ende abgeschnitten, Pfad endet auf `/`. Ohne Schema wird `https://` angenommen.
///
/// `http://` ist nur für `localhost`, `127.0.0.1`, `[::1]` und `*.localhost` erlaubt, außer
/// `allow_insecure` ist gesetzt.
pub fn normalize_base_url(input: &str, allow_insecure: bool) -> Result<Url, UrlError> {
    let trimmed = input.trim();
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let mut url = Url::parse(&with_scheme).map_err(|e| UrlError::Invalid(e.to_string()))?;
    match url.scheme() {
        "https" => {}
        "http" => {
            let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
                || url.host_str().is_some_and(|h| h.ends_with(".localhost"));
            if !local && !allow_insecure {
                return Err(UrlError::InsecureHttp);
            }
        }
        _ => return Err(UrlError::Scheme),
    }
    if url.host_str().is_none_or(|h| h.is_empty()) {
        return Err(UrlError::Invalid("Host fehlt".into()));
    }
    url.set_query(None);
    url.set_fragment(None);
    let _ = url.set_username("");
    let _ = url.set_password(None);
    let mut path = url.path().to_string();
    if let Some(stripped) = path.strip_suffix(crate::SOURCE_INDEX_PATH) {
        path = stripped.to_string();
    }
    if !path.ends_with('/') {
        path.push('/');
    }
    url.set_path(&path);
    Ok(url)
}

/// Löst `reference` (absolut oder relativ) gegen die Basis-URL einer Source auf.
/// Nur `http(s)`-Ergebnisse sind erlaubt (kein `file:`, `data:`, `javascript:` …).
pub fn resolve_url(base: &Url, reference: &str) -> Result<Url, UrlError> {
    let url = base
        .join(reference.trim())
        .map_err(|e| UrlError::Invalid(e.to_string()))?;
    match url.scheme() {
        "http" | "https" => Ok(url),
        _ => Err(UrlError::Scheme),
    }
}

/// Gehört `url` zum selben Ursprung (Schema, Host, Port) wie `base`? Der Launcher schickt
/// Anmeldedaten nur an den Ursprung der Source.
pub fn same_origin(base: &Url, url: &Url) -> bool {
    base.origin() == url.origin()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes() {
        assert_eq!(
            normalize_base_url("games.henny.dev", false)
                .unwrap()
                .as_str(),
            "https://games.henny.dev/"
        );
        assert_eq!(
            normalize_base_url("https://Example.com/src/source.json?x=1#f", false)
                .unwrap()
                .as_str(),
            "https://example.com/src/"
        );
        assert_eq!(
            normalize_base_url("http://localhost:8080", false)
                .unwrap()
                .as_str(),
            "http://localhost:8080/"
        );
        assert_eq!(
            normalize_base_url("https://u:p@x.de/a", false)
                .unwrap()
                .as_str(),
            "https://x.de/a/"
        );
        assert_eq!(
            normalize_base_url("http://example.com", false),
            Err(UrlError::InsecureHttp)
        );
        assert!(normalize_base_url("http://example.com", true).is_ok());
        assert_eq!(
            normalize_base_url("ftp://x.de", false),
            Err(UrlError::Scheme)
        );
    }

    #[test]
    fn resolves() {
        let base = normalize_base_url("https://x.de/src", false).unwrap();
        assert_eq!(
            resolve_url(&base, "games/a/manifest.json")
                .unwrap()
                .as_str(),
            "https://x.de/src/games/a/manifest.json"
        );
        assert_eq!(
            resolve_url(&base, "/media/a.png").unwrap().as_str(),
            "https://x.de/media/a.png"
        );
        assert_eq!(
            resolve_url(&base, "https://cdn.y.de/b.png")
                .unwrap()
                .as_str(),
            "https://cdn.y.de/b.png"
        );
        assert!(resolve_url(&base, "javascript:alert(1)").is_err());
        assert!(resolve_url(&base, "file:///etc/passwd").is_err());
        let other = resolve_url(&base, "https://cdn.y.de/b.png").unwrap();
        assert!(!same_origin(&base, &other));
        assert!(same_origin(
            &base,
            &resolve_url(&base, "files/abc").unwrap()
        ));
    }
}
