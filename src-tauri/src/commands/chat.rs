//! Chat commands: plain streaming (`chat_stream`) and the agent tool loop (`chat_agent`).
//! Results reach the UI as events (`ipc::events`), not as command return values.

use crate::agent::{AgentRound, LocalTools};
use crate::cancel::CancelToken;
use crate::client::{max_tokens_limit, ChatCompletionRequest, ChatMessage};
use crate::config::AppSettings;
use crate::db::Message;
use crate::ipc::{
    events, ChatRequest, StreamChunkPayload, StreamDonePayload, StreamErrorPayload,
    StreamReasoningPayload,
};
use crate::reasoning::{Piece, ThinkSplitter};
use std::time::Instant;
use crate::{sse, AppState};
use futures_util::{Stream, StreamExt};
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
}

/// The final assistant message (with its `tool_calls` JSON, if any), then
/// each tool result, in the order they happened.
pub fn agent_rows(round: &AgentRound) -> Vec<PersistRow> {
    let mut rows = vec![PersistRow {
        role: "assistant".into(),
        content: round.assistant_message.content.clone().unwrap_or_default(),
        tool_calls: round
            .assistant_message
            .tool_calls
            .as_ref()
            .map(|v| serde_json::to_string(v).unwrap_or_default()),
        tool_call_id: None,
        tool_name: None,
        is_error: false,
    }];
    rows.extend(round.tool_messages.iter().map(|(m, outcome)| PersistRow {
        role: m.role.clone(),
        content: m.content.clone().unwrap_or_default(),
        tool_calls: None,
        tool_call_id: m.tool_call_id.clone(),
        tool_name: m.name.clone(),
        is_error: !outcome.ok,
    }));
    rows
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

/// A reply as received: the answer and, separately, the model's reasoning.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Reply {
    pub content: String,
    pub reasoning: String,
    /// From the first reasoning fragment to the first answer fragment.
    pub reasoning_ms: Option<i64>,
}

/// How a streamed reply ended.
#[derive(Debug, PartialEq, Eq)]
pub enum StreamOutcome {
    Completed(Reply),
    /// Stopped by the user; carries what was received so far.
    Cancelled(Reply),
}

/// Accumulates pieces into a [`Reply`] and times the reasoning phase.
#[derive(Default)]
struct ReplyBuilder {
    reply: Reply,
    reasoning_started: Option<Instant>,
}

impl ReplyBuilder {
    fn push(&mut self, piece: &Piece) {
        match piece {
            Piece::Reasoning(r) => {
                self.reasoning_started.get_or_insert_with(Instant::now);
                self.reply.reasoning.push_str(r);
            }
            Piece::Content(c) => {
                self.stop_reasoning_clock();
                self.reply.content.push_str(c);
            }
        }
    }

    fn stop_reasoning_clock(&mut self) {
        if let (Some(start), None) = (self.reasoning_started, self.reply.reasoning_ms) {
            self.reply.reasoning_ms = Some(start.elapsed().as_millis() as i64);
        }
    }

    fn finish(mut self) -> Reply {
        self.stop_reasoning_clock();
        self.reply.reasoning = self.reply.reasoning.trim().to_string();
        self.reply
    }
}

/// Reads an SSE body of `/chat/completions`, calling `on_piece` for every
/// answer or reasoning fragment, until the stream ends or `cancel` is tripped.
pub async fn consume_stream<S, B, E>(
    stream: S,
    cancel: &CancelToken,
    mut on_piece: impl FnMut(&Piece),
) -> Result<StreamOutcome, String>
where
    S: Stream<Item = Result<B, E>>,
    B: AsRef<[u8]>,
    E: std::fmt::Display,
{
    let mut stream = std::pin::pin!(stream);
    let mut parser = sse::SseParser::new();
    let mut splitter = ThinkSplitter::default();
    let mut builder = ReplyBuilder::default();
    let mut emit = |piece: Piece, builder: &mut ReplyBuilder| {
        builder.push(&piece);
        on_piece(&piece);
    };
    let cancelled = loop {
        let chunk = tokio::select! {
            biased;
            _ = cancel.cancelled() => break true,
            next = stream.next() => match next {
                Some(chunk) => chunk.map_err(|e| e.to_string())?,
                None => break false,
            },
        };
        for ev in parser.feed(chunk.as_ref()) {
            if ev.data.is_empty() || sse::is_done(&ev.data) {
                continue;
            }
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&ev.data) else {
                continue;
            };
            let delta = &v["choices"][0]["delta"];
            let reasoning = delta["reasoning_content"].as_str().or(delta["reasoning"].as_str());
            if let Some(r) = reasoning.filter(|r| !r.is_empty()) {
                emit(Piece::Reasoning(r.to_string()), &mut builder);
            }
            if let Some(c) = delta["content"].as_str() {
                for piece in splitter.feed(c) {
                    emit(piece, &mut builder);
                }
            }
        }
    };
    for piece in splitter.finish() {
        emit(piece, &mut builder);
    }
    let reply = builder.finish();
    Ok(if cancelled {
        StreamOutcome::Cancelled(reply)
    } else {
        StreamOutcome::Completed(reply)
    })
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
fn store_reply(db: &crate::db::Db, session_id: &str, reply: &Reply) -> Result<i64, String> {
    let stored = db
        .add_message(session_id, "assistant", &reply.content, None, None, None, false)
        .map_err(|e| e.0)?;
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
            store_reply(&st.db, &session_id, &reply)
                .map_err(|e| format!("failed to persist assistant message: {e}"))?;
            emit_done(&app, session_id, reply, false);
        }
        Ok(StreamOutcome::Cancelled(partial)) => {
            if !partial.content.is_empty() || !partial.reasoning.is_empty() {
                let id = store_reply(&st.db, &session_id, &partial)?;
                st.db.mark_cancelled(id).map_err(|e| e.0)?;
            }
            emit_done(&app, session_id, partial, true);
        }
        Err(message) => emit_error(&app, session_id, message),
    }
    Ok(())
}

/// Agent mode tool loop (non-streamed final text, emits `chat/done` / `chat/error`).
/// Stopping drops the run; nothing from the unfinished round is stored.
#[tauri::command]
pub async fn chat_agent(app: AppHandle, req: ChatRequest) -> Result<(), String> {
    let (settings, history) = record_user_turn(&app, &req, HistoryMode::Agent)?;

    let agent = app.state::<AppState>().agent.clone();
    let token = app.state::<AppState>().cancels.begin(&req.session_id);
    let result = tokio::select! {
        biased;
        _ = token.cancelled() => None,
        r = agent.run(&settings, &history, &req.model, &LocalTools) => Some(r),
    };
    app.state::<AppState>().cancels.finish(&req.session_id, &token);

    let round = match result {
        None => {
            emit_done(&app, req.session_id, Reply::default(), true);
            return Ok(());
        }
        Some(Err(e)) => {
            emit_error(&app, req.session_id, e.to_string());
            return Ok(());
        }
        Some(Ok(r)) => r,
    };

    let st = app.state::<AppState>();
    let mut first_err: Option<String> = None;
    let mut assistant_id: Option<i64> = None;
    for r in agent_rows(&round) {
        match st.db.add_message(
            &req.session_id,
            &r.role,
            &r.content,
            r.tool_calls.as_deref(),
            r.tool_call_id.as_deref(),
            r.tool_name.as_deref(),
            r.is_error,
        ) {
            Ok(m) if r.role == "assistant" => {
                assistant_id.get_or_insert(m.id);
            }
            Ok(_) => {}
            Err(e) => {
                first_err.get_or_insert(e.0);
            }
        }
    }
    if let (Some(id), false) = (assistant_id, round.reasoning.is_empty()) {
        if let Err(e) = st.db.set_reasoning(id, &round.reasoning, None) {
            first_err.get_or_insert(e.0);
        }
    }
    if let Some(e) = first_err {
        return Err(e);
    }

    let reply = Reply {
        content: round.text,
        reasoning: round.reasoning,
        reasoning_ms: None,
    };
    emit_done(&app, req.session_id, reply, false);
    Ok(())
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

    fn sse_chunk(text: &str) -> Result<Vec<u8>, String> {
        Ok(format!(
            "data: {}\n\n",
            serde_json::json!({"choices": [{"delta": {"content": text}}]})
        )
        .into_bytes())
    }

    #[tokio::test]
    async fn consume_stream_collects_all_deltas_until_done() {
        use futures_util::stream;
        let chunks = vec![
            sse_chunk("Ala "),
            sse_chunk("ma kota"),
            Ok(b"data: [DONE]\n\n".to_vec()),
        ];
        let mut seen = Vec::new();
        let out = consume_stream(stream::iter(chunks), &CancelToken::new(), |p| {
            seen.push(p.clone())
        })
        .await
        .unwrap();
        let StreamOutcome::Completed(reply) = out else { panic!("expected completion") };
        assert_eq!(reply.content, "Ala ma kota");
        assert_eq!(reply.reasoning, "");
        assert_eq!(reply.reasoning_ms, None);
        assert_eq!(seen, [Piece::Content("Ala ".into()), Piece::Content("ma kota".into())]);
    }

    #[tokio::test]
    async fn consume_stream_stops_on_cancel_and_keeps_partial_text() {
        use futures_util::{stream, StreamExt};
        // After the first chunk the server would hang forever; only cancel ends it.
        let s = stream::iter(vec![sse_chunk("Częściowa")]).chain(stream::pending());
        let token = CancelToken::new();
        let t = token.clone();
        let out = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            consume_stream(s, &token, move |_| t.cancel()),
        )
        .await
        .expect("cancel must interrupt a hanging stream")
        .unwrap();
        let StreamOutcome::Cancelled(reply) = out else { panic!("expected cancel") };
        assert_eq!(reply.content, "Częściowa");
    }

    fn sse_reasoning(text: &str) -> Result<Vec<u8>, String> {
        Ok(format!(
            "data: {}\n\n",
            serde_json::json!({"choices": [{"delta": {"reasoning_content": text}}]})
        )
        .into_bytes())
    }

    #[tokio::test]
    async fn consume_stream_separates_reasoning_field_and_think_tags() {
        use futures_util::stream;
        let chunks = vec![
            sse_reasoning("Sprawdzam "),
            sse_reasoning("plan."),
            sse_chunk("<think>i jeszcze</think>\n\n"),
            sse_chunk("Odpowiedź"),
        ];
        let mut seen = Vec::new();
        let out = consume_stream(stream::iter(chunks), &CancelToken::new(), |p| seen.push(p.clone()))
            .await
            .unwrap();
        let StreamOutcome::Completed(reply) = out else { panic!("expected completion") };
        assert_eq!(reply.content, "Odpowiedź");
        assert_eq!(reply.reasoning, "Sprawdzam plan.i jeszcze");
        assert!(reply.reasoning_ms.is_some());
        assert!(seen.contains(&Piece::Reasoning("Sprawdzam ".into())));
        assert_eq!(seen.last(), Some(&Piece::Content("Odpowiedź".into())));
    }

    #[tokio::test]
    async fn consume_stream_reports_transport_errors() {
        use futures_util::stream;
        let chunks = vec![sse_chunk("x"), Err("połączenie zerwane".to_string())];
        let err = consume_stream(stream::iter(chunks), &CancelToken::new(), |_| {})
            .await
            .unwrap_err();
        assert!(err.contains("zerwane"));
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

    #[test]
    fn agent_rows_persist_assistant_first_then_tools_in_order() {
        let tool_msg = |id: &str| ChatMessage {
            role: "tool".into(),
            content: Some(format!("out-{id}")),
            name: Some("read_file".into()),
            tool_calls: None,
            tool_call_id: Some(id.into()),
        };
        let round = AgentRound {
            text: "gotowe".into(),
            reasoning: String::new(),
            assistant_message: ChatMessage {
                role: "assistant".into(),
                content: Some("gotowe".into()),
                name: None,
                tool_calls: Some(serde_json::json!([{"id": "a"}])),
                tool_call_id: None,
            },
            tool_messages: vec![
                (tool_msg("a"), ToolOutcome::ok("ok")),
                (tool_msg("b"), ToolOutcome::err("nie ma pliku")),
            ],
        };
        let rows = agent_rows(&round);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].role, "assistant");
        assert_eq!(rows[0].tool_calls.as_deref(), Some(r#"[{"id":"a"}]"#));
        assert_eq!(rows[1].tool_call_id.as_deref(), Some("a"));
        assert!(!rows[1].is_error);
        assert!(rows[2].is_error);
    }
}
