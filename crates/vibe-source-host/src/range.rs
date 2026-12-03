//! HTTP-`Range`-Header (`bytes=…`, nur ein Bereich).

use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RangeResult {
    /// Kein (verwertbarer) Range-Header → ganze Datei (`200`).
    Full,
    /// Gültiger Bereich (halboffen) → `206`.
    Partial(Range<u64>),
    /// Bereich außerhalb der Datei → `416`.
    Unsatisfiable,
}

/// Wertet `Range` für eine Datei der Größe `size` aus. Mehrfachbereiche und unbekannte Einheiten werden
/// ignoriert (RFC 9110 erlaubt das; Antwort ist dann die ganze Datei).
pub fn parse_range(header: Option<&str>, size: u64) -> RangeResult {
    let Some(h) = header else {
        return RangeResult::Full;
    };
    let Some(spec) = h.trim().strip_prefix("bytes=") else {
        return RangeResult::Full;
    };
    if spec.contains(',') {
        return RangeResult::Full;
    }
    let Some((start, end)) = spec.trim().split_once('-') else {
        return RangeResult::Full;
    };
    let (start, end) = (start.trim(), end.trim());
    if start.is_empty() {
        // Suffix: die letzten N Bytes
        let Ok(n) = end.parse::<u64>() else {
            return RangeResult::Full;
        };
        if n == 0 || size == 0 {
            return RangeResult::Unsatisfiable;
        }
        let n = n.min(size);
        return RangeResult::Partial(size - n..size);
    }
    let Ok(s) = start.parse::<u64>() else {
        return RangeResult::Full;
    };
    let e = if end.is_empty() {
        size.saturating_sub(1)
    } else {
        match end.parse::<u64>() {
            Ok(e) if e >= s => e.min(size.saturating_sub(1)),
            Ok(_) => return RangeResult::Full, // syntaktisch ungültig → ignorieren
            Err(_) => return RangeResult::Full,
        }
    };
    if s >= size {
        return RangeResult::Unsatisfiable;
    }
    RangeResult::Partial(s..e + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(parse_range(None, 100), RangeResult::Full);
        assert_eq!(
            parse_range(Some("bytes=0-9"), 100),
            RangeResult::Partial(0..10)
        );
        assert_eq!(
            parse_range(Some("bytes=90-"), 100),
            RangeResult::Partial(90..100)
        );
        assert_eq!(
            parse_range(Some("bytes=90-500"), 100),
            RangeResult::Partial(90..100)
        );
        assert_eq!(
            parse_range(Some("bytes=-10"), 100),
            RangeResult::Partial(90..100)
        );
        assert_eq!(
            parse_range(Some("bytes=-500"), 100),
            RangeResult::Partial(0..100)
        );
        assert_eq!(
            parse_range(Some("bytes=100-"), 100),
            RangeResult::Unsatisfiable
        );
        assert_eq!(
            parse_range(Some("bytes=-0"), 100),
            RangeResult::Unsatisfiable
        );
        assert_eq!(parse_range(Some("bytes=0-"), 0), RangeResult::Unsatisfiable);
        assert_eq!(parse_range(Some("bytes=5-1"), 100), RangeResult::Full);
        assert_eq!(parse_range(Some("bytes=0-1,5-6"), 100), RangeResult::Full);
        assert_eq!(parse_range(Some("items=0-1"), 100), RangeResult::Full);
        assert_eq!(parse_range(Some("bytes=abc"), 100), RangeResult::Full);
    }
}
