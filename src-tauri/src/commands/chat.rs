//! Chat commands: plain streaming (`chat_stream`) and the agent tool loop (`chat_agent`).
//! Results reach the UI as events (`ipc::events`), not as command return values.

use crate::agent::{run_agent, AgentEvent, AgentRun, Approval, MAX_AGENT_STEPS};
use crate::mcp_client::AgentTools;
use crate::approval::{self, Decision};
use crate::cancel::CancelToken;
use crate::client::{max_tokens_limit, ChatCompletionRequest, ChatMessage, ToolSpec};
use crate::config::AppSettings;
use crate::db::Message;
use crate::ipc::{
    events, AgentNoticePayload, AgentToolPayload, ChatRequest, StreamChunkPayload, ToolDecision, StreamDonePayload, StreamErrorPayload,
    StreamReasoningPayload,
};
use crate::reasoning::Piece;
use crate::stream::{consume_stream, Reply, StreamOutcome, ToolCall};
use crate::AppState;
use tauri::{AppHandle, Emitter, Manager, State};

/// Which stored rows the model gets to see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryMode {
    /// User/assistant text only.
    Plain,
    /// Also tool results and the assistant's `tool_calls`.
    Agent,
}

/// Converts stored messages into the conversation sent to the model.
pub fn history_for(messages: &[Message], mode: HistoryMode) -> Vec<ChatMessage> {
    messages
        .iter()
        .filter(|m| match mode {
            HistoryMode::Plain => matches!(m.role.as_str(), "user" | "assistant"),
            HistoryMode::Agent => matches!(m.role.as_str(), "user" | "assistant" | "tool"),
        })
        .map(|m| match mode {
            HistoryMode::Plain => ChatMessage {
                role: m.role.clone(),
                content: Some(m.content.clone()),
                name: None,
                tool_calls: None,
                tool_call_id: None,
            },
            HistoryMode::Agent => ChatMessage {
                role: m.role.clone(),
                content: Some(m.content.clone()),
                name: m.tool_name.clone(),
                tool_calls: m
                    .tool_calls
                    .as_deref()
                    .and_then(|s| serde_json::from_str(s).ok()),
                tool_call_id: m.tool_call_id.clone(),
            },
        })
        .collect()
}

/// Puts the user's system prompt (if any) in front of the conversation.
pub fn with_system_prompt(system_prompt: &str, history: Vec<ChatMessage>) -> Vec<ChatMessage> {
    let prompt = system_prompt.trim();
    if prompt.is_empty() {
        return history;
    }
    let mut out = Vec::with_capacity(history.len() + 1);
    out.push(ChatMessage {
        role: "system".into(),
        content: Some(prompt.to_string()),
        name: None,
        tool_calls: None,
        tool_call_id: None,
    });
    out.extend(history);
    out
}

/// One row to persist after an agent run.
#[derive(Debug, Clone, PartialEq)]
pub struct PersistRow {
    pub role: String,
    pub content: String,
    pub tool_calls: Option<String>,
    pub tool_call_id: Option<String>,
    pub tool_name: Option<String>,
    pub is_error: bool,
    pub reasoning: String,
    pub reasoning_ms: Option<i64>,
    pub cancelled: bool,
}

/// Every message of the run in order: assistant turns (with their `tool_calls`,
/// so stored history stays valid for the next request), tool results, the answer.
/// A turn stopped before anything arrived is dropped; a partial one is flagged.
pub fn transcript_rows(run: &AgentRun) -> Vec<PersistRow> {
    let last = run.transcript.len().saturating_sub(1);
    run.transcript
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            let m = &e.message;
            m.role != "assistant"
                || m.content.as_deref().is_some_and(|c| !c.is_empty())
                || m.tool_calls.is_some()
                || !e.reasoning.is_empty()
        })
        .map(|(i, e)| PersistRow {
            role: e.message.role.clone(),
            content: e.message.content.clone().unwrap_or_default(),
            tool_calls: e
                .message
                .tool_calls
                .as_ref()
                .map(|v| serde_json::to_string(v).unwrap_or_default()),
            tool_call_id: e.message.tool_call_id.clone(),
            tool_name: e.message.name.clone(),
            is_error: e.outcome.as_ref().is_some_and(|o| !o.ok),
            reasoning: e.reasoning.clone(),
            reasoning_ms: e.reasoning_ms,
            cancelled: run.cancelled && i == last,
        })
        .collect()
}

/// Stores the user's turn and returns the session's history for the model.
fn record_user_turn(app: &AppHandle, req: &ChatRequest, mode: HistoryMode) -> Result<(AppSettings, Vec<ChatMessage>), String> {
    let st = app.state::<AppState>();
    st.db
        .add_message(&req.session_id, "user", &req.message, None, None, None, false)
        .map_err(|e| e.0)?;
    let stored = st.db.messages_of(&req.session_id).map_err(|e| e.0)?;
    let settings = st.settings.get();
    let history = with_system_prompt(&settings.system_prompt, history_for(&stored, mode));
    Ok((settings, history))
}

fn emit_error(app: &AppHandle, session_id: String, message: String) {
    let _ = app.emit(events::CHAT_ERROR, StreamErrorPayload { session_id, message });
}

fn emit_done(app: &AppHandle, session_id: String, reply: Reply, cancelled: bool) {
    let reasoning = (!reply.reasoning.is_empty()).then_some(reply.reasoning);
    let _ = app.emit(
        events::CHAT_DONE,
        StreamDonePayload {
            session_id,
            full_text: reply.content,
            cancelled,
            reasoning,
            reasoning_ms: reply.reasoning_ms,
        },
    );
}

async fn run_stream(
    app: &AppHandle,
    session_id: &str,
    settings: &AppSettings,
    request: ChatCompletionRequest,
    cancel: &CancelToken,
) -> Result<StreamOutcome, String> {
    let client = app.state::<AppState>().client.clone();
    // With a long context the first byte can take minutes - make that cancellable too.
    let res = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Ok(StreamOutcome::Cancelled(Reply::default())),
        res = client.start_chat_stream(settings, request) => res.map_err(|e| e.to_string())?,
    };
    consume_stream(res.bytes_stream(), cancel, |piece| {
        let session_id = session_id.to_string();
        let _ = match piece {
            Piece::Content(delta) => app.emit(
                events::CHAT_DELTA,
                StreamChunkPayload { session_id, delta: delta.clone() },
            ),
            Piece::Reasoning(delta) => app.emit(
                events::CHAT_REASONING,
                StreamReasoningPayload { session_id, delta: delta.clone() },
            ),
        };
    })
    .await
}

/// Stores an assistant reply (and its reasoning, if any); returns the row id.
fn store_reply(db: &crate::db::Db, session_id: &str, reply: &Reply, model: &str) -> Result<i64, String> {
    let stored = db
        .add_message(session_id, "assistant", &reply.content, None, None, None, false)
        .map_err(|e| e.0)?;
    db.set_model(stored.id, model).map_err(|e| e.0)?;
    if !reply.reasoning.is_empty() {
        db.set_reasoning(stored.id, &reply.reasoning, reply.reasoning_ms)
            .map_err(|e| e.0)?;
    }
    Ok(stored.id)
}

/// Plain streaming chat: emits `chat/delta`, `chat/done`, `chat/error`.
/// A stopped reply is kept (flagged `cancelled`) when any text arrived.
#[tauri::command]
pub async fn chat_stream(app: AppHandle, req: ChatRequest) -> Result<(), String> {
    let (settings, history) = record_user_turn(&app, &req, HistoryMode::Plain)?;
    let model = req.model.clone();
    let request = ChatCompletionRequest {
        model: req.model,
        messages: history,
        stream: true,
        temperature: settings.temperature,
        top_p: settings.top_p,
        max_tokens: max_tokens_limit(settings.max_tokens),
        tools: None,
        tool_choice: None,
    };
    let session_id = req.session_id;

    let token = app.state::<AppState>().cancels.begin(&session_id);
    let outcome = run_stream(&app, &session_id, &settings, request, &token).await;
    app.state::<AppState>().cancels.finish(&session_id, &token);

    let st = app.state::<AppState>();
    match outcome {
        Ok(StreamOutcome::Completed(reply)) => {
            store_reply(&st.db, &session_id, &reply, &model)
                .map_err(|e| format!("failed to persist assistant message: {e}"))?;
            emit_done(&app, session_id, reply, false);
        }
        Ok(StreamOutcome::Cancelled(partial)) => {
            if !partial.content.is_empty() || !partial.reasoning.is_empty() {
                let id = store_reply(&st.db, &session_id, &partial, &model)?;
                st.db.mark_cancelled(id).map_err(|e| e.0)?;
            }
            emit_done(&app, session_id, partial, true);
        }
        Err(message) => emit_error(&app, session_id, message),
    }
    Ok(())
}

/// Agent mode: every model call is streamed (`chat/delta`, `chat/reasoning`),
/// tool calls are reported as `agent/tool`, the run ends with `chat/done`.
/// The whole exchange is stored, so the history stays valid for the next request.
#[tauri::command]
pub async fn chat_agent(app: AppHandle, req: ChatRequest) -> Result<(), String> {
    let (settings, history) = record_user_turn(&app, &req, HistoryMode::Agent)?;
    let session_id = req.session_id.clone();
    let token = app.state::<AppState>().cancels.begin(&session_id);

    // MCP servers start on first use and stay up between messages.
    let (routes, problems) = app.state::<AppState>().mcp.tools(&settings.mcp_servers).await;
    for message in problems {
        let _ = app.emit(
            events::AGENT_NOTICE,
            AgentNoticePayload { session_id: session_id.clone(), message: format!("MCP — {message}") },
        );
    }
    let tools = AgentTools::new(routes);

    let turn = |messages: Vec<ChatMessage>, specs: Vec<ToolSpec>| {
        let (app, token, settings, session_id) =
            (app.clone(), token.clone(), settings.clone(), session_id.clone());
        let request = ChatCompletionRequest {
            model: req.model.clone(),
            messages,
            stream: true,
            temperature: settings.temperature,
            top_p: settings.top_p,
            max_tokens: max_tokens_limit(settings.max_tokens),
            tools: (!specs.is_empty()).then_some(specs),
            tool_choice: None,
        };
        async move { run_stream(&app, &session_id, &settings, request, &token).await }
    };
    let approve = |step: u32, call: ToolCall| {
        let (app, token, session_id) = (app.clone(), token.clone(), session_id.clone());
        let allowed_dirs = settings.allowed_dirs.clone();
        async move {
            let reason = match approval::decide(&call, &allowed_dirs) {
                Decision::Auto => return Approval::Allow,
                Decision::Ask(reason) => reason,
            };
            let st = app.state::<AppState>();
            if st.approvals.is_granted(&session_id, &call.name) {
                return Approval::Allow;
            }
            let answer = st.approvals.wait_for(&session_id, &call.id);
            let _ = app.emit(
                events::AGENT_TOOL,
                tool_payload(&session_id, step, &call, "pending", Some(reason), None, None),
            );
            let decision = tokio::select! {
                biased;
                _ = token.cancelled() => None,
                d = answer => d.ok(),
            };
            st.approvals.forget(&session_id, &call.id);
            match decision {
                None => Approval::Cancelled,
                Some(ToolDecision::Deny) => Approval::Deny,
                Some(ToolDecision::Allow) => Approval::Allow,
                Some(ToolDecision::AllowSession) => {
                    st.approvals.grant(&session_id, &call.name);
                    Approval::Allow
                }
            }
        }
    };
    let on_event = |event: AgentEvent| {
        let payload = match event {
            AgentEvent::ToolStarted { step, call } => {
                tool_payload(&session_id, step, &call, "running", None, None, None)
            }
            AgentEvent::ToolFinished { step, call, outcome, duration_ms } => tool_payload(
                &session_id,
                step,
                &call,
                if outcome.ok { "done" } else { "error" },
                None,
                Some(outcome.message),
                Some(duration_ms),
            ),
        };
        let _ = app.emit(events::AGENT_TOOL, payload);
    };

    let result = run_agent(&history, &tools, turn, approve, on_event).await;
    app.state::<AppState>().cancels.finish(&session_id, &token);

    let run = match result {
        Ok(run) => run,
        Err(message) => {
            emit_error(&app, session_id, message);
            return Ok(());
        }
    };

    let db = &app.state::<AppState>().db;
    for row in transcript_rows(&run) {
        let stored = db
            .add_message(
                &session_id,
                &row.role,
                &row.content,
                row.tool_calls.as_deref(),
                row.tool_call_id.as_deref(),
                row.tool_name.as_deref(),
                row.is_error,
            )
            .map_err(|e| e.0)?;
        if row.role == "assistant" {
            db.set_model(stored.id, &req.model).map_err(|e| e.0)?;
        }
        if !row.reasoning.is_empty() {
            db.set_reasoning(stored.id, &row.reasoning, row.reasoning_ms).map_err(|e| e.0)?;
        }
        if row.cancelled {
            db.mark_cancelled(stored.id).map_err(|e| e.0)?;
        }
    }

    let reply = Reply { content: run.text, ..Default::default() };
    emit_done(&app, session_id, reply, run.cancelled);
    Ok(())
}

fn tool_payload(
    session_id: &str,
    step: u32,
    call: &ToolCall,
    status: &str,
    reason: Option<String>,
    output: Option<String>,
    duration_ms: Option<i64>,
) -> AgentToolPayload {
    AgentToolPayload {
        session_id: session_id.to_string(),
        call_id: call.id.clone(),
        name: call.name.clone(),
        arguments: call.arguments.clone(),
        status: status.into(),
        reason,
        output,
        duration_ms,
        step,
        max_steps: MAX_AGENT_STEPS,
    }
}

/// The user's answer to a tool call shown as "Czeka na zgodę".
/// Returns `false` when the call is no longer waiting.
#[tauri::command]
pub fn resolve_tool_call(
    state: State<'_, AppState>,
    session_id: String,
    call_id: String,
    decision: ToolDecision,
) -> bool {
    state.approvals.resolve(&session_id, &call_id, decision)
}

/// Stops the reply running for `session_id` ("Zatrzymaj" / Esc).
/// Returns `false` when nothing was running.
#[tauri::command]
pub fn cancel_chat(state: State<'_, AppState>, session_id: String) -> bool {
    state.cancels.cancel(&session_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::TranscriptEntry;
    use crate::tools::ToolOutcome;

    fn stored(role: &str, content: &str) -> Message {
        Message {
            id: 0,
            role: role.into(),
            content: content.into(),
            tool_calls: None,
            tool_call_id: None,
            tool_name: None,
            is_error: 0,
            timestamp: 0,
            cancelled: false,
            reasoning: None,
            reasoning_ms: None,
            model: None,
        }
    }

    fn sample() -> Vec<Message> {
        let mut asst = stored("assistant", "");
        asst.tool_calls = Some(r#"[{"id":"c1","type":"function"}]"#.into());
        let mut tool = stored("tool", "wynik");
        tool.tool_call_id = Some("c1".into());
        tool.tool_name = Some("read_file".into());
        vec![stored("system", "ignored"), stored("user", "hej"), asst, tool]
    }

    #[test]
    fn plain_history_keeps_only_text_turns_without_tool_fields() {
        let h = history_for(&sample(), HistoryMode::Plain);
        let roles: Vec<_> = h.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(roles, ["user", "assistant"]);
        assert!(h.iter().all(|m| m.tool_calls.is_none() && m.name.is_none()));
    }

    #[test]
    fn agent_history_includes_tool_results_and_parsed_tool_calls() {
        let h = history_for(&sample(), HistoryMode::Agent);
        let roles: Vec<_> = h.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(roles, ["user", "assistant", "tool"]);
        assert_eq!(h[1].tool_calls.as_ref().unwrap()[0]["id"], "c1");
        assert_eq!(h[2].tool_call_id.as_deref(), Some("c1"));
        assert_eq!(h[2].name.as_deref(), Some("read_file"));
    }

    #[test]
    fn agent_history_drops_unparseable_tool_calls() {
        let mut m = stored("assistant", "x");
        m.tool_calls = Some("not json".into());
        assert!(history_for(&[m], HistoryMode::Agent)[0].tool_calls.is_none());
    }

    #[test]
    fn system_prompt_is_prepended_only_when_set() {
        let history = vec![ChatMessage::user("hej")];
        let with = with_system_prompt("  Bądź zwięzły. ", history.clone());
        assert_eq!(with.len(), 2);
        assert_eq!(with[0].role, "system");
        assert_eq!(with[0].content.as_deref(), Some("Bądź zwięzły."));
        assert_eq!(with[1].role, "user");
        assert_eq!(with_system_prompt("   ", history).len(), 1);
    }

    #[test]
    fn max_tokens_zero_means_no_limit() {
        assert_eq!(max_tokens_limit(0), None);
        assert_eq!(max_tokens_limit(512), Some(512));
    }

    fn entry(message: ChatMessage, outcome: Option<ToolOutcome>, reasoning: &str) -> TranscriptEntry {
        TranscriptEntry { message, outcome, reasoning: reasoning.into(), reasoning_ms: None }
    }

    fn assistant(content: Option<&str>, tool_calls: Option<serde_json::Value>) -> ChatMessage {
        ChatMessage {
            role: "assistant".into(),
            content: content.map(str::to_string),
            name: None,
            tool_calls,
            tool_call_id: None,
        }
    }

    fn tool(id: &str, out: &str) -> ChatMessage {
        ChatMessage {
            role: "tool".into(),
            content: Some(out.into()),
            name: Some("read_file".into()),
            tool_calls: None,
            tool_call_id: Some(id.into()),
        }
    }

    #[test]
    fn transcript_rows_keep_the_whole_exchange_in_order() {
        let run = AgentRun {
            transcript: vec![
                entry(assistant(None, Some(serde_json::json!([{"id": "a"}, {"id": "b"}]))), None, "myślę"),
                entry(tool("a", "ok"), Some(ToolOutcome::ok("ok")), ""),
                entry(tool("b", "nie ma pliku"), Some(ToolOutcome::err("nie ma pliku")), ""),
                entry(assistant(Some("Gotowe"), None), None, ""),
            ],
            text: "Gotowe".into(),
            cancelled: false,
        };
        let rows = transcript_rows(&run);
        let roles: Vec<_> = rows.iter().map(|r| r.role.as_str()).collect();
        assert_eq!(roles, ["assistant", "tool", "tool", "assistant"]);
        assert_eq!(rows[0].tool_calls.as_deref(), Some(r#"[{"id":"a"},{"id":"b"}]"#));
        assert_eq!(rows[0].reasoning, "myślę");
        assert_eq!(rows[1].tool_call_id.as_deref(), Some("a"));
        assert_eq!(rows[1].tool_name.as_deref(), Some("read_file"));
        assert!(!rows[1].is_error);
        assert!(rows[2].is_error);
        assert_eq!(rows[3].content, "Gotowe");
        assert!(rows.iter().all(|r| !r.cancelled));
    }

    #[test]
    fn stopped_runs_drop_an_empty_turn_and_flag_a_partial_one() {
        let empty = AgentRun {
            transcript: vec![entry(assistant(Some(""), None), None, "")],
            text: String::new(),
            cancelled: true,
        };
        assert!(transcript_rows(&empty).is_empty());

        let partial = AgentRun {
            transcript: vec![entry(assistant(Some("Zaczynam"), None), None, "")],
            text: "Zaczynam".into(),
            cancelled: true,
        };
        let rows = transcript_rows(&partial);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].cancelled);
    }
}
