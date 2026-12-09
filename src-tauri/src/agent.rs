//! Agent loop: sends the conversation to the model, executes the tools it asks
//! for, feeds the results back, and repeats until the model answers in plain text.
//!
//! The loop is independent of HTTP and Tauri: one model call is a `turn`
//! closure (in the app: a cancellable streamed request), progress is reported
//! through `on_event`. That keeps it testable with scripted turns.

use crate::client::{ChatMessage, ToolSpec};
use crate::stream::{Reply, StreamOutcome, ToolCall};
use crate::tools::{ToolError, ToolOutcome};
use serde_json::Value;
use std::future::Future;
use std::time::Instant;

/// Tools the agent can call. Async, because MCP tools talk to other processes.
#[allow(async_fn_in_trait)]
pub trait ToolExecutor {
    fn specs(&self) -> Vec<ToolSpec>;
    async fn exec(&self, name: &str, args: &Value) -> Result<ToolOutcome, ToolError>;
    /// The call with its id (a subtask needs it to report progress); by default only the name counts.
    async fn exec_call(&self, call: &ToolCall, args: &Value) -> Result<ToolOutcome, ToolError> {
        self.exec(&call.name, args).await
    }
}

/// A typical limit of model calls in one agent run (tests, live checks).
#[cfg(test)]
pub const MAX_AGENT_STEPS: u32 = 8;
/// Upper bound for a number typed in the settings.
pub const MAX_AGENT_STEPS_LIMIT: u32 = 200;
/// `AppSettings::max_agent_steps == 0`: the run ends when the model answers (or on Stop).
pub const UNLIMITED_STEPS: u32 = u32::MAX;

/// Model calls allowed in one run for the setting (`0` = no limit).
pub fn step_limit(setting: u32) -> u32 {
    if setting == 0 {
        UNLIMITED_STEPS
    } else {
        setting.min(MAX_AGENT_STEPS_LIMIT)
    }
}

/// The user's answer for one tool call (asked by the `approve` gate).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Approval {
    Allow,
    Deny,
    /// Refused by a saved rule; the text tells the model why.
    Blocked(String),
    /// The run was stopped while waiting.
    Cancelled,
}

/// Progress of one tool call, reported while the agent runs.
#[derive(Debug, Clone, PartialEq)]
pub enum AgentEvent {
    ToolStarted {
        step: u32,
        call: ToolCall,
    },
    ToolFinished {
        step: u32,
        call: ToolCall,
        outcome: ToolOutcome,
        duration_ms: i64,
    },
    /// Messages the user sent while the agent worked joined the conversation (steering).
    Steered {
        count: usize,
    },
}

/// One message produced during the run, in order, as it must be stored.
#[derive(Debug, Clone, PartialEq)]
pub struct TranscriptEntry {
    /// Exactly what the model saw (assistant turns keep their `tool_calls`).
    pub message: ChatMessage,
    /// Result of the call, for `tool` messages.
    pub outcome: Option<ToolOutcome>,
    /// The model's reasoning for assistant turns — stored, never sent back.
    pub reasoning: String,
    pub reasoning_ms: Option<i64>,
    /// Tokens and timing of an assistant turn.
    pub stats: crate::stream::ReplyStats,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AgentRun {
    pub transcript: Vec<TranscriptEntry>,
    /// Text of the last assistant turn (the answer).
    pub text: String,
    /// The user stopped the run; the last turn is partial and its tools did not run.
    pub cancelled: bool,
}

/// OpenAI wire format of the calls an assistant turn requested.
fn tool_calls_json(calls: &[ToolCall]) -> Value {
    Value::Array(
        calls
            .iter()
            .map(|c| {
                serde_json::json!({
                    "id": c.id,
                    "type": "function",
                    "function": { "name": c.name, "arguments": c.arguments },
                })
            })
            .collect(),
    )
}

fn assistant_entry(reply: &Reply, calls: &[ToolCall]) -> TranscriptEntry {
    TranscriptEntry {
        message: ChatMessage {
            role: "assistant".into(),
            content: (!reply.content.is_empty() || calls.is_empty()).then(|| reply.content.clone()),
            name: None,
            tool_calls: (!calls.is_empty()).then(|| tool_calls_json(calls)),
            tool_call_id: None,
            images: Vec::new(),
        },
        outcome: None,
        reasoning: reply.reasoning.clone(),
        reasoning_ms: reply.reasoning_ms,
        stats: reply.stats(),
    }
}

async fn run_tool(executor: &impl ToolExecutor, specs: &[ToolSpec], call: &ToolCall) -> ToolOutcome {
    if !specs.iter().any(|s| s.function.name == call.name) {
        let names: Vec<&str> = specs.iter().map(|s| s.function.name.as_str()).collect();
        let available = if names.is_empty() { tr!("agent.no-tools") } else { names.join(", ") };
        return ToolOutcome::err(tr!("agent.unknown-tool", name = call.name, available));
    }
    let Some(args) = crate::toolcall::repair_json(&call.arguments) else {
        let e = serde_json::from_str::<Value>(&call.arguments)
            .err()
            .map_or_else(|| tr!("agent.not-an-object"), |e| e.to_string());
        return ToolOutcome::err(tr!("agent.bad-arguments", e));
    };
    // A failed tool is not fatal — the model gets the error and can react.
    executor.exec_call(call, &args).await.unwrap_or_else(|e| ToolOutcome::err(tr!("agent.tool-failed", e)))
}

/// The model's calls as they will be stored and run: written-in-text calls taken out of the
/// answer, every call given an id, almost-JSON arguments rewritten as valid JSON.
fn normalize_reply(mut reply: Reply, specs: &[ToolSpec], step: u32) -> (Reply, Vec<ToolCall>) {
    if reply.tool_calls.is_empty() {
        let known: Vec<&str> = specs.iter().map(|s| s.function.name.as_str()).collect();
        if let Some((rest, found)) = crate::toolcall::extract_calls(&reply.content, &known) {
            reply.content = rest;
            reply.tool_calls = found;
        }
    }
    let calls = reply
        .tool_calls
        .iter()
        .enumerate()
        .map(|(i, c)| ToolCall {
            // Calls without an id cannot be matched to their results.
            id: if c.id.is_empty() { format!("call_{step}_{i}") } else { c.id.clone() },
            name: c.name.trim().to_string(),
            arguments: crate::toolcall::repair_json(&c.arguments)
                .map_or_else(|| c.arguments.clone(), |v| v.to_string()),
        })
        .collect();
    (reply, calls)
}

/// Nothing came back (no text, no calls) though the model was not cut off.
fn is_empty_reply(reply: &Reply) -> bool {
    reply.content.trim().is_empty() && reply.tool_calls.is_empty() && reply.finish_reason.as_deref() != Some("length")
}

/// Runs the agent for one user message. `history` already ends with that message.
/// `approve` is asked before every tool call (it may return at once or wait for the user).
/// Pictures from tool results (screenshots) go to the model as a user message right after the
/// results: OpenAI-style servers accept only text in a `tool` message. Only the newest pictures
/// stay — older ones become a line of text, so a run of screenshots does not fill the context.
/// The message lives in this run's conversation only, never in the stored transcript.
fn show_pictures(conversation: &mut Vec<ChatMessage>, pictures: Vec<String>) {
    if pictures.is_empty() {
        return;
    }
    for old in conversation.iter_mut().filter(|m| m.role == "user" && !m.images.is_empty()) {
        if old.content.as_deref() == Some(tr!("agent.picture").as_str()) {
            old.images.clear();
            old.content = Some(tr!("agent.picture-old"));
        }
    }
    let mut message = ChatMessage::user(&tr!("agent.picture"));
    message.images = pictures;
    conversation.push(message);
}

pub async fn run_agent<T, F, A, FA>(
    history: &[ChatMessage],
    executor: &impl ToolExecutor,
    max_steps: u32,
    mut turn: T,
    mut approve: A,
    mut steer: impl FnMut() -> Vec<String>,
    mut on_event: impl FnMut(AgentEvent),
) -> Result<AgentRun, String>
where
    T: FnMut(Vec<ChatMessage>, Vec<ToolSpec>) -> F,
    F: Future<Output = Result<StreamOutcome, String>>,
    A: FnMut(u32, ToolCall) -> FA,
    FA: Future<Output = Approval>,
{
    let mut conversation = history.to_vec();
    let mut transcript = Vec::new();

    for step in 1..=max_steps.max(1) {
        // Read every step: a tool may add tools (a new MCP server is usable in the same reply).
        let specs = executor.specs();
        let mut outcome = turn(conversation.clone(), specs.clone()).await?;
        // Local models sometimes return nothing at all; one more try usually works.
        if matches!(&outcome, StreamOutcome::Completed(r) if is_empty_reply(r)) {
            outcome = turn(conversation.clone(), specs.clone()).await?;
        }
        let (reply, cancelled) = match outcome {
            StreamOutcome::Completed(r) => (r, false),
            StreamOutcome::Cancelled(r) => (r, true),
        };
        let (reply, calls) = if cancelled { (reply, Vec::new()) } else { normalize_reply(reply, &specs, step) };

        // A stopped turn's calls never run, so they are not recorded as requested.
        let requested: &[ToolCall] = if cancelled { &[] } else { &calls };
        let entry = assistant_entry(&reply, requested);
        conversation.push(entry.message.clone());
        transcript.push(entry);

        if cancelled || calls.is_empty() {
            return Ok(AgentRun { transcript, text: reply.content, cancelled });
        }

        let mut stopped = false;
        let mut pictures = Vec::new();
        for call in &calls {
            // Once stopped, the remaining calls still get a result: every
            // requested call must be answered for the history to stay valid.
            let approval = if stopped { Approval::Cancelled } else { approve(step, call.clone()).await };
            let outcome = match &approval {
                Approval::Allow => {
                    on_event(AgentEvent::ToolStarted { step, call: call.clone() });
                    let started = Instant::now();
                    let outcome = run_tool(executor, &specs, call).await;
                    on_event(AgentEvent::ToolFinished {
                        step,
                        call: call.clone(),
                        outcome: outcome.clone(),
                        duration_ms: started.elapsed().as_millis() as i64,
                    });
                    outcome
                }
                Approval::Deny | Approval::Blocked(_) => {
                    let outcome = match &approval {
                        Approval::Blocked(reason) => ToolOutcome::err(reason.clone()),
                        _ => ToolOutcome::err(tr!("agent.denied")),
                    };
                    on_event(AgentEvent::ToolFinished {
                        step,
                        call: call.clone(),
                        outcome: outcome.clone(),
                        duration_ms: 0,
                    });
                    outcome
                }
                Approval::Cancelled => {
                    stopped = true;
                    ToolOutcome::err(tr!("agent.stopped"))
                }
            };
            let message = ChatMessage {
                role: "tool".into(),
                content: Some(outcome.message.clone()),
                name: Some(call.name.clone()),
                tool_calls: None,
                tool_call_id: Some(call.id.clone()),
                images: Vec::new(),
            };
            pictures.extend(outcome.image.clone());
            conversation.push(message.clone());
            transcript.push(TranscriptEntry {
                message,
                outcome: Some(outcome),
                reasoning: String::new(),
                reasoning_ms: None,
                stats: Default::default(),
            });
        }
        if stopped {
            return Ok(AgentRun { transcript, text: reply.content, cancelled: true });
        }
        show_pictures(&mut conversation, pictures);
        // Steering: what the user typed meanwhile goes in before the next model call.
        let steered = steer();
        if !steered.is_empty() {
            on_event(AgentEvent::Steered { count: steered.len() });
            for text in steered {
                let message = ChatMessage::user(&text);
                conversation.push(message.clone());
                transcript.push(TranscriptEntry {
                    message,
                    outcome: None,
                    reasoning: String::new(),
                    reasoning_ms: None,
                    stats: Default::default(),
                });
            }
        }
    }

    let note = Reply { content: tr!("agent.step-limit"), ..Default::default() };
    transcript.push(assistant_entry(&note, &[]));
    Ok(AgentRun { transcript, text: note.content, cancelled: false })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_steps_in_the_settings_means_no_limit_and_numbers_are_capped() {
        assert_eq!(step_limit(0), UNLIMITED_STEPS);
        assert_eq!(step_limit(8), 8);
        assert_eq!(step_limit(5000), MAX_AGENT_STEPS_LIMIT);
        assert_eq!(MAX_AGENT_STEPS_LIMIT, 200);
        assert_eq!(crate::config::AppSettings::default().max_agent_steps, 0, "no limit by default");
    }
    use serde_json::json;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    /// Records calls; `fail` names a tool that returns an executor error.
    #[derive(Default)]
    struct FakeTools {
        calls: Mutex<Vec<(String, Value)>>,
        fail: Option<&'static str>,
        /// Every result carries a picture (`data:…;n` = the n-th call), like a screenshot.
        pictures: bool,
        /// Tools added during the run (`probe {"add": name}`), like a new MCP server's.
        added: Mutex<Vec<String>>,
    }
    impl ToolExecutor for FakeTools {
        fn specs(&self) -> Vec<ToolSpec> {
            use crate::client::ToolFunctionSpec;
            let names = std::iter::once("probe".to_string()).chain(self.added.lock().unwrap().clone());
            names
                .map(|name| ToolSpec {
                    r#type: "function".into(),
                    function: ToolFunctionSpec { name, description: None, parameters: json!({ "type": "object" }) },
                })
                .collect()
        }
        async fn exec(&self, name: &str, args: &Value) -> Result<ToolOutcome, ToolError> {
            self.calls.lock().unwrap().push((name.to_string(), args.clone()));
            if let Some(added) = args["add"].as_str() {
                self.added.lock().unwrap().push(added.to_string());
            }
            if self.fail == Some(name) {
                return Err(ToolError::Unknown(name.into()));
            }
            let n = self.calls.lock().unwrap().len();
            let outcome = ToolOutcome::ok(format!("wynik {name}"));
            Ok(if self.pictures { outcome.with_image(format!("data:image/png;base64,{n}")) } else { outcome })
        }
    }

    fn answer(text: &str) -> StreamOutcome {
        StreamOutcome::Completed(Reply { content: text.into(), ..Default::default() })
    }

    fn calls(list: &[(&str, &str, &str)]) -> StreamOutcome {
        StreamOutcome::Completed(Reply {
            tool_calls: list
                .iter()
                .map(|(id, name, args)| ToolCall { id: (*id).into(), name: (*name).into(), arguments: (*args).into() })
                .collect(),
            ..Default::default()
        })
    }

    /// Plays scripted turns and records the conversation each turn received.
    async fn run_scripted(
        script: Vec<StreamOutcome>,
        tools: &FakeTools,
    ) -> (AgentRun, Vec<Vec<ChatMessage>>, Vec<AgentEvent>) {
        run_gated(script, tools, |_| Approval::Allow).await
    }

    async fn run_gated(
        script: Vec<StreamOutcome>,
        tools: &FakeTools,
        gate: impl Fn(&str) -> Approval,
    ) -> (AgentRun, Vec<Vec<ChatMessage>>, Vec<AgentEvent>) {
        run_limited(script, tools, gate, MAX_AGENT_STEPS).await
    }

    /// Like `run_scripted`, but `gate` answers the approval for each tool name.
    async fn run_limited(
        script: Vec<StreamOutcome>,
        tools: &FakeTools,
        gate: impl Fn(&str) -> Approval,
        steps: u32,
    ) -> (AgentRun, Vec<Vec<ChatMessage>>, Vec<AgentEvent>) {
        let script = Mutex::new(VecDeque::from(script));
        let seen = Mutex::new(Vec::new());
        let mut events = Vec::new();
        let run = run_agent(
            &[ChatMessage::user("pytanie")],
            tools,
            steps,
            |conversation, _specs| {
                seen.lock().unwrap().push(conversation);
                let next = script.lock().unwrap().pop_front().expect("model called too often");
                async move { Ok(next) }
            },
            |_step, call: ToolCall| {
                let answer = gate(&call.name);
                async move { answer }
            },
            Vec::new,
            |e| events.push(e),
        )
        .await
        .unwrap();
        (run, seen.into_inner().unwrap(), events)
    }

    #[tokio::test]
    async fn messages_sent_during_the_run_reach_the_model_at_the_next_step() {
        let tools = FakeTools::default();
        let script = Mutex::new(VecDeque::from(vec![
            calls(&[("c1", "probe", "{}")]),
            calls(&[("c2", "probe", "{}")]),
            answer("Zrobione inaczej."),
        ]));
        let seen = Mutex::new(Vec::new());
        let inbox = Mutex::new(VecDeque::from(vec![vec!["Użyj folderu Dane".to_string()], vec![]]));
        let mut events = Vec::new();
        let run = run_agent(
            &[ChatMessage::user("pytanie")],
            &tools,
            MAX_AGENT_STEPS,
            |conversation, _| {
                seen.lock().unwrap().push(conversation);
                let next = script.lock().unwrap().pop_front().unwrap();
                async move { Ok(next) }
            },
            |_, _| async { Approval::Allow },
            || inbox.lock().unwrap().pop_front().unwrap_or_default(),
            |e| events.push(e),
        )
        .await
        .unwrap();

        let second = &seen.lock().unwrap()[1];
        let last = second.last().unwrap();
        assert_eq!((last.role.as_str(), last.content.as_deref()), ("user", Some("Użyj folderu Dane")));
        assert_eq!(second[second.len() - 2].role, "tool", "after the tool result, before the next model call");
        let roles: Vec<_> = run.transcript.iter().map(|e| e.message.role.as_str()).collect();
        assert_eq!(roles, ["assistant", "tool", "user", "assistant", "tool", "assistant"], "stored in order");
        assert!(events.iter().any(|e| matches!(e, AgentEvent::Steered { count: 1 })));
        assert_eq!(run.text, "Zrobione inaczej.");
    }

    #[tokio::test]
    async fn plain_answer_ends_after_one_turn() {
        let (run, seen, events) = run_scripted(vec![answer("Cześć!")], &FakeTools::default()).await;
        assert_eq!(run.text, "Cześć!");
        assert_eq!(run.transcript.len(), 1);
        assert_eq!(seen.len(), 1);
        assert!(events.is_empty());
        assert!(!run.cancelled);
    }

    #[tokio::test]
    async fn tool_calls_run_and_the_whole_exchange_is_kept_in_order() {
        let tools = FakeTools::default();
        let (run, seen, events) =
            run_scripted(vec![calls(&[("c1", "probe", r#"{"x":1}"#)]), answer("Gotowe.")], &tools).await;

        assert_eq!(tools.calls.lock().unwrap()[0], ("probe".to_string(), json!({"x": 1})));
        // assistant(tool_calls) -> tool -> assistant(answer)
        let roles: Vec<_> = run.transcript.iter().map(|e| e.message.role.as_str()).collect();
        assert_eq!(roles, ["assistant", "tool", "assistant"]);
        let asked = run.transcript[0].message.tool_calls.as_ref().unwrap();
        assert_eq!(asked[0]["id"], "c1");
        assert_eq!(asked[0]["function"]["name"], "probe");
        assert_eq!(run.transcript[1].message.tool_call_id.as_deref(), Some("c1"));
        assert_eq!(run.transcript[1].message.content.as_deref(), Some("wynik probe"));
        assert_eq!(run.text, "Gotowe.");

        // the second turn saw the call and its result
        let second = &seen[1];
        assert_eq!(second.len(), 3);
        assert_eq!(second[2].role, "tool");

        assert!(matches!(&events[0], AgentEvent::ToolStarted { step: 1, call } if call.name == "probe"));
        assert!(matches!(&events[1], AgentEvent::ToolFinished { step: 1, outcome, .. } if outcome.ok));
    }

    #[tokio::test]
    async fn tool_errors_and_bad_arguments_go_back_to_the_model() {
        let tools = FakeTools { fail: Some("broken"), ..Default::default() };
        let (run, _, events) = run_scripted(
            vec![calls(&[("a", "broken", "{}"), ("b", "probe", "{nie json")]), answer("Przepraszam.")],
            &tools,
        )
        .await;
        let a = run.transcript[1].outcome.as_ref().unwrap();
        let b = run.transcript[2].outcome.as_ref().unwrap();
        assert!(!a.ok && !b.ok);
        assert!(b.message.contains("JSON"));
        assert!(a.message.contains("probe"), "an unknown tool lists the available ones: {}", a.message);
        assert!(tools.calls.lock().unwrap().is_empty(), "neither reaches the tool");
        assert_eq!(events.len(), 4);
        assert_eq!(run.text, "Przepraszam.");
    }

    #[tokio::test]
    async fn executor_errors_go_back_to_the_model() {
        let tools = FakeTools { fail: Some("probe"), ..Default::default() };
        let (run, _, _) = run_scripted(vec![calls(&[("a", "probe", "{}")]), answer("Ups.")], &tools).await;
        let out = run.transcript[1].outcome.as_ref().unwrap();
        assert!(!out.ok && out.message.contains("nie zadziałało"));
    }

    #[tokio::test]
    async fn calls_written_into_the_answer_text_are_run() {
        let tools = FakeTools::default();
        let text = "Sprawdzę.
<tool_call>
{\"name\": \"probe\", \"arguments\": {\"x\": 1}}
</tool_call>";
        let (run, seen, _) = run_scripted(vec![answer(text), answer("Gotowe.")], &tools).await;
        assert_eq!(tools.calls.lock().unwrap()[0], ("probe".to_string(), json!({"x": 1})));
        let first = &run.transcript[0].message;
        assert_eq!(first.content.as_deref(), Some("Sprawdzę."), "the call text is not kept as the answer");
        assert_eq!(first.tool_calls.as_ref().unwrap()[0]["function"]["name"], "probe");
        assert_eq!(seen[1].last().unwrap().role, "tool");
        assert_eq!(run.text, "Gotowe.");
    }

    #[tokio::test]
    async fn almost_json_arguments_are_repaired_and_stored_valid() {
        let tools = FakeTools::default();
        let (run, _, _) = run_scripted(vec![calls(&[("c1", "probe", "{'x': 1,}")]), answer("ok")], &tools).await;
        assert_eq!(tools.calls.lock().unwrap()[0].1, json!({"x": 1}));
        let stored = &run.transcript[0].message.tool_calls.as_ref().unwrap()[0]["function"]["arguments"];
        assert_eq!(serde_json::from_str::<Value>(stored.as_str().unwrap()).unwrap(), json!({"x": 1}));
    }

    #[tokio::test]
    async fn an_empty_reply_is_asked_again_once() {
        let (run, seen, _) = run_scripted(vec![answer(""), answer("Jest.")], &FakeTools::default()).await;
        assert_eq!((run.text.as_str(), seen.len(), run.transcript.len()), ("Jest.", 2, 1));

        let (run, seen, _) = run_scripted(vec![answer(""), answer("")], &FakeTools::default()).await;
        assert_eq!((run.text.as_str(), seen.len(), run.transcript.len()), ("", 2, 1), "only once");

        let cut = StreamOutcome::Completed(Reply { finish_reason: Some("length".into()), ..Default::default() });
        let (_, seen, _) = run_scripted(vec![cut], &FakeTools::default()).await;
        assert_eq!(seen.len(), 1, "a reply cut by max_tokens is not repeated");
    }

    #[tokio::test]
    async fn calls_without_ids_get_one() {
        let (run, _, _) = run_scripted(vec![calls(&[("", "probe", "{}")]), answer("ok")], &FakeTools::default()).await;
        let id = run.transcript[1].message.tool_call_id.clone().unwrap();
        assert!(!id.is_empty());
        assert_eq!(run.transcript[0].message.tool_calls.as_ref().unwrap()[0]["id"], id);
    }

    #[tokio::test]
    async fn a_cancelled_turn_stops_without_running_its_tools() {
        let tools = FakeTools::default();
        let cancelled = StreamOutcome::Cancelled(Reply {
            content: "Zaczynam".into(),
            tool_calls: vec![ToolCall { id: "c".into(), name: "probe".into(), arguments: "{}".into() }],
            ..Default::default()
        });
        let (run, seen, events) = run_scripted(vec![cancelled], &tools).await;
        assert!(run.cancelled);
        assert_eq!(seen.len(), 1);
        assert!(tools.calls.lock().unwrap().is_empty());
        assert!(events.is_empty());
        assert_eq!(run.text, "Zaczynam");
        // calls that never ran are not stored as requested (history stays valid)
        assert!(run.transcript[0].message.tool_calls.is_none());
    }

    #[tokio::test]
    async fn the_step_limit_ends_the_run_with_a_note() {
        let script = (0..MAX_AGENT_STEPS).map(|i| calls(&[(&*format!("c{i}"), "probe", "{}")])).collect();
        let (run, seen, _) = run_scripted(script, &FakeTools::default()).await;
        assert_eq!(seen.len() as u32, MAX_AGENT_STEPS);
        assert_eq!(run.text, tr!("agent.step-limit"));
        assert_eq!(run.transcript.last().unwrap().message.role, "assistant");
    }

    #[tokio::test]
    async fn the_step_limit_comes_from_the_caller() {
        let script = (0..3).map(|i| calls(&[(&*format!("c{i}"), "probe", "{}")])).collect();
        let tools = FakeTools::default();
        let (run, seen, _) = run_limited(script, &tools, |_| Approval::Allow, 3).await;
        assert_eq!(seen.len(), 3);
        assert_eq!(run.text, tr!("agent.step-limit"));
    }

    #[tokio::test]
    async fn reasoning_is_kept_per_turn_and_not_sent_back() {
        let thinking = StreamOutcome::Completed(Reply {
            reasoning: "Najpierw sprawdzę.".into(),
            reasoning_ms: Some(900),
            tool_calls: vec![ToolCall { id: "c".into(), name: "probe".into(), arguments: "{}".into() }],
            ..Default::default()
        });
        let (run, seen, _) = run_scripted(vec![thinking, answer("Wynik")], &FakeTools::default()).await;
        assert_eq!(run.transcript[0].reasoning, "Najpierw sprawdzę.");
        assert_eq!(run.transcript[0].reasoning_ms, Some(900));
        let sent = serde_json::to_string(&seen[1]).unwrap();
        assert!(!sent.contains("Najpierw sprawdzę."));
    }

    #[tokio::test]
    async fn a_denied_call_is_not_run_and_the_model_hears_why() {
        let tools = FakeTools::default();
        let (run, seen, events) =
            run_gated(vec![calls(&[("c1", "probe", "{}")]), answer("Rozumiem.")], &tools, |_| Approval::Deny).await;
        assert!(tools.calls.lock().unwrap().is_empty());
        let result = run.transcript[1].outcome.as_ref().unwrap();
        assert!(!result.ok);
        assert!(result.message.contains("odrzucił"), "{}", result.message);
        assert_eq!(seen[1][2].role, "tool");
        assert!(matches!(&events[..], [AgentEvent::ToolFinished { outcome, .. }] if !outcome.ok));
        assert_eq!(run.text, "Rozumiem.");
    }

    #[tokio::test]
    async fn a_call_blocked_by_a_rule_is_not_run_and_the_model_hears_the_rule() {
        let tools = FakeTools::default();
        let (run, _, _) = run_gated(vec![calls(&[("c1", "probe", "{}")]), answer("Dobrze.")], &tools, |_| {
            Approval::Blocked("Zablokowane regułą: run_command *del *".into())
        })
        .await;
        assert!(tools.calls.lock().unwrap().is_empty());
        let result = run.transcript[1].outcome.as_ref().unwrap();
        assert!(!result.ok);
        assert!(result.message.contains("Zablokowane regułą"), "{}", result.message);
    }

    #[tokio::test]
    async fn stopping_while_waiting_for_approval_ends_the_run_with_valid_history() {
        let tools = FakeTools::default();
        let (run, seen, _) =
            run_gated(vec![calls(&[("c1", "probe", "{}"), ("c2", "probe", "{}")])], &tools, |_| Approval::Cancelled)
                .await;
        assert!(run.cancelled);
        assert_eq!(seen.len(), 1);
        assert!(tools.calls.lock().unwrap().is_empty());
        // every requested call has a result, so the stored exchange is complete
        let roles: Vec<_> = run.transcript.iter().map(|e| e.message.role.as_str()).collect();
        assert_eq!(roles, ["assistant", "tool", "tool"]);
        assert!(run.transcript[1..].iter().all(|e| !e.outcome.as_ref().unwrap().ok));
    }

    #[tokio::test]
    async fn approval_is_asked_per_call() {
        let tools = FakeTools::default();
        let (run, _, _) =
            run_gated(vec![calls(&[("a", "probe", "{}"), ("b", "other", "{}")]), answer("ok")], &tools, |name| {
                if name == "probe" {
                    Approval::Allow
                } else {
                    Approval::Deny
                }
            })
            .await;
        assert_eq!(tools.calls.lock().unwrap().len(), 1);
        assert!(run.transcript[1].outcome.as_ref().unwrap().ok);
        assert!(!run.transcript[2].outcome.as_ref().unwrap().ok);
    }

    #[tokio::test]
    async fn a_picture_from_a_tool_reaches_the_model_as_a_user_message_only_in_this_run() {
        let tools = FakeTools { pictures: true, ..Default::default() };
        let script = vec![calls(&[("c1", "probe", "{}")]), calls(&[("c2", "probe", "{}")]), answer("Widzę.")];
        let (run, seen, _) = run_scripted(script, &tools).await;

        // After the first call the model sees its text result, then the picture in a user message.
        let second = &seen[1];
        assert_eq!(second[second.len() - 2].role, "tool");
        let shown = second.last().unwrap();
        assert_eq!(shown.role, "user");
        assert_eq!(shown.images, vec!["data:image/png;base64,1".to_string()]);

        // Only the newest picture stays: older ones would fill the context.
        let third = &seen[2];
        let with_images: Vec<&ChatMessage> = third.iter().filter(|m| !m.images.is_empty()).collect();
        assert_eq!(with_images.len(), 1);
        assert_eq!(with_images[0].images, vec!["data:image/png;base64,2".to_string()]);
        assert_eq!(third.iter().filter(|m| m.role == "user").count(), 3, "the older one stays as text");

        // The stored transcript has no pictures and no extra user turns.
        assert!(run.transcript.iter().all(|e| e.message.images.is_empty() && e.message.role != "user"));
        assert_eq!(run.transcript.len(), 5);
    }

    #[tokio::test]
    async fn tools_added_during_the_run_are_offered_and_run_at_the_next_step() {
        let tools = FakeTools::default();
        let script = Mutex::new(VecDeque::from(vec![
            calls(&[("c1", "probe", r#"{"add": "mcp__nowy__render"}"#)]),
            calls(&[("c2", "mcp__nowy__render", "{}")]),
            answer("Gotowe."),
        ]));
        let offered = Mutex::new(Vec::new());
        let run = run_agent(
            &[ChatMessage::user("pytanie")],
            &tools,
            MAX_AGENT_STEPS,
            |_, specs: Vec<ToolSpec>| {
                offered.lock().unwrap().push(specs.len());
                let next = script.lock().unwrap().pop_front().unwrap();
                async move { Ok(next) }
            },
            |_, _| async { Approval::Allow },
            Vec::new,
            |_| {},
        )
        .await
        .unwrap();
        assert_eq!(offered.into_inner().unwrap(), vec![1, 2, 2]);
        assert_eq!(tools.calls.lock().unwrap().len(), 2, "the new tool ran");
        assert!(run.transcript[3].outcome.as_ref().unwrap().ok);
    }
}
