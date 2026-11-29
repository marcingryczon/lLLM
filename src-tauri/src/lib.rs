//! lLLM — Tauri backend.
//!
//! Chat with local OpenAI-compatible endpoints (TabbyAPI, llama.cpp, vllm),
//! SQLite session history, local tool execution for agent mode.
//! Commands live in `commands/`, UI payloads and event names in `ipc`.

mod agent;
mod cancel;
mod client;
mod commands;
mod config;
mod db;
mod ipc;
mod mcp;
mod reasoning;
mod sse;
mod tools;

#[allow(dead_code)]
pub use agent::{Agent, LocalTools, ToolExecutor};
#[allow(dead_code)]
pub use client::OpenAiClient;
pub use config::{install_dir, ConfigStore, McpServer, McpServerInput};
pub use db::Db;

use commands::{chat, mcp as mcp_cmd, sessions, settings};
use std::sync::Arc;

pub struct AppState {
    pub settings: ConfigStore,
    pub db: Db,
    pub client: Arc<OpenAiClient>,
    pub agent: Arc<Agent>,
    pub cancels: cancel::Cancellations,
}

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
            cancels: Default::default(),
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
            mcp_cmd::list_mcp_servers,
            mcp_cmd::add_mcp_server,
            mcp_cmd::update_mcp_server,
            mcp_cmd::delete_mcp_server,
            mcp_cmd::test_mcp_server
        ])
        .run(tauri::generate_context!())
        .expect("error while running lLLM")
}
