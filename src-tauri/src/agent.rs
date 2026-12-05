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
}

/// Model calls per user message ("krok n/8" in the UI).
/// Default limit of model calls in one agent run (`AppSettings::max_agent_steps`).
pub const MAX_AGENT_STEPS: u32 = 8;
/// Upper bound accepted from the settings.
pub const MAX_AGENT_STEPS_LIMIT: u32 = 50;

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

const DENIED: &str = "Użytkownik odrzucił to wywołanie narzędzia — nie zostało uruchomione.";
const STOPPED: &str = "Przerwano przez użytkownika — narzędzie nie zostało uruchomione.";

/// Progress of one tool call, reported while the agent runs.
#[derive(Debug, Clone, PartialEq)]
pub enum AgentEvent {
    ToolStarted { step: u32, call: ToolCall },
    ToolFinished { step: u32, call: ToolCall, outcome: ToolOutcome, duration_ms: i64 },
    /// Messages the user sent while the agent worked joined the conversation (steering).
    Steered { count: usize },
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

const STEP_LIMIT_NOTE: &str = "Agent zatrzymał się po osiągnięciu limitu kroków, zanim udzielił odpowiedzi.";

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

async fn run_tool(executor: &impl ToolExecutor, call: &ToolCall) -> ToolOutcome {
    let args: Value = if call.arguments.trim().is_empty() {
        Value::Object(Default::default())
    } else {
        match serde_json::from_str(&call.arguments) {
            Ok(v) => v,
            Err(e) => return ToolOutcome::err(format!("Niepoprawne argumenty (JSON): {e}")),
        }
    };
    // A failed or unknown tool is not fatal — the model gets the error and can react.
    executor
        .exec(&call.name, &args)
        .await
        .unwrap_or_else(|e| ToolOutcome::err(format!("Narzędzie nie zadziałało: {e}")))
}

/// Runs the agent for one user message. `history` already ends with that message.
/// `approve` is asked before every tool call (it may return at once or wait for the user).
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
    let specs = executor.specs();
    let mut conversation = history.to_vec();
    let mut transcript = Vec::new();

    for step in 1..=max_steps.clamp(1, MAX_AGENT_STEPS_LIMIT) {
        let (reply, cancelled) = match turn(conversation.clone(), specs.clone()).await? {
            StreamOutcome::Completed(r) => (r, false),
            StreamOutcome::Cancelled(r) => (r, true),
        };
        // Calls without an id cannot be matched to their results — give them one.
        let calls: Vec<ToolCall> = reply
            .tool_calls
            .iter()
            .enumerate()
            .map(|(i, c)| ToolCall {
                id: if c.id.is_empty() { format!("call_{step}_{i}") } else { c.id.clone() },
                ..c.clone()
            })
            .collect();

        // A stopped turn's calls never run, so they are not recorded as requested.
        let requested: &[ToolCall] = if cancelled { &[] } else { &calls };
        let entry = assistant_entry(&reply, requested);
        conversation.push(entry.message.clone());
        transcript.push(entry);

        if cancelled || calls.is_empty() {
            return Ok(AgentRun { transcript, text: reply.content, cancelled });
        }

        let mut stopped = false;
        for call in &calls {
            // Once stopped, the remaining calls still get a result: every
            // requested call must be answered for the history to stay valid.
            let approval = if stopped { Approval::Cancelled } else { approve(step, call.clone()).await };
            let outcome = match &approval {
                Approval::Allow => {
                    on_event(AgentEvent::ToolStarted { step, call: call.clone() });
                    let started = Instant::now();
                    let outcome = run_tool(executor, call).await;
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
                        _ => ToolOutcome::err(DENIED),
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
                    ToolOutcome::err(STOPPED)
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

    let note = Reply { content: STEP_LIMIT_NOTE.into(), ..Default::default() };
    transcript.push(assistant_entry(&note, &[]));
    Ok(AgentRun { transcript, text: note.content, cancelled: false })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    /// Records calls; `fail` names a tool that returns an executor error.
    #[derive(Default)]
    struct FakeTools {
        calls: Mutex<Vec<(String, Value)>>,
        fail: Option<&'static str>,
    }
    impl ToolExecutor for FakeTools {
        fn specs(&self) -> Vec<ToolSpec> {
            use crate::client::ToolFunctionSpec;
            vec![ToolSpec {
                r#type: "function".into(),
                function: ToolFunctionSpec {
                    name: "probe".into(),
                    description: None,
                    parameters: json!({ "type": "object" }),
                },
            }]
        }
        async fn exec(&self, name: &str, args: &Value) -> Result<ToolOutcome, ToolError> {
            self.calls.lock().unwrap().push((name.to_string(), args.clone()));
            if self.fail == Some(name) {
                return Err(ToolError::Unknown(name.into()));
            }
            Ok(ToolOutcome::ok(format!("wynik {name}")))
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
        let (run, seen, events) = run_scripted(
            vec![calls(&[("c1", "probe", r#"{"x":1}"#)]), answer("Gotowe.")],
            &tools,
        )
        .await;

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
        assert_eq!(tools.calls.lock().unwrap().len(), 1, "bad JSON never reaches the tool");
        assert_eq!(events.len(), 4);
        assert_eq!(run.text, "Przepraszam.");
    }

    #[tokio::test]
    async fn calls_without_ids_get_one() {
        let (run, _, _) =
            run_scripted(vec![calls(&[("", "probe", "{}")]), answer("ok")], &FakeTools::default()).await;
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
        assert_eq!(run.text, STEP_LIMIT_NOTE);
        assert_eq!(run.transcript.last().unwrap().message.role, "assistant");
    }

    #[tokio::test]
    async fn the_step_limit_comes_from_the_caller() {
        let script = (0..3).map(|i| calls(&[(&*format!("c{i}"), "probe", "{}")])).collect();
        let tools = FakeTools::default();
        let (run, seen, _) = run_limited(script, &tools, |_| Approval::Allow, 3).await;
        assert_eq!(seen.len(), 3);
        assert_eq!(run.text, STEP_LIMIT_NOTE);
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
        let (run, seen, events) = run_gated(
            vec![calls(&[("c1", "probe", "{}")]), answer("Rozumiem.")],
            &tools,
            |_| Approval::Deny,
        )
        .await;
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
        let (run, _, _) = run_gated(
            vec![calls(&[("c1", "probe", "{}")]), answer("Dobrze.")],
            &tools,
            |_| Approval::Blocked("Zablokowane regułą: run_command *del *".into()),
        )
        .await;
        assert!(tools.calls.lock().unwrap().is_empty());
        let result = run.transcript[1].outcome.as_ref().unwrap();
        assert!(!result.ok);
        assert!(result.message.contains("Zablokowane regułą"), "{}", result.message);
    }

    #[tokio::test]
    async fn stopping_while_waiting_for_approval_ends_the_run_with_valid_history() {
        let tools = FakeTools::default();
        let (run, seen, _) = run_gated(
            vec![calls(&[("c1", "probe", "{}"), ("c2", "probe", "{}")])],
            &tools,
            |_| Approval::Cancelled,
        )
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
        let (run, _, _) = run_gated(
            vec![calls(&[("a", "probe", "{}"), ("b", "other", "{}")]), answer("ok")],
            &tools,
            |name| if name == "probe" { Approval::Allow } else { Approval::Deny },
        )
        .await;
        assert_eq!(tools.calls.lock().unwrap().len(), 1);
        assert!(run.transcript[1].outcome.as_ref().unwrap().ok);
        assert!(!run.transcript[2].outcome.as_ref().unwrap().ok);
    }
}
