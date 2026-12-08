//! Search in conversations (the Ctrl+K window): matching that ignores case and Polish
//! diacritics (like the UI's `foldText`) and the excerpt around a match.

/// Text kept before / after the match in an excerpt (in characters, without the "…").
pub const BEFORE_CHARS: usize = 40;
pub const AFTER_CHARS: usize = 120;
/// Results returned at most (all matches are still counted in `total`).
pub const MAX_HITS: usize = 50;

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

/// One result of the search window: a session title or one message (or a file name) that matches.
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MessageHit {
    pub session_id: String,
    pub title: String,
    /// `None` = the title matched.
    #[ts(type = "number | null")]
    pub message_id: Option<i64>,
    /// `user`, `assistant`, `file` (an attachment name) or `""` (the title).
    pub role: String,
    pub before: String,
    pub matched: String,
    pub after: String,
    /// When the message was written (the session's last activity for a title).
    #[ts(type = "number")]
    pub at: i64,
}

/// The first `MAX_HITS` results and how many there are in all.
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MessageSearch {
    pub hits: Vec<MessageHit>,
    pub total: u32,
}

/// A match with the text around it (whitespace collapsed; "…" where cut).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Excerpt {
    pub before: String,
    pub matched: String,
    pub after: String,
}

pub fn excerpt(text: &str, query: &str) -> Option<Excerpt> {
    excerpt_with(text, query, BEFORE_CHARS, AFTER_CHARS)
}

/// `excerpt` with its own limits (`usize::MAX` = the whole text, e.g. a title).
pub fn excerpt_with(text: &str, query: &str, before_chars: usize, after_chars: usize) -> Option<Excerpt> {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let start = find(&flat, query)?;
    let chars: Vec<char> = flat.chars().collect();
    let end = start + query.trim().chars().count();
    let mut before: String = chars[..start].iter().collect();
    if start > before_chars {
        let tail: String = chars[start - before_chars..start].iter().collect();
        let tail = match tail.split_once(' ') {
            Some((_, rest)) if !rest.is_empty() => rest.to_string(),
            _ => tail,
        };
        before = format!("…{tail}");
    }
    let mut after: String = chars[end..].iter().collect();
    if chars.len() - end > after_chars {
        let head: String = chars[end..end + after_chars].iter().collect();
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
        let text = "Na początek zainstaluj sterowniki karty.\nNajprościej w kontenerze: przygotuj plik z konfiguracją, sprawdź sterowniki i uruchom przez DOCKER COMPOSE up -d. Model zamontuj jako wolumen, a port 5000 wystaw na zewnątrz, żeby inne komputery w sieci mogły się łączyć z serwerem bez dodatkowej konfiguracji zapory.";
        let s = excerpt(text, "docker compose").unwrap();
        assert_eq!(s.matched, "DOCKER COMPOSE", "the text as written");
        assert!(s.before.starts_with('…') && s.before.ends_with("uruchom przez "), "{:?}", s.before);
        assert!(s.before.chars().count() <= BEFORE_CHARS + 1, "{:?}", s.before);
        assert!(!s.before.starts_with("… "), "cut at a word: {:?}", s.before);
        assert!(s.after.starts_with(" up -d.") && s.after.ends_with('…'), "{:?}", s.after);
        assert!(s.after.chars().count() <= AFTER_CHARS + 1, "{:?}", s.after);

        let short = excerpt("Tak,\n  docker   działa.", "docker").unwrap();
        assert_eq!(
            (short.before.as_str(), short.matched.as_str(), short.after.as_str()),
            ("Tak, ", "docker", " działa."),
            "whitespace collapsed, nothing cut"
        );
        assert!(excerpt("nic", "docker").is_none());
    }
}
