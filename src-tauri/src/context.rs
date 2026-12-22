//! Context window: how big it is (from `/models` or the settings) and keeping
//! the conversation inside it by leaving out the oldest turns.

use crate::client::ChatMessage;
use crate::sync::LockExt;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Rough token cost of an image part (servers differ; most vision encoders are in this range).
pub const IMAGE_TOKENS: usize = 1000;
/// Reserved for the reply when `max_tokens` is 0 (no limit set).
pub const DEFAULT_REPLY_RESERVE: usize = 4096;

/// Context length of `model` in a `/models` response. Servers report it differently:
/// vLLM `max_model_len`, TabbyAPI `parameters.max_seq_len`, llama.cpp `meta.n_ctx_train`,
/// LM Studio / others `context_length` / `max_context_length`.
pub fn context_length_in(models: &Value, model: &str) -> Option<u32> {
    let entry = models["data"].as_array()?.iter().find(|m| m["id"].as_str() == Some(model))?;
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

/// The window a chat keeps within: the one set by the user, but never more than the server
/// says it holds; 0 = only what the server says.
pub fn window(set: u32, reported: Option<u32>) -> Option<u32> {
    match (set, reported) {
        (0, reported) => reported,
        (set, reported) => Some(reported.map_or(set, |r| r.min(set))),
    }
}

/// How long "the server does not tell" is believed (the model may get loaded meanwhile).
pub const UNKNOWN_FOR: Duration = Duration::from_secs(60);
/// How long a found context window is trusted: the server may load the model again with
/// another length.
pub const KNOWN_FOR: Duration = Duration::from_secs(10 * 60);

/// (api base, model) and what the server said, with the time of the answer.
type ContextMap = HashMap<(String, String), (Option<u32>, Instant)>;

/// Context windows read from `/models`.
#[derive(Default)]
pub struct KnownContexts(Mutex<ContextMap>);

impl KnownContexts {
    /// `None` = ask the server; `Some(None)` = it was asked a moment ago and does not tell.
    pub fn get(&self, base: &str, model: &str, now: Instant) -> Option<Option<u32>> {
        let known = self.0.lock_ok();
        let (length, at) = known.get(&(base.to_string(), model.to_string()))?;
        let trusted = if length.is_some() { KNOWN_FOR } else { UNKNOWN_FOR };
        (now.duration_since(*at) < trusted).then_some(*length)
    }

    pub fn put(&self, base: &str, model: &str, length: Option<u32>, now: Instant) {
        self.0.lock_ok().insert((base.to_string(), model.to_string()), (length, now));
    }

    pub fn clear(&self) {
        self.0.lock_ok().clear();
    }
}

/// Estimated tokens of one message: ~3 characters per token (Polish and code
/// tokenize worse than English), plus a little per message and per image.
pub fn estimate_tokens(m: &ChatMessage) -> usize {
    let text = m.content.as_deref().map_or(0, |c| c.chars().count())
        + m.tool_calls.as_ref().map_or(0, |t| t.to_string().chars().count())
        + m.reasoning.as_deref().map_or(0, |r| r.chars().count());
    text.div_ceil(3) + 4 + m.images.len() * IMAGE_TOKENS
}

/// Estimated cost of what a request sends (tokens).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Parts {
    /// The system prompt (environment, instructions, memory, summary).
    pub system: usize,
    /// Pictures in the messages kept.
    pub images: usize,
    /// The rest of the conversation kept: text, tool calls and results, files.
    pub history: usize,
}

/// What [`plan`] decided: the history to send, how many messages were left out, the cost of each
/// part and how much still does not fit (`over` > 0: the last turn alone is too big).
#[derive(Debug)]
pub struct Fit {
    pub history: Vec<ChatMessage>,
    pub dropped: usize,
    pub parts: Parts,
    pub over: usize,
}

/// Plans a request inside `budget` tokens: the oldest turns go first (see [`fit_history`]), then
/// the cost of what stays and anything still over the budget.
pub fn plan(history: Vec<ChatMessage>, budget: usize) -> Fit {
    let (history, dropped) = fit_history(history, budget);
    let mut parts = Parts::default();
    for m in &history {
        let pictures = m.images.len() * IMAGE_TOKENS;
        parts.images += pictures;
        if m.role == "system" {
            parts.system += estimate_tokens(m) - pictures;
        } else {
            parts.history += estimate_tokens(m) - pictures;
        }
    }
    let over = (parts.system + parts.images + parts.history).saturating_sub(budget);
    Fit { history, dropped, parts, over }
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

/// Tokens available for the conversation while the agent works: the context minus the reply
/// limit, but at most a quarter of it (a limit close to the whole context means "no limit").
pub fn run_budget(context_length: u32, max_tokens: u32) -> usize {
    let context = context_length as usize;
    let reserve = if max_tokens == 0 { DEFAULT_REPLY_RESERVE } else { max_tokens as usize };
    context.saturating_sub(reserve.min(context / 4))
}

/// Estimated tokens of the tool descriptions sent with every request of the agent.
pub fn specs_tokens(specs: &[crate::client::ToolSpec]) -> usize {
    serde_json::to_string(specs).map_or(0, |s| s.chars().count().div_ceil(3))
}

/// After a run went over the budget its conversation shrinks to this share of it (percent):
/// a cut at every step would make the server read the whole prompt again each time.
const TRIM_TO_PERCENT: usize = 75;
/// Tool results and arguments shorter than this are not worth taking out.
const TRIM_MIN_CHARS: usize = 300;

/// Keeps a running agent inside `budget` tokens. Only what the model gets changes, never the
/// stored history. In order, until it fits: older tool results become a short note (the newest
/// results stay), whole turns before the current question go, long texts in older calls (a
/// written file) are shortened, the newest results lose their middle. `question` = index of the
/// current user message (moves when turns go). Returns whether anything was taken out.
pub fn fit_run(conversation: &mut Vec<ChatMessage>, question: &mut usize, budget: usize) -> bool {
    let total = |c: &[ChatMessage]| c.iter().map(estimate_tokens).sum::<usize>();
    if total(conversation) <= budget {
        return false;
    }
    let target = budget * TRIM_TO_PERCENT / 100;
    let note = tr!("context.result-dropped");
    let newest = conversation.iter().rposition(|m| m.role == "assistant").map_or(0, |i| i + 1);
    for i in 0..newest {
        if total(conversation) <= target {
            return true;
        }
        let m = &mut conversation[i];
        if m.role == "tool" && m.content.as_deref().is_some_and(|c| c.chars().count() > TRIM_MIN_CHARS) {
            m.content = Some(note.clone());
        }
    }
    if total(conversation) > budget && *question < conversation.len() {
        let rest = conversation.split_off(*question + 1);
        let before = conversation.len();
        let room = target.saturating_sub(total(&rest));
        let (kept, _) = fit_history(std::mem::take(conversation), room);
        *question -= before - kept.len();
        *conversation = kept;
        conversation.extend(rest);
    }
    if total(conversation) > budget {
        for m in conversation.iter_mut() {
            m.tool_calls = m.tool_calls.take().map(shorten_arguments);
        }
    }
    loop {
        let over = total(conversation).saturating_sub(budget);
        let longest = conversation
            .iter_mut()
            .filter(|m| m.role == "tool")
            .max_by_key(|m| m.content.as_deref().map_or(0, |c| c.chars().count()));
        let Some((m, text)) = longest.and_then(|m| m.content.clone().map(|c| (m, c))) else { break };
        let length = text.chars().count();
        if over == 0 || length <= TRIM_MIN_CHARS {
            break;
        }
        // 3 characters per token, and room for the note itself.
        let max = length.saturating_sub(over * 3 + 100).max(TRIM_MIN_CHARS / 2);
        m.content = Some(crate::shell::clip_middle(&text, max, |n| tr!("tools.cut-middle", n)));
    }
    true
}

/// Long texts in the arguments of calls already made, cut (the arguments stay valid JSON).
fn shorten_arguments(mut calls: Value) -> Value {
    for call in calls.as_array_mut().into_iter().flatten() {
        let Some(mut args) = call["function"]["arguments"].as_str().and_then(|a| serde_json::from_str::<Value>(a).ok())
        else {
            continue;
        };
        let mut changed = false;
        for v in args.as_object_mut().into_iter().flat_map(|o| o.values_mut()) {
            if let Some(text) = v.as_str().filter(|t| t.chars().count() > TRIM_MIN_CHARS) {
                *v = Value::String(crate::shell::clip_middle(text, TRIM_MIN_CHARS / 2, |n| tr!("tools.cut-middle", n)));
                changed = true;
            }
        }
        if changed {
            call["function"]["arguments"] = Value::String(args.to_string());
        }
    }
    calls
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn msg(role: &str, text: &str) -> ChatMessage {
        ChatMessage { role: role.into(), content: Some(text.into()), ..Default::default() }
    }

    #[test]
    fn a_window_bigger_than_the_servers_is_not_believed() {
        assert_eq!(window(262144, Some(199936)), Some(199936), "the server would refuse more");
        assert_eq!(window(8192, Some(199936)), Some(8192), "a smaller setting stays");
        assert_eq!(window(262144, None), Some(262144), "a server that does not tell");
        assert_eq!(window(0, Some(4096)), Some(4096));
        assert_eq!(window(0, None), None);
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
    fn a_server_that_does_not_tell_its_context_is_asked_again_only_after_a_while() {
        let known = KnownContexts::default();
        let now = std::time::Instant::now();
        assert_eq!(known.get("http://a", "m", now), None, "not asked yet");
        known.put("http://a", "m", None, now);
        assert_eq!(known.get("http://a", "m", now), Some(None));
        assert_eq!(known.get("http://a", "m", now + UNKNOWN_FOR), None, "the model may be loaded by now");
        known.put("http://a", "m", Some(8192), now);
        assert_eq!(known.get("http://a", "m", now + UNKNOWN_FOR * 5), Some(Some(8192)));
        // A found window is asked again after a while too: the server may have loaded the model
        // with another context length.
        assert_eq!(known.get("http://a", "m", now + KNOWN_FOR), None);
        assert_eq!(known.get("http://b", "m", now), None);
        known.clear();
        assert_eq!(known.get("http://a", "m", now), None);
    }

    #[test]
    fn estimate_counts_text_and_images() {
        let mut m = msg("user", &"a".repeat(300));
        assert_eq!(estimate_tokens(&m), 104);
        m.images = vec!["data:".into()];
        assert_eq!(estimate_tokens(&m), 104 + IMAGE_TOKENS);
    }

    #[test]
    fn a_plan_names_the_cost_of_each_part_and_what_still_does_not_fit() {
        let system = ChatMessage { role: "system".into(), ..ChatMessage::user(&"s".repeat(9000)) };
        let mut question = ChatMessage::user("co na obrazie?");
        question.images = vec!["data:a".into(), "data:b".into()];
        let old = ChatMessage::user(&"x".repeat(3000));
        let reply = ChatMessage::assistant(&"y".repeat(3000));

        // A small window: the old turn goes, the rest still does not fit — said, not hidden.
        let fit = plan(vec![system.clone(), old.clone(), reply.clone(), question.clone()], 2500);
        assert_eq!(fit.dropped, 2, "the whole older turn");
        assert_eq!(fit.history.len(), 2, "the system prompt and the question stay");
        assert_eq!(fit.parts.system, estimate_tokens(&system));
        assert_eq!(fit.parts.images, 2 * IMAGE_TOKENS);
        assert_eq!(fit.parts.history, estimate_tokens(&question) - 2 * IMAGE_TOKENS);
        let total = fit.parts.system + fit.parts.images + fit.parts.history;
        assert_eq!(fit.over, total - 2500, "how much is still missing after dropping");

        // A window that holds it all: nothing dropped, nothing over, the parts still counted.
        let roomy = plan(vec![system.clone(), old, reply, question], 100_000);
        assert_eq!((roomy.dropped, roomy.over), (0, 0));
        assert_eq!(roomy.parts.system, estimate_tokens(&system));

        // Only a long system prompt and a short question: nothing to drop, all of it over.
        let alone = plan(vec![system.clone(), ChatMessage::user("hej")], 1000);
        assert_eq!(alone.dropped, 0);
        assert!(alone.over > 0 && alone.parts.system > 1000, "{:?}", alone.parts);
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

    fn called(id: &str, args: Value) -> ChatMessage {
        let mut m = msg("assistant", "");
        m.tool_calls = Some(
            json!([{ "id": id, "type": "function", "function": { "name": "write_file", "arguments": args.to_string() } }]),
        );
        m
    }

    fn result(id: &str, text: &str) -> ChatMessage {
        ChatMessage { tool_call_id: Some(id.into()), ..msg("tool", text) }
    }

    fn tokens(c: &[ChatMessage]) -> usize {
        c.iter().map(estimate_tokens).sum()
    }

    #[test]
    fn a_run_that_fits_is_left_alone() {
        let mut c = vec![msg("user", "zrób"), called("a", json!({})), result("a", "ok")];
        let before = c.clone();
        assert!(!fit_run(&mut c, &mut 0, 1000));
        assert_eq!(c, before);
    }

    #[test]
    fn older_tool_results_go_first_and_the_newest_stay() {
        let long = "x".repeat(3000); // ~1000 tokens
        let mut c = vec![msg("system", "s"), msg("user", "zrób")];
        for id in ["a", "b", "c"] {
            c.push(called(id, json!({ "path": id })));
            c.push(result(id, &format!("{id}{long}")));
        }
        let mut question = 1;
        assert!(fit_run(&mut c, &mut question, 2500));
        assert_eq!(question, 1);
        assert_eq!(c.len(), 8, "every call keeps its result");
        assert_eq!(c[3].content.as_deref(), Some(tr!("context.result-dropped").as_str()));
        assert!(c[7].content.as_deref().unwrap().starts_with("cxxx"), "the newest result is untouched");
        assert!(tokens(&c) <= 2500 * TRIM_TO_PERCENT / 100, "some room is left for the next steps");
    }

    #[test]
    fn then_turns_before_the_question_go() {
        let long = "x".repeat(3000);
        let mut c = vec![msg("system", "s"), msg("user", &long), msg("assistant", &long), msg("user", "teraz")];
        c.push(called("a", json!({})));
        c.push(result("a", "wynik"));
        let mut question = 3;
        assert!(fit_run(&mut c, &mut question, 1000));
        let roles: Vec<_> = c.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(roles, ["system", "user", "assistant", "tool"]);
        assert_eq!((question, c[question].content.as_deref()), (1, Some("teraz")));
    }

    #[test]
    fn at_last_long_arguments_and_the_newest_result_are_shortened() {
        let long = "x".repeat(6000); // ~2000 tokens
        let mut c = vec![msg("user", "zrób"), called("a", json!({ "path": "a.txt", "content": long }))];
        c.push(result("a", &format!("POCZĄTEK{long}KONIEC")));
        assert!(fit_run(&mut c, &mut 0, 1000));
        assert!(tokens(&c) <= 1000, "{}", tokens(&c));
        let args = c[1].tool_calls.as_ref().unwrap()[0]["function"]["arguments"].as_str().unwrap().to_string();
        let args: Value = serde_json::from_str(&args).expect("still valid JSON");
        assert_eq!(args["path"], "a.txt");
        assert!(args["content"].as_str().unwrap().contains("pominięto"));
        let shown = c[2].content.as_deref().unwrap();
        assert!(shown.starts_with("POCZĄTEK") && shown.ends_with("KONIEC"), "{shown}");
    }

    #[test]
    fn a_run_that_cannot_fit_still_ends() {
        let mut c = vec![msg("user", &"y".repeat(9000)), called("a", json!({})), result("a", &"z".repeat(9000))];
        assert!(fit_run(&mut c, &mut 0, 100));
        assert_eq!(c.len(), 3);
    }

    #[test]
    fn the_run_budget_keeps_most_of_the_context() {
        assert_eq!(run_budget(32768, 1024), 31744);
        assert_eq!(run_budget(262144, 262144), 196608);
        assert_eq!(run_budget(8000, 0), 6000);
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
