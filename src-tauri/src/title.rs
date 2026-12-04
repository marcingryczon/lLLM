//! Session titles written by the model after the first exchange.

use crate::client::ChatMessage;

/// Longest title kept (the sidebar shows about 40 characters).
pub const MAX_TITLE_CHARS: usize = 60;
/// Room for models that reason before answering.
pub const TITLE_MAX_TOKENS: u32 = 1024;

/// The request: the first question and the start of the answer, asking for a short title.
pub fn title_prompt(question: &str, answer: &str) -> Vec<ChatMessage> {
    let clip = |s: &str, n: usize| s.chars().take(n).collect::<String>();
    vec![
        ChatMessage {
            role: "system".into(),
            content: Some(
                "Nadajesz tytuły rozmowom. Odpowiedz wyłącznie tytułem: 2–6 słów, w języku rozmowy, \
                 bez cudzysłowów, bez kropki na końcu."
                    .into(),
            ),
            ..Default::default()
        },
        ChatMessage::user(&format!(
            // `/no_think`: Qwen3-style models skip reasoning (others ignore it) — a title needs none.
            "Pytanie:\n{}\n\nOdpowiedź:\n{}\n\nTytuł: /no_think",
            clip(question.trim(), 1500),
            clip(answer.trim(), 1500)
        )),
    ]
}

/// The model's reply as a sidebar title: first line, without quotes, labels or the final dot.
pub fn clean_title(raw: &str) -> Option<String> {
    let line = raw.lines().map(str::trim).find(|l| !l.is_empty())?;
    let line = line
        .strip_prefix("Tytuł:")
        .or_else(|| line.strip_prefix("Title:"))
        .unwrap_or(line)
        .trim();
    let mut line = line;
    loop {
        let next = line
            .trim_matches(|c: char| matches!(c, '"' | '\'' | '„' | '”' | '“' | '*' | '#' | '`') || c.is_whitespace())
            .trim_end_matches(['.', '!', ':']);
        let next = next.strip_prefix("Tytuł:").or_else(|| next.strip_prefix("Title:")).unwrap_or(next);
        if next == line {
            break;
        }
        line = next;
    }
    if line.is_empty() {
        return None;
    }
    let title: String = line.chars().take(MAX_TITLE_CHARS).collect();
    Some(if line.chars().count() > MAX_TITLE_CHARS { format!("{}…", title.trim_end()) } else { title })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_cleaned() {
        assert_eq!(clean_title("„Indeksy w SQLite”.").as_deref(), Some("Indeksy w SQLite"));
        assert_eq!(clean_title("\n\n**Tytuł: Przepis na pierogi**\nwięcej").as_deref(), Some("Przepis na pierogi"));
        assert_eq!(clean_title("   \n "), None);
        let long = clean_title(&"słowo ".repeat(30)).unwrap();
        assert!(long.ends_with('…') && long.chars().count() <= MAX_TITLE_CHARS + 1);
    }

    #[test]
    fn the_prompt_carries_both_sides_clipped() {
        let p = title_prompt("Jak działa indeks?", &"x".repeat(5000));
        assert_eq!(p[0].role, "system");
        let user = p[1].content.as_deref().unwrap();
        assert!(user.contains("Jak działa indeks?"));
        assert!(user.ends_with("/no_think"), "reasoning models must not burn the limit on thinking");
        assert!(user.chars().count() < 3200);
    }
}
