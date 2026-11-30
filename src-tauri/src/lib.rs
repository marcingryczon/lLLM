//! lLLM — Tauri backend.
//!
//! Chat with local OpenAI-compatible endpoints (TabbyAPI, llama.cpp, vllm),
//! SQLite session history, local tool execution for agent mode.
//! Commands live in `commands/`, UI payloads and event names in `ipc`.

mod agent;
mod approval;
mod cancel;
mod client;
mod commands;
mod config;
mod db;
mod ipc;
mod mcp;
mod mcp_client;
mod reasoning;
mod sse;
mod stream;
mod tools;

#[allow(dead_code)]
pub use client::OpenAiClient;
pub use config::{data_dir, ConfigStore, McpServer, McpServerInput};
pub use db::Db;

use commands::{chat, mcp as mcp_cmd, sessions, settings};
use std::sync::Arc;
use tauri::Manager;

pub struct AppState {
    pub settings: ConfigStore,
    pub db: Db,
    pub client: Arc<OpenAiClient>,
    pub cancels: cancel::Cancellations,
    pub approvals: approval::Approvals,
    pub mcp: mcp_client::McpPool,
}

pub fn run() {
    let base = data_dir();
    let _ = std::fs::create_dir_all(&base);
    let settings = ConfigStore::new(base.join("config.json"));
    let db = Db::open(&base.join("lLLM.db")).expect("failed to open local database");
    let client = Arc::new(OpenAiClient::new());

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(AppState {
            settings,
            db,
            client,
            cancels: Default::default(),
            approvals: Default::default(),
            mcp: Default::default(),
        })
        .invoke_handler(tauri::generate_handler![
            settings::get_config,
            settings::set_config,
            settings::refresh_models,
            settings::test_connection,
            sessions::list_sessions,
            sessions::create_session,
            sessions::rename_session,
            sessions::delete_session,
            sessions::get_messages,
            sessions::add_message,
            chat::chat_stream,
            chat::chat_agent,
            chat::cancel_chat,
            chat::resolve_tool_call,
            mcp_cmd::list_mcp_servers,
            mcp_cmd::add_mcp_server,
            mcp_cmd::update_mcp_server,
            mcp_cmd::delete_mcp_server,
            mcp_cmd::test_mcp_server
        ])
        .build(tauri::generate_context!())
        .expect("error while building lLLM")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                // Stop MCP server processes (drop is not guaranteed at process exit).
                tauri::async_runtime::block_on(app.state::<AppState>().mcp.shutdown());
            }
        });
}
