//! lLLM — Tauri backend.
//!
//! Chat with local OpenAI-compatible endpoints (TabbyAPI, llama.cpp, vllm),
//! SQLite session history, local tool execution for agent mode.

mod agent;
mod client;
mod config;
mod db;
mod mcp;
mod sse;
mod tools;

#[allow(dead_code)]
pub use agent::{Agent, LocalTools, ToolExecutor};
#[allow(dead_code)]
pub use client::OpenAiClient;
pub use config::{install_dir, ConfigStore, McpServer, McpServerInput};
pub use db::Db;

use client::{ChatCompletionRequest, ChatMessage};
use config::AppSettings;
use db::{Message, Session};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};

pub struct AppState {
    pub settings: ConfigStore,
    pub db: Db,
    pub client: Arc<OpenAiClient>,
    pub agent: Arc<Agent>,
}

// ---------------------------------------------------------------------------
// Payloads passed between the UI (TS) and the backend (Rust)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamChunkPayload {
    pub session_id: String,
    pub delta: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamDonePayload {
    pub session_id: String,
    pub full_text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamErrorPayload {
    pub session_id: String,
    pub message: String,
}

/// Result of an MCP server probe (single-word fields: casing is identical on both sides).
#[derive(Debug, Clone, Serialize)]
pub struct ProbeStatus {
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct SettingsPatch {
    pub api_base: Option<String>,
    pub api_key: Option<String>,
    pub model: Option<String>,
    pub temperature: Option<f32>,
    pub top_p: Option<f32>,
    pub stream: Option<bool>,
    pub agent_enabled: Option<bool>,
    pub theme: Option<String>,
}

/// What the "save settings" button sends. Values absent stay unchanged.
#[tauri::command]
fn set_config(patch: SettingsPatch, state: State<'_, AppState>) -> Result<AppSettings, String> {
    state.settings.update(|s| {
        if let Some(v) = patch.api_base {
            s.api_base = v;
        }
        if let Some(v) = patch.api_key {
            s.api_key = v;
        }
        if let Some(v) = patch.model {
            s.model = v;
        }
        if let Some(v) = patch.temperature {
            s.temperature = v;
        }
        if let Some(v) = patch.top_p {
            s.top_p = v;
        }
        if let Some(v) = patch.stream {
            s.stream = v;
        }
        if let Some(v) = patch.agent_enabled {
            s.agent_enabled = v;
        }
        if let Some(v) = patch.theme {
            s.theme = v;
        }
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChatRequest {
    pub session_id: String,
    pub message: String,
    pub model: String,
}

// ---------------------------------------------------------------------------
// Commands: settings / models
// ---------------------------------------------------------------------------

#[tauri::command]
fn get_config(state: State<'_, AppState>) -> AppSettings {
    state.settings.get()
}

#[tauri::command]
async fn refresh_models(app: AppHandle) -> Result<Vec<String>, String> {
    let settings = app.state::<AppState>().settings.get();
    let list = app.state::<AppState>().client.list_models(&settings).await.map_err(|e| e.to_string())?;
    let ids: Vec<String> = list.data.into_iter().map(|m| m.id).collect();
    app.state::<AppState>()
        .settings
        .update(|s| s.models = ids.clone())
        .map_err(|e| e.to_string())?;
    Ok(ids)
}

// ---------------------------------------------------------------------------
// Commands: sessions
// ---------------------------------------------------------------------------

#[tauri::command]
fn list_sessions(state: State<'_, AppState>) -> Vec<Session> {
    state.db.list_sessions().unwrap_or_default()
}

#[tauri::command]
fn create_session(state: State<'_, AppState>, title: String) -> Result<Session, String> {
    state.db.create_session(&title).map_err(|e| e.0)
}

#[tauri::command]
fn rename_session(state: State<'_, AppState>, id: String, title: String) -> Result<(), String> {
    state.db.rename_session(&id, &title).map_err(|e| e.0)
}

#[tauri::command]
fn delete_session(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.db.delete_session(&id).map_err(|e| e.0)
}

#[tauri::command]
fn get_messages(state: State<'_, AppState>, session_id: String) -> Vec<Message> {
    state.db.messages_of(&session_id).unwrap_or_default()
}

/// Persist one message (used by the UI for user turns and tool results).
#[tauri::command]
fn add_message(
    state: State<'_, AppState>,
    session_id: String,
    role: String,
    content: String,
    tool_calls: Option<String>,
    tool_call_id: Option<String>,
    tool_name: Option<String>,
    is_error: Option<bool>,
) -> Result<Message, String> {
    state
        .db
        .add_message(
            &session_id,
            &role,
            &content,
            tool_calls.as_deref(),
            tool_call_id.as_deref(),
            tool_name.as_deref(),
            is_error.unwrap_or(false),
        )
        .map_err(|e| e.0)
}

// ---------------------------------------------------------------------------
// Commands: chat
// ---------------------------------------------------------------------------

async fn stream_task(
    app: AppHandle,
    session_id: String,
    settings: AppSettings,
    request: ChatCompletionRequest,
) -> Result<String, String> {
    let st = app.state::<AppState>();
    let res = st
        .client
        .start_chat_stream(&settings, request)
        .await
        .map_err(|e| e.to_string())?;
    drop(st);

    let mut stream = res.bytes_stream();
    let mut parser = sse::SseParser::new();
    let mut full = String::new();
    use futures_util::StreamExt;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;
        for ev in parser.feed(&chunk) {
            if ev.data.is_empty() {
                continue;
            }
            if sse::is_done(&ev.data) {
                continue;
            }
            let v: serde_json::Value = match serde_json::from_str(&ev.data) {
                Ok(v) => v,
                Err(_) => continue,
            };
            if let Some(c) = v["choices"][0]["delta"]["content"].as_str() {
                full.push_str(c);
                let _ = app.emit(
                    "chat/delta",
                    StreamChunkPayload {
                        session_id: session_id.clone(),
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
async fn chat_stream(app: AppHandle, req: ChatRequest) -> Result<(), String> {
    let st = app.state::<AppState>();
    st.db
        .add_message(&req.session_id, "user", &req.message, None, None, None, false)
        .map_err(|e| e.0)?;
    let settings = st.settings.get();
    let history: Vec<ChatMessage> = st.db.messages_of(&req.session_id).map_err(|e| e.0)? .iter()
        .filter(|m| matches!(m.role.as_str(), "user" | "assistant"))
        .map(|m| ChatMessage {
            role: m.role.clone(),
            content: Some(m.content.clone()),
            name: None,
            tool_calls: None,
            tool_call_id: None,
        })
        .collect();
    drop(st);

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

    match stream_task(app.clone(), session_id.clone(), settings, request).await {
        Ok(full_text) => {
            let st = app.state::<AppState>();
            let persist_failed = st
                .db
                .add_message(&session_id, "assistant", &full_text, None, None, None, false)
                .is_err();
            drop(st);
            if persist_failed {
                return Err("failed to persist assistant message".into());
            }
            let _ = app.emit(
                "chat/done",
                StreamDonePayload {
                    session_id,
                    full_text,
                },
            );
            Ok(())
        }
        Err(message) => {
            let _ = app.emit(
                "chat/error",
                StreamErrorPayload {
                    session_id,
                    message,
                },
            );
            Ok(())
        }
    }
}

/// Agent mode tool loop (non-streamed final text, emits `chat/done` / `chat/error`).
#[tauri::command]
async fn chat_agent(app: AppHandle, req: ChatRequest) -> Result<(), String> {
    let st = app.state::<AppState>();
    st.db
        .add_message(&req.session_id, "user", &req.message, None, None, None, false)
        .map_err(|e| e.0)?;
    let settings = st.settings.get();
    let history: Vec<ChatMessage> = st.db.messages_of(&req.session_id).map_err(|e| e.0)? .iter()
        .filter(|m| matches!(m.role.as_str(), "user" | "assistant" | "tool"))
        .map(|m| ChatMessage {
            role: m.role.clone(),
            content: m.content.clone().into(),
            name: m.tool_name.clone(),
            tool_calls: m
                .tool_calls
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok()),
            tool_call_id: m.tool_call_id.clone(),
        })
        .collect();
    drop(st);

    let executor = LocalTools;
    let st = app.state::<AppState>();
    let result = st
        .agent
        .run(&settings, &history, &req.model, &executor)
        .await
        .map_err(|e| e.to_string());
    drop(st);

    let round = match result {
        Ok(r) => r,
        Err(message) => {
            let _ = app.emit(
                "chat/error",
                StreamErrorPayload {
                    session_id: req.session_id,
                    message,
                },
            );
            return Ok(());
        }
    };

    // Persist: the final assistant message (with tool_calls JSON, if any),
    // then each tool result, in the order they happened.
    let rows: Vec<(String, String, Option<String>, Option<String>, Option<String>, bool)> = {
        let mut rows = vec![(
            "assistant".to_string(),
            round
                .assistant_message
                .content
                .clone()
                .unwrap_or_default(),
            round
                .assistant_message
                .tool_calls
                .clone()
                .map(|v| serde_json::to_string(&v).unwrap_or_default()),
            None,
            None,
            false,
        )];
        for (m, outcome) in &round.tool_messages {
            rows.push((
                m.role.clone(),
                m.content.clone().unwrap_or_default(),
                None,
                m.tool_call_id.clone(),
                m.name.clone(),
                !outcome.ok,
            ));
        }
        rows
    };

    let st = app.state::<AppState>();
    let mut first_err: Option<String> = None;
    for (role, content, tc, tci, tn, is_err) in rows {
        if let Err(e) =
            st.db
                .add_message(&req.session_id, &role, &content, tc.as_deref(), tci.as_deref(), tn.as_deref(), is_err)
        {
            if first_err.is_none() {
                first_err = Some(e.0);
            }
        }
    }
    drop(st);
    if let Some(e) = first_err {
        return Err(e);
    }

    let _ = app.emit(
        "chat/done",
        StreamDonePayload {
            session_id: req.session_id,
            full_text: round.text,
        },
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// Commands: MCP servers
// ---------------------------------------------------------------------------

#[tauri::command]
fn list_mcp_servers(state: State<'_, AppState>) -> Vec<McpServer> {
    state.settings.get().mcp_servers
}

#[tauri::command]
fn add_mcp_server(
    state: State<'_, AppState>,
    input: McpServerInput,
) -> Result<McpServer, String> {
    if input.name.trim().is_empty() {
        return Err("Nazwa serwera jest wymagana.".into());
    }
    let server = McpServer::from_input(uuid::Uuid::new_v4().to_string(), &input);
    state
        .settings
        .update(|s| s.mcp_servers.push(server.clone()))?;
    Ok(server)
}

#[tauri::command]
fn update_mcp_server(
    state: State<'_, AppState>,
    id: String,
    input: McpServerInput,
) -> Result<McpServer, String> {
    if input.name.trim().is_empty() {
        return Err("Nazwa serwera jest wymagana.".into());
    }
    let id_exists = state.settings.get().mcp_servers.iter().any(|x| x.id == id);
    if !id_exists {
        return Err(format!("Nie znaleziono serwera: {id}"));
    }
    state.settings.update(|s| {
        if let Some(server) = s.mcp_servers.iter_mut().find(|x| x.id == id) {
            let next = McpServer::from_input(server.id.clone(), &input);
            *server = next;
        }
    })?;
    Ok(state
        .settings
        .get()
        .mcp_servers
        .into_iter()
        .find(|x| x.id == id)
        .ok_or_else(|| format!("Nie znaleziono serwera: {id}"))?)
}

#[tauri::command]
fn delete_mcp_server(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let before = state.settings.get().mcp_servers.len();
    state
        .settings
        .update(|s| s.mcp_servers.retain(|x| x.id != id))?;
    if state.settings.get().mcp_servers.len() == before {
        return Err(format!("Nie znaleziono serwera: {id}"));
    }
    Ok(())
}

/// Probes one server (payload may come from the dialog draft, without a real `id`).
#[tauri::command]
async fn test_mcp_server(input: McpServerInput) -> ProbeStatus {
    let server = McpServer::from_input(String::new(), &input);
    let r = mcp::probe(&server).await;
    ProbeStatus {
        ok: r.ok,
        message: r.message,
    }
}

// ---------------------------------------------------------------------------
// App entry
// ---------------------------------------------------------------------------

pub fn run() {
    let base = install_dir();
    let settings = ConfigStore::new(base.join("config.json"));
    let db = Db::open(&base.join("lLLM.db")).expect("failed to open local database");
    let client = Arc::new(OpenAiClient::new());
    let agent = Arc::new(Agent::new(OpenAiClient::new()));

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(AppState {
            settings,
            db,
            client,
            agent,
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            set_config,
            refresh_models,
            list_sessions,
            create_session,
            rename_session,
            delete_session,
            get_messages,
            add_message,
            chat_stream,
            chat_agent,
            list_mcp_servers,
            add_mcp_server,
            update_mcp_server,
            delete_mcp_server,
            test_mcp_server
        ])
        .run(tauri::generate_context!())
        .expect("error while running lLLM")
}
