//! Chat commands: plain streaming (`chat_stream`) and the agent tool loop (`chat_agent`).
//! Results reach the UI as events (`ipc::events`), not as command return values.

use crate::agent::{AgentRound, LocalTools};
use crate::client::{ChatCompletionRequest, ChatMessage};
use crate::config::AppSettings;
use crate::db::Message;
use crate::ipc::{events, ChatRequest, StreamChunkPayload, StreamDonePayload, StreamErrorPayload};
use crate::{sse, AppState};
use tauri::{AppHandle, Emitter, Manager};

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
    Ok((st.settings.get(), history_for(&stored, mode)))
}

fn emit_error(app: &AppHandle, session_id: String, message: String) {
    let _ = app.emit(events::CHAT_ERROR, StreamErrorPayload { session_id, message });
}

fn emit_done(app: &AppHandle, session_id: String, full_text: String) {
    let _ = app.emit(events::CHAT_DONE, StreamDonePayload { session_id, full_text });
}

async fn stream_task(
    app: &AppHandle,
    session_id: &str,
    settings: &AppSettings,
    request: ChatCompletionRequest,
) -> Result<String, String> {
    let res = app
        .state::<AppState>()
        .client
        .start_chat_stream(settings, request)
        .await
        .map_err(|e| e.to_string())?;

    let mut stream = res.bytes_stream();
    let mut parser = sse::SseParser::new();
    let mut full = String::new();
    use futures_util::StreamExt;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;
        for ev in parser.feed(&chunk) {
            if ev.data.is_empty() || sse::is_done(&ev.data) {
                continue;
            }
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&ev.data) else {
                continue;
            };
            if let Some(c) = v["choices"][0]["delta"]["content"].as_str() {
                full.push_str(c);
                let _ = app.emit(
                    events::CHAT_DELTA,
                    StreamChunkPayload {
                        session_id: session_id.to_string(),
                        delta: c.to_string(),
                    },
                );
            }
        }
    }
    Ok(full)
}

/// Plain streaming chat: emits `chat/delta`, `chat/done`, `chat/error`.
#[tauri::command]
pub async fn chat_stream(app: AppHandle, req: ChatRequest) -> Result<(), String> {
    let (settings, history) = record_user_turn(&app, &req, HistoryMode::Plain)?;
    let request = ChatCompletionRequest {
        model: req.model,
        messages: history,
        stream: true,
        temperature: settings.temperature,
        top_p: settings.top_p,
        tools: None,
        tool_choice: None,
    };
    let session_id = req.session_id;

    match stream_task(&app, &session_id, &settings, request).await {
        Ok(full_text) => {
            app.state::<AppState>()
                .db
                .add_message(&session_id, "assistant", &full_text, None, None, None, false)
                .map_err(|_| "failed to persist assistant message".to_string())?;
            emit_done(&app, session_id, full_text);
        }
        Err(message) => emit_error(&app, session_id, message),
    }
    Ok(())
}

/// Agent mode tool loop (non-streamed final text, emits `chat/done` / `chat/error`).
#[tauri::command]
pub async fn chat_agent(app: AppHandle, req: ChatRequest) -> Result<(), String> {
    let (settings, history) = record_user_turn(&app, &req, HistoryMode::Agent)?;

    let result = app
        .state::<AppState>()
        .agent
        .run(&settings, &history, &req.model, &LocalTools)
        .await;
    let round = match result {
        Ok(r) => r,
        Err(e) => {
            emit_error(&app, req.session_id, e.to_string());
            return Ok(());
        }
    };

    let st = app.state::<AppState>();
    let mut first_err: Option<String> = None;
    for r in agent_rows(&round) {
        if let Err(e) = st.db.add_message(
            &req.session_id,
            &r.role,
            &r.content,
            r.tool_calls.as_deref(),
            r.tool_call_id.as_deref(),
            r.tool_name.as_deref(),
            r.is_error,
        ) {
            first_err.get_or_insert(e.0);
        }
    }
    if let Some(e) = first_err {
        return Err(e);
    }

    emit_done(&app, req.session_id, round.text);
    Ok(())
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
