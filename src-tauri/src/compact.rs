//! Compaction: when a conversation nears the context limit, its older part is replaced
//! (for the model only — the user still sees every message) by a summary the model writes.

use crate::client::ChatMessage;

/// Compact automatically once the history takes this share of the budget (percent).
pub const COMPACT_AT_PERCENT: usize = 80;
/// Recent turns kept word for word take at most this share of the budget (percent).
pub const KEEP_PERCENT: usize = 30;
/// Room for the summary (and a little reasoning).
pub const SUMMARY_MAX_TOKENS: u32 = 4096;
/// A summary sticks to what was said.
pub const SUMMARY_TEMPERATURE: f32 = 0.2;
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

fn summary_system() -> String {
    tr!("compact.system")
}

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let head: String = text.chars().take(max).collect();
    format!("{head}… [{}]", tr!("compact.cut"))
}

/// One message as a line of the text to summarize.
fn render(m: &ChatMessage) -> String {
    let who = match m.role.as_str() {
        "user" => tr!("compact.user"),
        "assistant" => tr!("compact.assistant"),
        "tool" => tr!("compact.tool-result"),
        other => other.to_string(),
    };
    let mut line = format!("{who}: {}", clip(m.content.as_deref().unwrap_or("").trim(), MESSAGE_CLIP));
    for call in m.tool_calls.as_ref().and_then(|c| c.as_array()).into_iter().flatten() {
        let f = &call["function"];
        let args = f["arguments"].as_str().map_or_else(|| f["arguments"].to_string(), str::to_string);
        line.push_str(&format!(
            "\n[{}]",
            tr!("compact.call", name = f["name"].as_str().unwrap_or("?"), args = clip(&args, 500))
        ));
    }
    line
}

/// Room of one summary request in a window of `context` tokens: the summary it writes (`reply`;
/// shorter in a small window) and the messages one batch may carry (`batch`), leaving room for
/// the earlier summary — at most `reply` long — and the instructions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SummaryRoom {
    pub reply: usize,
    pub batch: usize,
}

/// The instructions around the messages (system text, headings, the last line).
const PROMPT_OVERHEAD: usize = 512;

impl SummaryRoom {
    pub fn of(context: u32) -> Self {
        let context = context as usize;
        let reply = (SUMMARY_MAX_TOKENS as usize).min(context / 4);
        let batch = context.saturating_sub(2 * reply + PROMPT_OVERHEAD).max(1);
        SummaryRoom { reply, batch }
    }
}

/// `part` cut into consecutive batches of at most `room` tokens each (as the messages are
/// rendered for the summary); a message bigger than that goes alone.
pub fn batches(part: &[ChatMessage], room: usize) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let (mut start, mut used) = (0, 0);
    for (i, m) in part.iter().enumerate() {
        let tokens = render(m).chars().count().div_ceil(3) + 4;
        if i > start && used + tokens > room {
            out.push(start..i);
            (start, used) = (i, 0);
        }
        used += tokens;
    }
    if start < part.len() {
        out.push(start..part.len());
    }
    out
}

/// The request asking the model to summarize `part` (and the earlier summary, if any).
pub fn summary_prompt(previous: Option<&str>, part: &[ChatMessage]) -> Vec<ChatMessage> {
    let mut text = String::new();
    if let Some(prev) = previous.map(str::trim).filter(|p| !p.is_empty()) {
        text.push_str(&format!("{}\n", tr!("compact.earlier")));
        text.push_str(prev);
        text.push_str("\n\n");
    }
    text.push_str(&format!("{}\n\n", tr!("compact.to-summarize")));
    let lines: Vec<String> = part.iter().map(render).collect();
    text.push_str(&lines.join("\n\n"));
    // `/no_think`: Qwen3-style models skip reasoning (others ignore it).
    text.push_str(&format!("\n\n{} /no_think", tr!("compact.write")));
    vec![
        ChatMessage { role: "system".into(), content: Some(summary_system()), ..Default::default() },
        ChatMessage::user(&text),
    ]
}

/// The summary as it joins the system prompt.
pub fn summary_note(summary: &str) -> String {
    format!("{}\n\n{}", tr!("compact.note"), summary.trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn item(id: i64, role: &'static str, tokens: usize) -> Item<'static> {
        Item { id, role, tokens }
    }

    #[test]
    fn a_long_part_is_summarized_in_batches_that_each_fit_the_window() {
        use crate::context::estimate_tokens;
        let part: Vec<ChatMessage> = (0..30)
            .map(|i| {
                if i % 2 == 0 {
                    ChatMessage::user(&"p".repeat(3000))
                } else {
                    ChatMessage::assistant(&"o".repeat(3000))
                }
            })
            .collect();
        let room = SummaryRoom::of(8192);
        assert!(room.reply < SUMMARY_MAX_TOKENS as usize, "a small window gets a shorter summary: {room:?}");
        let parts = batches(&part, room.batch);
        assert!(parts.len() > 1, "{parts:?}");
        assert_eq!(parts.first().unwrap().start, 0);
        assert_eq!(parts.last().unwrap().end, part.len(), "nothing left out");
        assert!(parts.windows(2).all(|w| w[0].end == w[1].start), "in order, no gaps");
        // Each request — the earlier summary at its longest, the batch, the instructions — fits.
        let previous = "s".repeat(room.reply * 3);
        for b in &parts {
            let prompt = summary_prompt(Some(&previous), &part[b.clone()]);
            let sent: usize = prompt.iter().map(estimate_tokens).sum();
            assert!(sent + room.reply <= 8192, "batch {b:?}: {sent} + {}", room.reply);
        }
        // A window that holds it all: one batch, the full summary length.
        assert_eq!(batches_of(&part, 262_144), vec![0..30]);
        assert_eq!(SummaryRoom::of(262_144).reply, SUMMARY_MAX_TOKENS as usize);
        // One message bigger than a batch still goes (clipped when rendered), alone.
        let huge = vec![ChatMessage::user(&"x".repeat(50_000)), ChatMessage::assistant("ok")];
        assert_eq!(batches(&huge, 100), vec![0..1, 1..2]);
    }

    fn batches_of(part: &[ChatMessage], context: u32) -> Vec<std::ops::Range<usize>> {
        batches(part, SummaryRoom::of(context).batch)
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
