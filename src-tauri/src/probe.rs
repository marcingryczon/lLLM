//! The voluntary check of a model on a server (Ustawienia → Połączenie → „Sprawdź model”): a few
//! questions with a fixed answer show which optional parameters really work for this pair. Each
//! row says what was sent, what was seen and the verdict; works / fails verdicts are kept per
//! parameter (`config::ModelCheck`) and the user may correct or forget them. A missing field alone
//! never counts as proof that something does not work: such a row stays "unknown".

use crate::client::{declined_part, ChatCompletionRequest, ChatMessage, Optional, Purpose, ToolFunctionSpec, ToolSpec};
use crate::config::AppSettings;
use crate::stream::Reply;
use serde::{Deserialize, Serialize};
use std::future::Future;
use ts_rs::TS;

/// The function of the tools check; its result is always [`TEST_VALUE`].
pub const TEST_TOOL: &str = "lllm_test_value";
pub const TEST_VALUE: &str = "4217";
/// Words that count as the right answer, in any interface language.
const GREEN: [&str; 2] = ["zielon", "green"];
const RED: [&str; 2] = ["czerwon", "red"];

/// A parameter the check looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum Part {
    /// A plain streamed answer (the base of the other rows; not kept).
    Answer,
    /// Token counts at the end of the stream (`stream_options`).
    Usage,
    /// Turning thinking off (`none` → `chat_template_kwargs` / `reasoning_effort`).
    ThinkingOff,
    /// Native or written tool calls and an answer from the result.
    Tools,
    /// A picture in the question.
    Vision,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Verdict {
    Works,
    Fails,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProbeItem {
    pub part: Part,
    /// What was sent for this parameter, as it went out.
    pub sent: String,
    /// What came back.
    pub observed: String,
    pub verdict: Verdict,
}

/// One model call of the check: the reply, or the HTTP status (when there was one) and the text.
pub type Turn = Result<Reply, (Option<u16>, String)>;

/// Runs the check of `model` with `settings`; `turn` makes one call (the app's client, or a script
/// in tests).
pub async fn run<F, Fut>(settings: &AppSettings, model: &str, mut turn: F) -> Vec<ProbeItem>
where
    F: FnMut(ChatCompletionRequest) -> Fut,
    Fut: Future<Output = Turn>,
{
    // Calm and repeatable; the model's own thinking mode unless a row changes it.
    let calm = AppSettings { temperature: 0.0, reasoning_effort: String::new(), ..settings.clone() };
    let ask = |s: &AppSettings, question: String| {
        ChatCompletionRequest::build(Purpose::Answer, s, model, vec![ChatMessage::user(&question)])
    };
    let mut items = Vec::new();

    // 1. A plain answer, with the request for token counts.
    let first = ask(&calm, tr!("probe.ask-green"));
    let usage_sent = field(&first, "stream_options");
    let mut answer = turn(first.clone()).await;
    if let Err((Some(status), body)) = &answer {
        if declined_part(*status, body, &first) == Some(Optional::StreamOptions) {
            items.push(item(Part::Usage, &usage_sent, tr!("probe.refused", reason = clip(body)), Verdict::Fails));
            answer = turn(first.without(Optional::StreamOptions)).await;
        }
    }
    let thought_by_default = matches!(&answer, Ok(r) if !r.reasoning.trim().is_empty());
    match &answer {
        Ok(reply) => {
            let verdict = says(reply, &GREEN);
            let mut seen = quote(&reply.content);
            if thought_by_default {
                seen = tr!("probe.with-thinking", answer = seen);
            }
            items.insert(0, item(Part::Answer, &tr!("probe.sent-plain"), seen, verdict));
            if !items.iter().any(|i| i.part == Part::Usage) {
                let (seen, verdict) = match reply.usage {
                    Some(u) => {
                        (tr!("probe.usage-seen", prompt = u.prompt_tokens, reply = u.completion_tokens), Verdict::Works)
                    }
                    // Not sent back is not a refusal: some servers count only on request.
                    None => (tr!("probe.usage-missing"), Verdict::Unknown),
                };
                items.push(item(Part::Usage, &usage_sent, seen, verdict));
            }
        }
        Err((_, why)) => {
            items.insert(
                0,
                item(Part::Answer, &tr!("probe.sent-plain"), tr!("probe.refused", reason = clip(why)), Verdict::Fails),
            );
            // Nothing else can be told without a working answer.
            return items;
        }
    }

    // 2. Thinking off, where it is known how (the user's list or the family rule offers "none").
    let thinking = crate::capability::thinking(&settings.model_efforts, model);
    if thinking.source != crate::capability::Source::Default && thinking.levels.iter().any(|l| l == "none") {
        let off = AppSettings { reasoning_effort: "none".into(), ..calm.clone() };
        let request = ask(&off, tr!("probe.ask-green"));
        let sent = [field(&request, "chat_template_kwargs"), field(&request, "reasoning_effort")]
            .into_iter()
            .filter(|f| !f.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let (seen, verdict) = match turn(request).await {
            Ok(r) if !r.reasoning.trim().is_empty() => (tr!("probe.still-thinking"), Verdict::Fails),
            Ok(r) if thought_by_default => (tr!("probe.no-thinking", answer = quote(&r.content)), Verdict::Works),
            // It never showed its thinking: no field is no proof.
            Ok(_) => (tr!("probe.never-thinking"), Verdict::Unknown),
            Err((_, why)) => (tr!("probe.refused", reason = clip(&why)), Verdict::Fails),
        };
        items.push(item(Part::ThinkingOff, &sent, seen, verdict));
    }

    // 3. Tools: a function with a fixed result.
    let spec = ToolSpec {
        r#type: "function".into(),
        function: ToolFunctionSpec {
            name: TEST_TOOL.into(),
            description: Some(tr!("probe.tool-description")),
            parameters: serde_json::json!({"type": "object", "properties": {}}),
        },
    };
    let question = ChatMessage::user(&tr!("probe.ask-tool", tool = TEST_TOOL));
    let request = ChatCompletionRequest {
        tools: Some(vec![spec.clone()]),
        ..ChatCompletionRequest::build(Purpose::Answer, &calm, model, vec![question.clone()])
    };
    let sent = tr!("probe.sent-tool", tool = TEST_TOOL);
    let (seen, verdict) = match turn(request).await {
        Err((_, why)) => (tr!("probe.refused", reason = clip(&why)), Verdict::Fails),
        Ok(reply) => match called(&reply) {
            None => (tr!("probe.no-call", answer = quote(&reply.content)), Verdict::Fails),
            Some((id, written)) => {
                let calls = serde_json::json!([{
                    "id": id, "type": "function", "function": {"name": TEST_TOOL, "arguments": "{}"}
                }]);
                let step = ChatMessage { tool_calls: Some(calls), content: None, ..ChatMessage::assistant("") };
                let result =
                    ChatMessage { role: "tool".into(), tool_call_id: Some(id), ..ChatMessage::user(TEST_VALUE) };
                let follow = ChatCompletionRequest {
                    tools: Some(vec![spec]),
                    ..ChatCompletionRequest::build(Purpose::Answer, &calm, model, vec![question, step, result])
                };
                let how = if written { tr!("probe.call-written") } else { tr!("probe.call-native") };
                match turn(follow).await {
                    Ok(r) if r.content.contains(TEST_VALUE) => (tr!("probe.call-used", how = how), Verdict::Works),
                    Ok(r) => (tr!("probe.call-unused", how = how, answer = quote(&r.content)), Verdict::Unknown),
                    Err((_, why)) => (tr!("probe.refused", reason = clip(&why)), Verdict::Fails),
                }
            }
        },
    };
    items.push(item(Part::Tools, &sent, seen, verdict));

    // 4. A small red picture.
    let mut question = ChatMessage::user(&tr!("probe.ask-color"));
    question.images = vec![red_picture()];
    let request = ChatCompletionRequest::build(Purpose::Answer, &calm, model, vec![question]);
    let (seen, verdict) = match turn(request).await {
        Ok(r) => (quote(&r.content), says(&r, &RED)),
        Err((_, why)) => (tr!("probe.refused", reason = clip(&why)), Verdict::Fails),
    };
    items.push(item(Part::Vision, &tr!("probe.sent-picture"), seen, verdict));
    items
}

fn item(part: Part, sent: &str, observed: String, verdict: Verdict) -> ProbeItem {
    ProbeItem { part, sent: sent.to_string(), observed, verdict }
}

/// `"key": value` of the request as it is sent (empty when it is not).
fn field(request: &ChatCompletionRequest, key: &str) -> String {
    let json = serde_json::to_value(request).unwrap_or_default();
    json.get(key).map(|v| format!("{key}: {v}")).unwrap_or_default()
}

/// Works when the answer has one of `words`; an empty one fails; anything else is not clear.
fn says(reply: &Reply, words: &[&str]) -> Verdict {
    let text = reply.content.to_lowercase();
    if words.iter().any(|w| text.contains(w)) {
        Verdict::Works
    } else if text.trim().is_empty() {
        Verdict::Fails
    } else {
        Verdict::Unknown
    }
}

/// The test function's call: native, or written into the text (`toolcall`); `true` = written.
fn called(reply: &Reply) -> Option<(String, bool)> {
    if let Some(c) = reply.tool_calls.iter().find(|c| c.name == TEST_TOOL) {
        let id = if c.id.is_empty() { "call_1".to_string() } else { c.id.clone() };
        return Some((id, false));
    }
    let (_, calls) = crate::toolcall::extract_calls(&reply.content, &[TEST_TOOL])?;
    calls.iter().any(|c| c.name == TEST_TOOL).then(|| ("call_1".to_string(), true))
}

fn quote(text: &str) -> String {
    tr!("probe.quote", text = clip(text.trim()))
}

fn clip(text: &str) -> String {
    const MAX: usize = 120;
    let text = text.trim();
    if text.chars().count() <= MAX {
        return text.to_string();
    }
    format!("{}…", text.chars().take(MAX).collect::<String>())
}

/// A 32×32 red square as a `data:` URL.
fn red_picture() -> String {
    let picture = image::RgbaImage::from_pixel(32, 32, image::Rgba([220, 30, 30, 255]));
    crate::desktop::picture_url(&picture, 32).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stream::{ToolCall, Usage};
    use std::cell::RefCell;

    fn reply(content: &str, reasoning: &str) -> Reply {
        Reply { content: content.into(), reasoning: reasoning.into(), ..Default::default() }
    }

    /// Runs the check against scripted turns; returns the items and the requests as sent.
    fn check(model: &str, script: Vec<Turn>) -> (Vec<ProbeItem>, Vec<serde_json::Value>) {
        let script = RefCell::new(script.into_iter());
        let sent = RefCell::new(Vec::new());
        let items = tauri::async_runtime::block_on(run(&AppSettings::default(), model, |req| {
            sent.borrow_mut().push(serde_json::to_value(&req).unwrap());
            let next = script.borrow_mut().next().expect("a turn more than scripted");
            async move { next }
        }));
        (items, sent.into_inner())
    }

    fn verdicts(items: &[ProbeItem]) -> Vec<(Part, Verdict)> {
        items.iter().map(|i| (i.part, i.verdict)).collect()
    }

    #[test]
    fn a_model_that_does_everything_is_seen_doing_it() {
        let mut first = reply("Zielony", "myślę…");
        first.usage = Some(Usage { prompt_tokens: 20, completion_tokens: 3 });
        let mut call = reply("", "");
        call.tool_calls = vec![ToolCall { id: "c7".into(), name: TEST_TOOL.into(), arguments: "{}".into() }];
        let (items, sent) = check(
            "Qwen3.6-27B",
            vec![
                Ok(first),
                Ok(reply("zielony", "")),
                Ok(call),
                Ok(reply("Wynik to 4217.", "")),
                Ok(reply("Czerwony", "")),
            ],
        );
        assert_eq!(
            verdicts(&items),
            [
                (Part::Answer, Verdict::Works),
                (Part::Usage, Verdict::Works),
                (Part::ThinkingOff, Verdict::Works),
                (Part::Tools, Verdict::Works),
                (Part::Vision, Verdict::Works),
            ]
        );
        assert!(items[1].sent.contains("include_usage"), "{}", items[1].sent);
        assert!(items[2].sent.contains("enable_thinking"), "the parameter as it went out: {}", items[2].sent);
        assert_eq!(sent[1]["chat_template_kwargs"], serde_json::json!({"enable_thinking": false}));
        assert_eq!(sent[2]["tools"][0]["function"]["name"], TEST_TOOL);
        assert_eq!(sent[3]["messages"][2]["tool_call_id"], "c7", "the result answers that call");
        assert!(sent[4]["messages"][0]["content"].to_string().contains("image_url"), "the picture goes as a part");
    }

    #[test]
    fn a_missing_field_is_no_proof_and_a_refusal_is() {
        // No usage, no separate thinking at all, a call written as text, a refused picture.
        let written = reply(&format!("<tool_call>{{\"name\": \"{TEST_TOOL}\", \"arguments\": {{}}}}</tool_call>"), "");
        let (items, _) = check(
            "Qwen3.6-27B",
            vec![
                Ok(reply("zielony", "")),
                Ok(reply("zielony", "")),
                Ok(written),
                Ok(reply("Nie wiem.", "")),
                Err((Some(400), "image input is not supported".into())),
            ],
        );
        assert_eq!(
            verdicts(&items),
            [
                (Part::Answer, Verdict::Works),
                (Part::Usage, Verdict::Unknown),
                (Part::ThinkingOff, Verdict::Unknown),
                (Part::Tools, Verdict::Unknown),
                (Part::Vision, Verdict::Fails),
            ]
        );
    }

    #[test]
    fn a_refused_usage_is_asked_again_and_a_model_without_thinking_levels_skips_that_row() {
        let (items, sent) = check(
            "llama-3.3",
            vec![
                Err((Some(400), "Unrecognized request argument: stream_options".into())),
                Ok(reply("zielony", "")),
                Ok(reply("Nie mam narzędzi.", "")),
                Ok(reply("czerwony", "")),
            ],
        );
        assert!(sent[1].get("stream_options").is_none(), "asked again without it");
        assert!(items.iter().any(|i| i.part == Part::Usage && i.verdict == Verdict::Fails));
        assert!(!items.iter().any(|i| i.part == Part::ThinkingOff), "an unknown model: no guess how to turn it off");
        assert!(items.iter().any(|i| i.part == Part::Tools && i.verdict == Verdict::Fails));
        let (coder, _) = check(
            "Qwen3-Coder-30B-A3B-Instruct",
            vec![Ok(reply("zielony", "")), Ok(reply("brak", "")), Ok(reply("czerwony", ""))],
        );
        assert!(!coder.iter().any(|i| i.part == Part::ThinkingOff), "a model with one mode has nothing to turn off");
    }

    #[test]
    fn nothing_else_is_asked_when_even_a_plain_answer_fails() {
        let (items, sent) = check("m", vec![Err((Some(401), "unauthorized".into()))]);
        assert_eq!(verdicts(&items), [(Part::Answer, Verdict::Fails)]);
        assert_eq!(sent.len(), 1);
    }

    #[test]
    fn rows_cross_the_bridge_in_kebab_and_camel_case() {
        let json = serde_json::to_value(item(Part::ThinkingOff, "x", "y".into(), Verdict::Works)).unwrap();
        assert_eq!((json["part"].as_str(), json["verdict"].as_str()), (Some("thinking-off"), Some("works")));
    }
}
