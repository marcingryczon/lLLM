//! Compaction: when a conversation nears the context limit, its older part is replaced
//! (for the model only — the user still sees every message) by a summary the model writes.

use crate::client::ChatMessage;

/// Compact automatically once the history takes this share of the budget (percent).
pub const COMPACT_AT_PERCENT: usize = 80;
/// Recent turns kept word for word take at most this share of the budget (percent).
pub const KEEP_PERCENT: usize = 30;
/// Room for the summary (and a little reasoning).
pub const SUMMARY_MAX_TOKENS: u32 = 4096;
/// One message is clipped to this many characters in the text to summarize.
const MESSAGE_CLIP: usize = 4000;

/// The history (estimated `total` tokens) should be compacted before the request.
pub fn needs_compaction(total: usize, budget: usize) -> bool {
    budget > 0 && total * 100 > budget * COMPACT_AT_PERCENT
}

/// One stored message for planning: its id, role and estimated tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Item<'a> {
    pub id: i64,
    pub role: &'a str,
    pub tokens: usize,
}

/// Id of the last message to summarize: whole turns are cut from the start, the last turn
/// and the newest turns that fit in `keep_tokens` stay. `None` = nothing older to cut.
pub fn cut_point(items: &[Item], keep_tokens: usize) -> Option<i64> {
    let starts: Vec<usize> = items.iter().enumerate().filter(|(_, m)| m.role == "user").map(|(i, _)| i).collect();
    let mut end = items.len();
    let mut kept = 0;
    let mut cut = None;
    for &start in starts.iter().rev() {
        let turn: usize = items[start..end].iter().map(|m| m.tokens).sum();
        if cut.is_some() && kept + turn > keep_tokens {
            break;
        }
        kept += turn;
        cut = Some(start);
        end = start;
    }
    let cut = cut?;
    (cut > 0).then(|| items[cut - 1].id)
}

const SUMMARY_SYSTEM: &str = "Streszczasz wcześniejszą część rozmowy użytkownika z asystentem, żeby asystent \
mógł ją kontynuować bez pełnej historii. Napisz zwięzłe, rzeczowe streszczenie w języku rozmowy, w punktach:\n\
- cel użytkownika i jego prośby,\n\
- ustalenia, decyzje i preferencje,\n\
- fakty i wyniki (także z narzędzi): nazwy plików, ścieżki, polecenia, błędy, liczby,\n\
- co zostało zrobione i co zostało do zrobienia.\n\
Zachowaj dokładne nazwy i ścieżki. Pomiń powitania i powtórzenia. Odpowiedz wyłącznie streszczeniem.";

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let head: String = text.chars().take(max).collect();
    format!("{head}… [ucięto]")
}

/// One message as a line of the text to summarize.
fn render(m: &ChatMessage) -> String {
    let who = match m.role.as_str() {
        "user" => "Użytkownik",
        "assistant" => "Asystent",
        "tool" => "Wynik narzędzia",
        other => other,
    };
    let mut line = format!("{who}: {}", clip(m.content.as_deref().unwrap_or("").trim(), MESSAGE_CLIP));
    for call in m.tool_calls.as_ref().and_then(|c| c.as_array()).into_iter().flatten() {
        let f = &call["function"];
        let args = f["arguments"].as_str().map_or_else(|| f["arguments"].to_string(), str::to_string);
        line.push_str(&format!("\n[wywołanie {} {}]", f["name"].as_str().unwrap_or("?"), clip(&args, 500)));
    }
    line
}

/// The request asking the model to summarize `part` (and the earlier summary, if any).
pub fn summary_prompt(previous: Option<&str>, part: &[ChatMessage]) -> Vec<ChatMessage> {
    let mut text = String::new();
    if let Some(prev) = previous.map(str::trim).filter(|p| !p.is_empty()) {
        text.push_str("Streszczenie jeszcze wcześniejszej części:\n");
        text.push_str(prev);
        text.push_str("\n\n");
    }
    text.push_str("Rozmowa do streszczenia:\n\n");
    let lines: Vec<String> = part.iter().map(render).collect();
    text.push_str(&lines.join("\n\n"));
    // `/no_think`: Qwen3-style models skip reasoning (others ignore it).
    text.push_str("\n\nNapisz streszczenie. /no_think");
    vec![
        ChatMessage { role: "system".into(), content: Some(SUMMARY_SYSTEM.into()), ..Default::default() },
        ChatMessage::user(&text),
    ]
}

/// The summary as it joins the system prompt.
pub fn summary_note(summary: &str) -> String {
    format!(
        "## Streszczenie wcześniejszej części rozmowy\n\
         Starsze wiadomości tej rozmowy nie są już przesyłane — oto ich streszczenie:\n\n{}",
        summary.trim()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn item(id: i64, role: &'static str, tokens: usize) -> Item<'static> {
        Item { id, role, tokens }
    }

    #[test]
    fn compaction_starts_near_the_limit() {
        assert!(!needs_compaction(800, 1000));
        assert!(needs_compaction(801, 1000));
        assert!(!needs_compaction(10, 0), "unknown budget");
    }

    #[test]
    fn whole_old_turns_are_cut_and_recent_ones_stay() {
        let items = [
            item(1, "user", 100),
            item(2, "assistant", 100),
            item(3, "tool", 500),
            item(4, "assistant", 100),
            item(5, "user", 100),
            item(6, "assistant", 100),
            item(7, "user", 50),
            item(8, "assistant", 50),
        ];
        // Turn 7–8 (100) and turn 5–6 (200) fit in 300; the first turn goes.
        assert_eq!(cut_point(&items, 300), Some(4));
        // Only the last turn fits.
        assert_eq!(cut_point(&items, 150), Some(6));
        // Everything fits: nothing to cut.
        assert_eq!(cut_point(&items, 10_000), None);
    }

    #[test]
    fn the_last_turn_always_stays_even_when_too_big() {
        let items = [item(1, "user", 10), item(2, "assistant", 10), item(3, "user", 9000)];
        assert_eq!(cut_point(&items, 100), Some(2));
        assert_eq!(cut_point(&[item(1, "user", 9000)], 100), None, "a single turn cannot be cut");
    }

    #[test]
    fn the_prompt_carries_the_earlier_summary_and_the_clipped_exchange() {
        let mut call = ChatMessage::assistant("");
        call.tool_calls = Some(json!([{"function": {"name": "read_file", "arguments": "{\"path\":\"a.rs\"}"}}]));
        let tool = ChatMessage { role: "tool".into(), content: Some("x".repeat(10_000)), ..Default::default() };
        let part = vec![ChatMessage::user("Napraw błąd w a.rs"), call, tool, ChatMessage::assistant("Poprawione.")];
        let p = summary_prompt(Some("Wcześniej: konfiguracja projektu."), &part);
        assert_eq!(p[0].role, "system");
        let text = p[1].content.as_deref().unwrap();
        assert!(text.contains("Wcześniej: konfiguracja projektu."));
        assert!(text.contains("Napraw błąd w a.rs") && text.contains("Poprawione."));
        assert!(text.contains("read_file") && text.contains("a.rs"), "tool calls are named");
        assert!(text.chars().count() < 6000, "long tool output is clipped");
    }

    #[test]
    fn the_note_says_older_messages_are_summarized() {
        let note = summary_note("  Ustalono X.  ");
        assert!(note.starts_with("## Streszczenie"));
        assert!(note.ends_with("Ustalono X."));
    }
}
