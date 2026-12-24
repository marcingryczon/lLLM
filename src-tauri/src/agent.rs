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
    /// Names that run though `specs` does not describe them (`mcp_demand`).
    fn unlisted(&self) -> Vec<String> {
        Vec::new()
    }
    /// A call of a tool the model was not given the schema of yet: what to tell it instead of
    /// running (and before asking the user).
    fn not_described(&self, _name: &str, _arguments: &str) -> Option<ToolOutcome> {
        None
    }
    async fn exec(&self, name: &str, args: &Value) -> Result<ToolOutcome, ToolError>;
    /// The call with its id (a subtask needs it to report progress); by default only the name counts.
    async fn exec_call(&self, call: &ToolCall, args: &Value) -> Result<ToolOutcome, ToolError> {
        self.exec(&call.name, args).await
    }
    /// A call the app makes itself when the model is done (the project's check after edits):
    /// the tool and its arguments. When it succeeds the run ends, otherwise the model goes on.
    fn closing_call(&self) -> Option<(&'static str, Value)> {
        None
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
    /// Older tool results were taken out of the model's context (told once per run).
    Trimmed,
    /// Messages the user sent while the agent worked joined the conversation (steering).
    Steered {
        count: usize,
    },
    /// The transcript from `from` on is now `entries` (a step was added or changed): the app writes
    /// it down at once, so a reply cut by closing the app is not lost (`journal.rs`).
    Recorded {
        from: usize,
        entries: Vec<TranscriptEntry>,
    },
}

fn recorded(transcript: &[TranscriptEntry], from: usize) -> AgentEvent {
    AgentEvent::Recorded { from, entries: transcript[from.min(transcript.len())..].to_vec() }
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

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentRun {
    pub transcript: Vec<TranscriptEntry>,
    /// Text of the last assistant turn (the answer).
    pub text: String,
    /// The user stopped the run; the last turn is partial and its tools did not run.
    pub cancelled: bool,
    /// The run ended on a failed model call. What was done before it is in `transcript`.
    pub error: Option<String>,
    /// The app ended the run itself (step limit, going in circles): the task is not done.
    pub gave_up: bool,
}

/// What bounds one run.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Model calls.
    pub steps: u32,
    /// Tokens for the conversation with the tool descriptions (`None` = context length unknown).
    pub context: Option<usize>,
    /// Each step's reasoning goes back with it at the next steps (`model_family::keeps_reasoning`).
    pub keep_reasoning: bool,
}

/// From this many identical steps in a row the model is told to stop repeating.
const REPEATS_NOTED: u32 = 3;
/// The run ends after this many when the calls fail…
const REPEATS_FAILING: u32 = 5;
/// …and after this many when they work (waiting for something is a fair reason to look again).
const REPEATS_WORKING: u32 = 10;

#[derive(Debug, PartialEq, Eq)]
enum Progress {
    New,
    Repeated(u32),
    Looping(u32),
}

/// Notices an agent going in circles: steps made only of calls already seen in this run with
/// the same result (also alternating ones). A new call or a new result starts the count again.
#[derive(Default)]
struct Repeats {
    seen: std::collections::HashMap<(String, String), String>,
    /// Steps in a row that brought nothing new.
    stale: u32,
}

impl Repeats {
    fn step(&mut self, results: &[(&ToolCall, ToolOutcome)]) -> Progress {
        let (mut new, mut failing) = (false, true);
        for (call, outcome) in results {
            failing &= !outcome.ok;
            // Keys and clicks repeat on purpose; what they changed is on the screen, not in the text.
            // An MCP tool that returns the same picture again is going in circles like any other.
            let repeatable = crate::desktop::is_desktop_tool(&call.name)
                || (!outcome.images.is_empty() && !call.name.starts_with("mcp__"));
            // Numbers in an error (times, process ids) change without meaning anything.
            let result = match outcome.ok {
                true => outcome.message.clone(),
                false => outcome.message.chars().filter(|c| !c.is_ascii_digit()).collect(),
            };
            let before = self.seen.insert((call.name.clone(), call.arguments.clone()), result.clone());
            new |= repeatable || before.as_ref() != Some(&result);
        }
        if new {
            self.stale = 0;
            return Progress::New;
        }
        self.stale += 1;
        let count = self.stale + 1;
        match count {
            n if n >= if failing { REPEATS_FAILING } else { REPEATS_WORKING } => Progress::Looping(n),
            n if n >= REPEATS_NOTED => Progress::Repeated(n),
            _ => Progress::New,
        }
    }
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

/// A message that is not the model's: a tool result or a user message sent meanwhile.
fn other_entry(message: ChatMessage, outcome: Option<ToolOutcome>) -> TranscriptEntry {
    TranscriptEntry { message, outcome, reasoning: String::new(), reasoning_ms: None, stats: Default::default() }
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
            reasoning: (!reply.reasoning.trim().is_empty()).then(|| reply.reasoning.clone()),
        },
        outcome: None,
        reasoning: reply.reasoning.clone(),
        reasoning_ms: reply.reasoning_ms,
        stats: reply.stats(),
    }
}

async fn run_tool(executor: &impl ToolExecutor, specs: &[ToolSpec], call: &ToolCall) -> ToolOutcome {
    if !specs.iter().any(|s| s.function.name == call.name) && !executor.unlisted().contains(&call.name) {
        let unlisted = executor.unlisted();
        let names: Vec<&str> =
            specs.iter().map(|s| s.function.name.as_str()).chain(unlisted.iter().map(String::as_str)).collect();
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
fn normalize_reply(mut reply: Reply, known: &[&str], step: u32) -> (Reply, Vec<ToolCall>) {
    if reply.tool_calls.is_empty() {
        if let Some((rest, found)) = crate::toolcall::extract_calls(&reply.content, known) {
            reply.content = rest;
            reply.tool_calls = found;
        } else if reply.content.trim().is_empty() {
            // Nothing to answer with, but a call written inside the thinking (Qwen3.6 does it):
            // run it rather than end the reply empty. With an answer, a call there is only an idea.
            if let Some((rest, found)) = crate::toolcall::extract_calls(&reply.reasoning, known) {
                reply.reasoning = rest;
                reply.tool_calls = found;
            }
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

/// An empty answer whose thinking holds a call `normalize_reply` will run: no need to ask again.
fn calls_in_thinking(reply: &Reply, known: &[&str]) -> bool {
    crate::toolcall::extract_calls(&reply.reasoning, known).is_some()
}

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

/// Runs the agent for one user message. `history` already ends with that message.
/// `approve` is asked before every tool call (it may return at once or wait for the user).
/// A failed model call ends the run with `error`; what the tools did until then is kept.
pub async fn run_agent<T, F, A, FA>(
    history: &[ChatMessage],
    executor: &impl ToolExecutor,
    limits: Limits,
    mut turn: T,
    mut approve: A,
    mut steer: impl FnMut() -> Vec<String>,
    mut on_event: impl FnMut(AgentEvent),
) -> AgentRun
where
    T: FnMut(Vec<ChatMessage>, Vec<ToolSpec>) -> F,
    F: Future<Output = Result<StreamOutcome, String>>,
    A: FnMut(u32, ToolCall) -> FA,
    FA: Future<Output = Approval>,
{
    let mut conversation = history.to_vec();
    let mut transcript = Vec::new();
    let mut repeats = Repeats::default();
    let mut question = conversation.len().saturating_sub(1);
    // How the server counts against our estimate, known from the first reply with usage.
    let mut scale = 1.0_f64;
    let mut trimmed = false;

    for step in 1..=limits.steps.max(1) {
        // Read every step: a tool may add tools (a new MCP server is usable in the same reply).
        let specs = executor.specs();
        let tools = crate::context::specs_tokens(&specs);
        let unlisted = executor.unlisted();
        let known: Vec<&str> =
            specs.iter().map(|s| s.function.name.as_str()).chain(unlisted.iter().map(String::as_str)).collect();
        if let Some(limit) = limits.context {
            let budget = ((limit as f64 / scale) as usize).saturating_sub(tools);
            if crate::context::fit_run(&mut conversation, &mut question, budget) && !trimmed {
                trimmed = true;
                on_event(AgentEvent::Trimmed);
            }
        }
        let mut outcome = turn(conversation.clone(), specs.clone()).await;
        // Local models sometimes return nothing at all; one more try usually works.
        if matches!(&outcome, Ok(StreamOutcome::Completed(r)) if is_empty_reply(r) && !calls_in_thinking(r, &known)) {
            outcome = turn(conversation.clone(), specs.clone()).await;
        }
        let (reply, cancelled, error) = match outcome {
            Ok(StreamOutcome::Completed(r)) if is_empty_reply(&r) && r.reasoning.is_empty() => {
                (r, false, Some(tr!("chat.empty-reply")))
            }
            Ok(StreamOutcome::Completed(r)) => (r, false, None),
            Ok(StreamOutcome::Cancelled(r)) => (r, true, None),
            Ok(StreamOutcome::Broken(r, why)) => (r, false, Some(why)),
            Err(why) => (Reply::default(), false, Some(why)),
        };
        if let Some(error) = error {
            // Text that arrived stays; calls of a broken turn may be incomplete, so they do not run.
            if !reply.content.is_empty() || !reply.reasoning.is_empty() {
                transcript.push(assistant_entry(&reply, &[]));
            }
            return AgentRun { transcript, text: reply.content, cancelled: false, error: Some(error), gave_up: false };
        }
        if let Some(usage) = reply.usage.filter(|u| u.prompt_tokens > 0) {
            let estimate = tools + conversation.iter().map(crate::context::estimate_tokens).sum::<usize>();
            scale = (usage.prompt_tokens as f64 / estimate.max(1) as f64).clamp(0.3, 3.0);
        }
        let (mut reply, mut calls) = if cancelled { (reply, Vec::new()) } else { normalize_reply(reply, &known, step) };
        let closing = if cancelled || !calls.is_empty() { None } else { executor.closing_call() };
        if let Some((name, args)) = &closing {
            let id = format!("closing_{step}");
            calls.push(ToolCall { id, name: name.to_string(), arguments: args.to_string() });
        }

        // Some local models write the whole answer while thinking and then nothing: that text is
        // the answer, not an empty bubble with a folded "Rozumowanie".
        if !cancelled
            && calls.is_empty()
            && reply.content.trim().is_empty()
            && reply.finish_reason.as_deref() != Some("length")
        {
            reply.content = std::mem::take(&mut reply.reasoning);
            reply.reasoning_ms = None;
        }

        // A stopped turn's calls never run, so they are not recorded as requested.
        let requested: &[ToolCall] = if cancelled { &[] } else { &calls };
        let entry = assistant_entry(&reply, requested);
        let mut sent = entry.message.clone();
        if !limits.keep_reasoning {
            sent.reasoning = None;
        }
        conversation.push(sent);
        transcript.push(entry);
        if !cancelled && !calls.is_empty() {
            on_event(recorded(&transcript, transcript.len() - 1));
        }

        if cancelled || calls.is_empty() {
            return AgentRun { transcript, text: reply.content, cancelled, error: None, gave_up: false };
        }

        let mut stopped = false;
        let mut ran = false;
        let mut pictures = Vec::new();
        let mut results = Vec::new();
        for call in &calls {
            // Once stopped, the remaining calls still get a result: every
            // requested call must be answered for the history to stay valid.
            let early = (!stopped).then(|| executor.not_described(&call.name, &call.arguments)).flatten();
            let approval = if stopped {
                Approval::Cancelled
            } else if let Some(told) = &early {
                Approval::Blocked(told.message.clone())
            } else {
                approve(step, call.clone()).await
            };
            let outcome = match &approval {
                Approval::Allow => {
                    ran = true;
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
                reasoning: None,
            };
            pictures.extend(outcome.images.clone());
            conversation.push(message.clone());
            results.push((call, outcome.clone()));
            transcript.push(other_entry(message, Some(outcome)));
            on_event(recorded(&transcript, transcript.len() - 1));
        }
        if stopped {
            return AgentRun { transcript, text: reply.content, cancelled: true, error: None, gave_up: false };
        }
        // The answer stands when the check passed, or could not run at all (a "deny" rule). It is
        // stored after the check: a conversation ends with an answer, never with a tool result.
        if closing.is_some() && (!ran || results.iter().all(|(_, o)| o.ok)) {
            let answered = transcript.len() - 1 - results.len();
            let asked = assistant_entry(&Reply::default(), &calls);
            transcript[answered] = asked;
            transcript.push(assistant_entry(&reply, &[]));
            return AgentRun { transcript, text: reply.content, cancelled: false, error: None, gave_up: false };
        }
        let progress = repeats.step(&results);
        if let Progress::Repeated(count) = progress {
            // Part of the result, so the history stays a plain call–result exchange.
            let note = format!("\n\n{}", tr!("agent.repeated", count));
            for m in [conversation.last_mut(), transcript.last_mut().map(|e| &mut e.message)].into_iter().flatten() {
                m.content.get_or_insert_default().push_str(&note);
            }
            on_event(recorded(&transcript, transcript.len() - 1));
        }
        show_pictures(&mut conversation, pictures);
        // Steering: what the user typed meanwhile goes in before the next model call.
        let steered = steer();
        if let (Progress::Looping(count), true) = (&progress, steered.is_empty()) {
            let name = calls.last().map_or("", |c| c.name.as_str());
            return finish_with_note(transcript, tr!("agent.loop", count, name));
        }
        if !steered.is_empty() {
            repeats = Repeats::default();
            on_event(AgentEvent::Steered { count: steered.len() });
            let from = transcript.len();
            for text in steered {
                let message = ChatMessage::user(&text);
                conversation.push(message.clone());
                transcript.push(other_entry(message, None));
            }
            on_event(recorded(&transcript, from));
        }
    }

    finish_with_note(transcript, tr!("agent.step-limit"))
}

/// Ends a run the app stopped itself: the note is stored as the answer.
fn finish_with_note(mut transcript: Vec<TranscriptEntry>, text: String) -> AgentRun {
    let note = Reply { content: text, ..Default::default() };
    transcript.push(assistant_entry(&note, &[]));
    AgentRun { transcript, text: note.content, cancelled: false, error: None, gave_up: true }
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
        /// Results of the app's own closing calls still to come (`false` = the check fails).
        closing: Mutex<VecDeque<bool>>,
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
            if name == "check" {
                return Ok(match args["passes"].as_bool() {
                    Some(true) => ToolOutcome::ok("testy przeszły"),
                    _ => ToolOutcome::err("test nie przeszedł"),
                });
            }
            if self.fail == Some(name) {
                return Err(ToolError::Unknown(name.into()));
            }
            let n = self.calls.lock().unwrap().len();
            let outcome = ToolOutcome::ok(format!("wynik {name}"));
            Ok(if self.pictures { outcome.with_image(format!("data:image/png;base64,{n}")) } else { outcome })
        }
        fn closing_call(&self) -> Option<(&'static str, Value)> {
            self.closing.lock().unwrap().pop_front().map(|passes| ("check", json!({ "passes": passes })))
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
            Limits { steps, context: None, keep_reasoning: false },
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
            |e| {
                if !matches!(e, AgentEvent::Recorded { .. }) {
                    events.push(e)
                }
            },
        )
        .await;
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
            Limits { steps: MAX_AGENT_STEPS, context: None, keep_reasoning: false },
            |conversation, _| {
                seen.lock().unwrap().push(conversation);
                let next = script.lock().unwrap().pop_front().unwrap();
                async move { Ok(next) }
            },
            |_, _| async { Approval::Allow },
            || inbox.lock().unwrap().pop_front().unwrap_or_default(),
            |e| events.push(e),
        )
        .await;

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
    async fn a_failed_closing_check_goes_back_to_the_model_and_a_passed_one_ends_the_run() {
        let tools = FakeTools {
            closing: Mutex::new([false, true].into()),
            added: Mutex::new(vec!["check".into()]),
            ..Default::default()
        };
        let (run, seen, _) = run_scripted(vec![answer("Gotowe."), answer("Poprawione.")], &tools).await;
        assert_eq!(run.text, "Poprawione.");
        assert_eq!(run.error, None);
        let last = seen[1].last().unwrap();
        assert_eq!((last.role.as_str(), last.content.as_deref()), ("tool", Some("test nie przeszedł")));
        let roles: Vec<_> = run.transcript.iter().map(|e| e.message.role.as_str()).collect();
        assert_eq!(roles, ["assistant", "tool", "assistant", "tool", "assistant"], "the answer comes last");
        assert_eq!(run.transcript[2].message.content, None);
        assert_eq!(run.transcript[4].message.content.as_deref(), Some("Poprawione."));
        assert_eq!(run.transcript[0].message.content.as_deref(), Some("Gotowe."));
        assert_eq!(run.transcript[2].message.tool_calls.as_ref().unwrap()[0]["function"]["name"], "check");
    }

    #[tokio::test]
    async fn a_closing_check_that_may_not_run_does_not_hold_the_answer() {
        let tools = FakeTools {
            closing: Mutex::new([true, true].into()),
            added: Mutex::new(vec!["check".into()]),
            ..Default::default()
        };
        let gate = |_: &str| Approval::Blocked("reguła".into());
        let (run, seen, _) = run_gated(vec![answer("Gotowe.")], &tools, gate).await;
        assert_eq!((run.text.as_str(), seen.len()), ("Gotowe.", 1));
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

    /// Every step is reported as soon as it exists (the app writes it down at once): before the
    /// model is asked again, the call and its result are already out.
    #[tokio::test]
    async fn each_step_is_reported_before_the_next_model_call() {
        let tools = FakeTools::default();
        let recorded: Mutex<Vec<TranscriptEntry>> = Mutex::new(Vec::new());
        let mut script = VecDeque::from(vec![calls(&[("a", "probe", "{}")]), answer("Gotowe.")]);
        let mut asked = 0;
        let run = run_agent(
            &[ChatMessage::user("pytanie")],
            &tools,
            Limits { steps: MAX_AGENT_STEPS, context: None, keep_reasoning: false },
            |_conversation, _specs| {
                asked += 1;
                if asked == 2 {
                    let so_far = recorded.lock().unwrap();
                    let roles: Vec<&str> = so_far.iter().map(|e| e.message.role.as_str()).collect();
                    assert_eq!(roles, ["assistant", "tool"], "the call and its result are written down first");
                    assert!(so_far[1].outcome.as_ref().unwrap().ok);
                }
                let next = script.pop_front().expect("model called too often");
                async move { Ok(next) }
            },
            |_step, _call: ToolCall| async { Approval::Allow },
            Vec::new,
            |e| {
                if let AgentEvent::Recorded { from, entries } = e {
                    let mut so_far = recorded.lock().unwrap();
                    so_far.truncate(from);
                    so_far.extend(entries);
                }
            },
        )
        .await;
        assert_eq!(asked, 2);
        assert_eq!(recorded.into_inner().unwrap()[..2], run.transcript[..2]);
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
        assert_eq!((run.text.as_str(), seen.len(), run.transcript.len()), ("", 2, 0), "only once");
        assert_eq!(run.error, Some(tr!("chat.empty-reply")), "the user hears about it");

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
        let script =
            (0..MAX_AGENT_STEPS).map(|i| calls(&[(&*format!("c{i}"), "probe", &*format!("{{\"x\":{i}}}"))])).collect();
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

    /// Runs the script; a turn can also fail. Returns the size of every request and how many
    /// times the user was told about trimming.
    async fn run_turns(
        script: Vec<Result<StreamOutcome, String>>,
        context: Option<usize>,
    ) -> (AgentRun, Vec<usize>, u32) {
        let script = Mutex::new(VecDeque::from(script));
        let (sent, mut trimmed) = (Mutex::new(Vec::new()), 0);
        let run = run_agent(
            &[ChatMessage::user("pytanie")],
            &BigTool,
            Limits { steps: UNLIMITED_STEPS, context, keep_reasoning: false },
            |conversation, specs| {
                let size = conversation.iter().map(crate::context::estimate_tokens).sum::<usize>()
                    + crate::context::specs_tokens(&specs);
                sent.lock().unwrap().push(size);
                let next = script.lock().unwrap().pop_front().expect("model called too often");
                async move { next }
            },
            |_, _| async { Approval::Allow },
            Vec::new,
            |e| trimmed += u32::from(e == AgentEvent::Trimmed),
        )
        .await;
        (run, sent.into_inner().unwrap(), trimmed)
    }

    /// `probe` returns ~1000 tokens of text.
    struct BigTool;
    impl ToolExecutor for BigTool {
        fn specs(&self) -> Vec<ToolSpec> {
            FakeTools::default().specs()
        }
        async fn exec(&self, _: &str, args: &Value) -> Result<ToolOutcome, ToolError> {
            Ok(ToolOutcome::ok(format!("{args} {}", "x".repeat(3000))))
        }
    }

    #[tokio::test]
    async fn a_failed_model_call_keeps_what_was_done_before_it() {
        let script = vec![Ok(calls(&[("c1", "probe", "{}")])), Err("serwer padł".to_string())];
        let (run, _, _) = run_turns(script, None).await;
        assert_eq!(run.error.as_deref(), Some("serwer padł"));
        let roles: Vec<_> = run.transcript.iter().map(|e| e.message.role.as_str()).collect();
        assert_eq!(roles, ["assistant", "tool"]);
    }

    #[tokio::test]
    async fn a_reply_broken_mid_text_keeps_the_text_but_not_its_calls() {
        let partial = Reply {
            content: "Zmieniam plik".into(),
            tool_calls: vec![ToolCall { id: "c".into(), name: "probe".into(), arguments: "{\"a".into() }],
            ..Default::default()
        };
        let (run, _, _) = run_turns(vec![Ok(StreamOutcome::Broken(partial, "urwane".into()))], None).await;
        assert_eq!((run.text.as_str(), run.error.as_deref()), ("Zmieniam plik", Some("urwane")));
        assert_eq!(run.transcript.len(), 1);
        assert!(run.transcript[0].message.tool_calls.is_none());
    }

    #[tokio::test]
    async fn the_conversation_stays_inside_the_context_while_the_agent_works() {
        let mut script: Vec<_> =
            (0..12).map(|i| Ok(calls(&[(&*format!("c{i}"), "probe", &*format!("{{\"n\":{i}}}"))]))).collect();
        script.push(Ok(answer("Koniec.")));
        let (run, sent, trimmed) = run_turns(script, Some(4000)).await;
        assert_eq!(run.text, "Koniec.");
        assert!(sent.iter().all(|n| *n <= 4000), "{sent:?}");
        assert_eq!(trimmed, 1, "the user is told once");
        let stored = run.transcript.iter().filter(|e| e.outcome.is_some());
        assert!(stored.into_iter().all(|e| e.message.content.as_ref().unwrap().len() > 3000), "stored in full");
    }

    #[tokio::test]
    async fn the_server_s_own_token_count_corrects_the_estimate() {
        // The server counts twice as many tokens as we do: the limit is met at half our estimate.
        let turn = |i: i64, prompt: usize| {
            let arguments = format!("{{\"n\":{i}}}");
            Ok(StreamOutcome::Completed(Reply {
                tool_calls: vec![ToolCall { id: format!("c{i}"), name: "probe".into(), arguments }],
                usage: Some(crate::stream::Usage { prompt_tokens: 2 * prompt as i64, completion_tokens: 1 }),
                ..Default::default()
            }))
        };
        let first = 4 + 3 + crate::context::specs_tokens(&FakeTools::default().specs());
        let script = vec![turn(0, first), turn(1, first + 1045), Ok(answer("ok"))];
        let (_, sent, trimmed) = run_turns(script, Some(4000)).await;
        assert!(sent[2] <= 2000, "{sent:?}");
        assert_eq!(trimmed, 1);
    }

    #[tokio::test]
    async fn a_failing_call_repeated_without_end_stops_the_run() {
        let tools = FakeTools { fail: Some("probe"), ..Default::default() };
        let script = (0..20).map(|i| calls(&[(&*format!("c{i}"), "probe", "{}")])).collect();
        let (run, seen, _) = run_limited(script, &tools, |_| Approval::Allow, UNLIMITED_STEPS).await;
        assert_eq!(seen.len(), REPEATS_FAILING as usize);
        assert_eq!(run.text, tr!("agent.loop", count = REPEATS_FAILING, name = "probe"));
        assert_eq!(run.transcript.last().unwrap().message.role, "assistant");
        let heard = |n: usize| seen[n].last().unwrap().content.clone().unwrap().contains("Nie powtarzaj");
        assert!(!heard(2) && heard(3), "the model is warned after the third identical call");
    }

    #[tokio::test]
    async fn alternating_calls_that_bring_nothing_new_are_a_loop_too() {
        let args = ["{\"a\":1}", "{\"b\":1}"];
        let script = (0..40).map(|i| calls(&[(&*format!("c{i}"), "probe", args[i % 2])])).collect();
        let (run, seen, _) = run_limited(script, &FakeTools::default(), |_| Approval::Allow, UNLIMITED_STEPS).await;
        assert_eq!(seen.len(), REPEATS_WORKING as usize + 1);
        assert!(run.text.contains("probe"), "{}", run.text);
    }

    #[test]
    fn new_work_between_repeats_is_no_loop() {
        let call = |name: &str, args: &str| ToolCall { id: "x".into(), name: name.into(), arguments: args.into() };
        let mut r = Repeats::default();
        let test = call("run_command", "cargo test");
        for i in 0..30 {
            // The same failing test run after a different edit each time.
            assert_eq!(r.step(&[(&call("edit_file", &i.to_string()), ToolOutcome::ok("ok"))]), Progress::New);
            assert_eq!(r.step(&[(&test, ToolOutcome::err("1 failed"))]), Progress::New);
        }
        let key = call("press_keys", "Tab");
        for _ in 0..30 {
            assert_eq!(r.step(&[(&key, ToolOutcome::ok("ok"))]), Progress::New, "keys repeat on purpose");
        }
        let mut r = Repeats::default();
        let last = (0..5).map(|i| r.step(&[(&test, ToolOutcome::err(format!("failed in 0.{i}s")))])).last();
        assert_eq!(last, Some(Progress::Looping(5)), "times in an error do not make it new");
    }

    fn thinking_then_answer() -> Vec<StreamOutcome> {
        let thinking = StreamOutcome::Completed(Reply {
            reasoning: "Najpierw sprawdzę.".into(),
            tool_calls: vec![ToolCall { id: "c".into(), name: "probe".into(), arguments: "{}".into() }],
            ..Default::default()
        });
        vec![thinking, answer("Wynik")]
    }

    async fn run_keeping(script: Vec<StreamOutcome>, keep_reasoning: bool) -> (AgentRun, Vec<Vec<ChatMessage>>) {
        let script = Mutex::new(VecDeque::from(script));
        let seen = Mutex::new(Vec::new());
        let run = run_agent(
            &[ChatMessage::user("pytanie")],
            &FakeTools::default(),
            Limits { steps: MAX_AGENT_STEPS, context: None, keep_reasoning },
            |conversation, _| {
                seen.lock().unwrap().push(conversation);
                let next = script.lock().unwrap().pop_front().expect("model called too often");
                async move { Ok(next) }
            },
            |_, _| async { Approval::Allow },
            Vec::new,
            |_| {},
        )
        .await;
        (run, seen.into_inner().unwrap())
    }

    #[tokio::test]
    async fn a_family_that_wants_its_reasoning_back_gets_it_at_the_next_step() {
        let (_, seen) = run_keeping(thinking_then_answer(), true).await;
        assert_eq!(seen[1][1].reasoning.as_deref(), Some("Najpierw sprawdzę."));
        let (_, seen) = run_keeping(thinking_then_answer(), false).await;
        assert_eq!(seen[1][1].reasoning, None, "other models: the conversation stays as before");
    }

    #[test]
    fn reasoning_sent_back_counts_toward_the_context() {
        let mut m = ChatMessage::assistant("x");
        let bare = crate::context::estimate_tokens(&m);
        m.reasoning = Some("myśl ".repeat(300));
        assert!(crate::context::estimate_tokens(&m) >= bare + 400);
    }

    #[tokio::test]
    async fn an_answer_written_only_while_thinking_is_shown_as_the_answer() {
        let thought =
            || StreamOutcome::Completed(Reply { reasoning: "Zadania: PRB-1, PRB-2.".into(), ..Default::default() });
        // Asked once more first, as for any empty answer.
        let (run, seen, _) = run_scripted(vec![thought(), thought()], &FakeTools::default()).await;
        assert_eq!(seen.len(), 2);
        assert_eq!(run.text, "Zadania: PRB-1, PRB-2.");
        assert!(run.error.is_none());
        assert_eq!(run.transcript[0].message.content.as_deref(), Some("Zadania: PRB-1, PRB-2."));
        assert!(run.transcript[0].reasoning.is_empty());
    }

    #[tokio::test]
    async fn a_call_written_only_into_the_reasoning_is_run() {
        // Qwen3.6 sometimes writes its call inside the thinking and leaves the answer empty.
        let tools = FakeTools::default();
        let inside = StreamOutcome::Completed(Reply {
            reasoning: "Muszę sprawdzić.\n<tool_call>\n<function=probe>\n<parameter=x>\n1\n</parameter>\n</function>\n</tool_call>".into(),
            ..Default::default()
        });
        let (run, _, _) = run_scripted(vec![inside, answer("Gotowe.")], &tools).await;
        assert_eq!(tools.calls.lock().unwrap()[0].0, "probe");
        assert_eq!(run.text, "Gotowe.");
    }

    #[tokio::test]
    async fn a_call_only_mentioned_in_the_reasoning_of_a_real_answer_is_not_run() {
        let tools = FakeTools::default();
        let answered = StreamOutcome::Completed(Reply {
            reasoning:
                "Mógłbym wywołać <tool_call>{\"name\": \"probe\", \"arguments\": {}}</tool_call>, ale nie trzeba."
                    .into(),
            content: "Odpowiedź bez narzędzi.".into(),
            ..Default::default()
        });
        let (run, _, _) = run_scripted(vec![answered], &tools).await;
        assert!(tools.calls.lock().unwrap().is_empty());
        assert_eq!(run.text, "Odpowiedź bez narzędzi.");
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
            Limits { steps: MAX_AGENT_STEPS, context: None, keep_reasoning: false },
            |_, specs: Vec<ToolSpec>| {
                offered.lock().unwrap().push(specs.len());
                let next = script.lock().unwrap().pop_front().unwrap();
                async move { Ok(next) }
            },
            |_, _| async { Approval::Allow },
            Vec::new,
            |_| {},
        )
        .await;
        assert_eq!(offered.into_inner().unwrap(), vec![1, 2, 2]);
        assert_eq!(tools.calls.lock().unwrap().len(), 2, "the new tool ran");
        assert!(run.transcript[3].outcome.as_ref().unwrap().ok);
    }
}
