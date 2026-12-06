//! Search in conversations (sidebar "Szukaj sesji"): matching that ignores case and Polish
//! diacritics (like the UI's `foldText` for titles) and the excerpt around a match.

/// Text kept before / after the match in an excerpt (in characters, without the "…"); little
/// before it, so the match stays visible in the narrow sidebar.
pub const BEFORE_CHARS: usize = 16;
pub const AFTER_CHARS: usize = 60;

/// One character for comparison: lower case, Latin letters without diacritics. Always exactly
/// one character, so positions in the folded text are positions in the original.
fn fold_char(c: char) -> char {
    let c = c.to_lowercase().next().unwrap_or(c);
    match c {
        'ą' | 'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => 'a',
        'ć' | 'ç' | 'č' => 'c',
        'ę' | 'è' | 'é' | 'ê' | 'ë' | 'ě' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ł' => 'l',
        'ń' | 'ñ' | 'ň' => 'n',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
        'ś' | 'š' => 's',
        'ù' | 'ú' | 'û' | 'ü' | 'ů' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}

fn fold(text: &str) -> Vec<char> {
    text.chars().map(fold_char).collect()
}

/// Character position of the first match of `query` in `text`; `None` for a blank query.
pub fn find(text: &str, query: &str) -> Option<usize> {
    let needle = fold(query.trim());
    if needle.is_empty() {
        return None;
    }
    let hay = fold(text);
    hay.windows(needle.len()).position(|w| w == needle.as_slice())
}

/// A conversation found by the sidebar search: its newest matching message and an excerpt.
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SearchHit {
    pub session_id: String,
    #[ts(type = "number")]
    pub message_id: i64,
    pub before: String,
    pub matched: String,
    pub after: String,
    /// Matching messages in the session.
    pub count: u32,
}

/// A match with the text around it (whitespace collapsed; "…" where cut).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Excerpt {
    pub before: String,
    pub matched: String,
    pub after: String,
}

pub fn excerpt(text: &str, query: &str) -> Option<Excerpt> {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let start = find(&flat, query)?;
    let chars: Vec<char> = flat.chars().collect();
    let end = start + query.trim().chars().count();
    let mut before: String = chars[..start].iter().collect();
    if start > BEFORE_CHARS {
        let tail: String = chars[start - BEFORE_CHARS..start].iter().collect();
        let tail = match tail.split_once(' ') {
            Some((_, rest)) if !rest.is_empty() => rest.to_string(),
            _ => tail,
        };
        before = format!("…{tail}");
    }
    let mut after: String = chars[end..].iter().collect();
    if chars.len() - end > AFTER_CHARS {
        let head: String = chars[end..end + AFTER_CHARS].iter().collect();
        let head = match head.rsplit_once(' ') {
            Some((kept, _)) if !kept.trim().is_empty() => kept.to_string(),
            _ => head,
        };
        after = format!("{}…", head.trim_end());
    }
    Some(Excerpt { before, matched: chars[start..end].iter().collect(), after })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_ignores_case_and_polish_letters() {
        assert_eq!(find("Jak działa ŁÓDŹ?", "lodz"), Some(11));
        assert_eq!(find("Jak działa łódź?", "ŁÓDŹ"), Some(11));
        assert_eq!(find("zażółć gęślą jaźń", "GESLA"), Some(7));
        assert_eq!(find("abc", "x"), None);
        assert_eq!(find("abc", "  "), None, "blank query");
    }

    #[test]
    fn the_excerpt_shows_the_match_with_some_words_around_it() {
        let text = "Na początek zainstaluj sterowniki karty.\nNajprościej w kontenerze: przygotuj plik z konfiguracją i uruchom przez DOCKER COMPOSE up -d. Model zamontuj jako wolumen, a port 5000 wystaw na zewnątrz, żeby inne komputery w sieci mogły się łączyć.";
        let s = excerpt(text, "docker compose").unwrap();
        assert_eq!(s.matched, "DOCKER COMPOSE", "the text as written");
        assert!(s.before.starts_with('…') && s.before.ends_with("uruchom przez "), "{:?}", s.before);
        assert!(s.before.chars().count() <= BEFORE_CHARS + 1, "{:?}", s.before);
        assert!(!s.before.starts_with("… "), "cut at a word: {:?}", s.before);
        assert!(s.after.starts_with(" up -d.") && s.after.ends_with('…'), "{:?}", s.after);
        assert!(s.after.chars().count() <= AFTER_CHARS + 1, "{:?}", s.after);

        let short = excerpt("Tak,\n  docker   działa.", "docker").unwrap();
        assert_eq!((short.before.as_str(), short.matched.as_str(), short.after.as_str()), ("Tak, ", "docker", " działa."), "whitespace collapsed, nothing cut");
        assert!(excerpt("nic", "docker").is_none());
    }
}
