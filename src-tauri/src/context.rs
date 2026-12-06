//! Context window: how big it is (from `/models` or the settings) and keeping
//! the conversation inside it by leaving out the oldest turns.

use crate::client::ChatMessage;
use serde_json::Value;

/// Rough token cost of an image part (servers differ; most vision encoders are in this range).
pub const IMAGE_TOKENS: usize = 1000;
/// Reserved for the reply when `max_tokens` is 0 (no limit set).
pub const DEFAULT_REPLY_RESERVE: usize = 4096;

/// Context length of `model` in a `/models` response. Servers report it differently:
/// vLLM `max_model_len`, TabbyAPI `parameters.max_seq_len`, llama.cpp `meta.n_ctx_train`,
/// LM Studio / others `context_length` / `max_context_length`.
pub fn context_length_in(models: &Value, model: &str) -> Option<u32> {
    let entry = models["data"]
        .as_array()?
        .iter()
        .find(|m| m["id"].as_str() == Some(model))?;
    let candidates = [
        &entry["max_model_len"],
        &entry["context_length"],
        &entry["max_context_length"],
        &entry["parameters"]["max_seq_len"],
        &entry["meta"]["n_ctx"],
        &entry["meta"]["n_ctx_train"],
    ];
    candidates.iter().find_map(|v| v.as_u64()).map(|n| n.min(u32::MAX as u64) as u32)
}

/// Estimated tokens of one message: ~3 characters per token (Polish and code
/// tokenize worse than English), plus a little per message and per image.
pub fn estimate_tokens(m: &ChatMessage) -> usize {
    let text = m.content.as_deref().map_or(0, |c| c.chars().count())
        + m.tool_calls.as_ref().map_or(0, |t| t.to_string().chars().count());
    text.div_ceil(3) + 4 + m.images.len() * IMAGE_TOKENS
}

/// Leaves out the oldest turns until the estimate fits in `budget` tokens.
/// System messages and the last turn always stay; a turn (a user message and
/// everything up to the next one) is dropped whole, so tool results never lose
/// the assistant message that asked for them. Returns how many messages were left out.
pub fn fit_history(history: Vec<ChatMessage>, budget: usize) -> (Vec<ChatMessage>, usize) {
    let total: usize = history.iter().map(estimate_tokens).sum();
    if total <= budget {
        return (history, 0);
    }
    let (system, rest): (Vec<_>, Vec<_>) = history.into_iter().partition(|m| m.role == "system");
    // Turn boundaries: indices of user messages.
    let starts: Vec<usize> = rest.iter().enumerate().filter(|(_, m)| m.role == "user").map(|(i, _)| i).collect();
    let mut used: usize = system.iter().chain(rest.iter()).map(estimate_tokens).sum();
    let mut cut = 0;
    for &next in starts.iter().skip(1) {
        if used <= budget {
            break;
        }
        used -= rest[cut..next].iter().map(estimate_tokens).sum::<usize>();
        cut = next;
    }
    let dropped = cut;
    let mut out = system;
    out.extend(rest.into_iter().skip(cut));
    (out, dropped)
}

/// Tokens available for the conversation: the context minus room for the reply.
pub fn history_budget(context_length: u32, max_tokens: u32) -> usize {
    let context = context_length as usize;
    let reserve = if max_tokens == 0 { DEFAULT_REPLY_RESERVE } else { max_tokens as usize };
    // The reply never takes more than half: a "max tokens" equal to the context would
    // otherwise leave the history no room and drop every older message.
    context.saturating_sub(reserve.min(context / 2))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn msg(role: &str, text: &str) -> ChatMessage {
        ChatMessage { role: role.into(), content: Some(text.into()), ..Default::default() }
    }

    #[test]
    fn context_length_is_found_in_the_shapes_servers_use() {
        let models = json!({"data": [
            {"id": "vllm", "max_model_len": 32768},
            {"id": "tabby", "parameters": {"max_seq_len": 262144}},
            {"id": "llamacpp", "meta": {"n_ctx_train": 131072}},
            {"id": "lmstudio", "max_context_length": 8192},
            {"id": "plain"}
        ]});
        assert_eq!(context_length_in(&models, "vllm"), Some(32768));
        assert_eq!(context_length_in(&models, "tabby"), Some(262144));
        assert_eq!(context_length_in(&models, "llamacpp"), Some(131072));
        assert_eq!(context_length_in(&models, "lmstudio"), Some(8192));
        assert_eq!(context_length_in(&models, "plain"), None);
        assert_eq!(context_length_in(&models, "missing"), None);
    }

    #[test]
    fn estimate_counts_text_and_images() {
        let mut m = msg("user", &"a".repeat(300));
        assert_eq!(estimate_tokens(&m), 104);
        m.images = vec!["data:".into()];
        assert_eq!(estimate_tokens(&m), 104 + IMAGE_TOKENS);
    }

    #[test]
    fn a_history_that_fits_is_left_alone() {
        let h = vec![msg("system", "s"), msg("user", "hej"), msg("assistant", "cześć")];
        assert_eq!(fit_history(h.clone(), 10_000), (h, 0));
    }

    #[test]
    fn oldest_whole_turns_go_first_and_the_system_prompt_stays() {
        let long = "x".repeat(3000); // ~1000 tokens
        let mut call = msg("assistant", "");
        call.tool_calls = Some(json!([{"id": "c1"}]));
        let h = vec![
            msg("system", "Bądź zwięzły"),
            msg("user", &long),
            call,
            msg("tool", &long),
            msg("assistant", "stara odpowiedź"),
            msg("user", "drugie"),
            msg("assistant", "druga odpowiedź"),
            msg("user", "teraz"),
        ];
        let (out, dropped) = fit_history(h, 200);
        assert_eq!(dropped, 4, "the whole first turn incl. the tool exchange");
        let roles: Vec<_> = out.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(roles, ["system", "user", "assistant", "user"]);
        assert_eq!(out[1].content.as_deref(), Some("drugie"));
    }

    #[test]
    fn the_last_turn_is_kept_even_when_it_alone_is_too_big() {
        let h = vec![msg("user", "stare"), msg("assistant", "x"), msg("user", &"y".repeat(9000))];
        let (out, dropped) = fit_history(h, 100);
        assert_eq!(dropped, 2);
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn budget_reserves_room_for_the_reply() {
        assert_eq!(history_budget(32768, 1024), 31744);
        assert_eq!(history_budget(32768, 0), 32768 - DEFAULT_REPLY_RESERVE);
        // "Max tokens" as large as the context must not leave the history no room at all
        // (every older message was dropped, even at 6k of 262k used).
        assert_eq!(history_budget(262144, 262144), 131072);
        assert_eq!(history_budget(1000, 4096), 500);
    }
}
