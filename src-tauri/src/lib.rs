//! lLLM — Tauri backend.
//!
//! Chat with local OpenAI-compatible endpoints (TabbyAPI, llama.cpp, vllm),
//! SQLite session history, local tool execution for agent mode.
//! Commands live in `commands/`, UI payloads and event names in `ipc`.

// Tests build settings field by field from `Default` on purpose (only what the test is about).
#![cfg_attr(test, allow(clippy::field_reassign_with_default))]

#[macro_use]
mod i18n;
mod agent;
mod approval;
mod artifact;
mod attachments;
mod awake;
mod backup;
mod cancel;
mod capability;
mod check;
mod client;
mod commands;
mod compact;
mod config;
mod context;
mod db;
mod delegate;
mod desktop;
mod desktop_win;
mod diff;
mod executor;
mod export;
mod git;
mod inspect;
mod ipc;
mod journal;
mod kit;
mod knowledge;
mod legacy;
mod live;
mod mcp;
mod mcp_admin;
mod mcp_auth;
mod mcp_client;
mod mcp_demand;
mod memory;
mod model_family;
mod notify;
mod ocr;
mod plan;
mod probe;
mod procs;
mod project;
mod project_mode;
mod quick;
mod readonly;
mod reasoning;
mod restore;
mod schedule;
mod search;
mod secret;
mod shell;
mod single;
mod speech;
mod sse;
mod stats;
mod steer;
mod stream;
mod sync;
mod tabby;
mod title;
mod toolcall;
mod tools;
mod undo;
mod updater;
mod versions;
mod web;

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
    /// Messages for running agent runs (steering).
    pub steering: steer::Steering,
    /// Tool cards of agent replies in progress (a pane coming back to the session shows them).
    pub live: live::LiveCards,
    /// Memory between conversations (`memory/*.md` next to the config).
    pub memory: memory::MemoryStore,
    pub approvals: approval::Approvals,
    pub mcp: mcp_client::McpPool,
    /// Problem found while starting (e.g. a recovered database), shown once by the UI.
    pub startup_notice: Option<String>,
    pub contexts: context::KnownContexts,
    /// When each knowledge base was last compared with its files.
    pub knowledge_checked: std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>>,
    /// One refresh of a knowledge base at a time.
    pub knowledge_gate: knowledge::RefreshGate,
    /// The project's files for the "@" list.
    pub project_files: project::FileIndex,
    /// Last requests to the model, for the request inspector (memory only).
    pub requests: inspect::RequestLog,
    /// Background processes started by the agent (`start_process`), stopped on exit.
    pub processes: procs::ProcessPool,
    /// Pages shown by the artifact preview (`artifact://`), memory only.
    pub artifacts: artifact::ArtifactStore,
    /// An update downloaded by "Pobierz", waiting for "Zainstaluj".
    pub staged_update: updater::StagedUpdate<(tauri_plugin_updater::Update, Vec<u8>)>,
}

/// The app, for the wake call of a second start (`single::claim`), set once the app is built.
static RUNNING_APP: std::sync::OnceLock<tauri::AppHandle> = std::sync::OnceLock::new();

pub fn run() {
    // Without a window: before the one-copy lock, so it works beside an open lLLM.
    let args: Vec<String> = std::env::args_os().map(|a| a.to_string_lossy().into_owned()).collect();
    if args.get(1).is_some_and(|a| a == executor::FLAG) {
        std::process::exit(executor::main(&args[2..]));
    }
    // Worked out once: the lock, database, settings, notes, logs and copies all use this folder.
    let base = data_dir();
    let _ = std::fs::create_dir_all(&base);
    // A start made by the app itself (after choosing an import) waits for the closing copy.
    let wait = if std::env::args().any(|a| a == single::AFTER_RESTART) {
        single::RESTART_WAIT
    } else {
        std::time::Duration::ZERO
    };
    // One copy per data folder: a second start shows the running copy's window and ends.
    let _single = match single::claim_waiting(
        &base,
        move || {
            if let Some(app) = RUNNING_APP.get() {
                let shown = app.clone();
                let _ = app.run_on_main_thread(move || quick::show_main(&shown));
            }
        },
        wait,
    ) {
        single::Start::Running => return,
        single::Start::NotResponding => {
            eprintln!("lLLM: another copy holds {} and does not answer; not starting a second one", base.display());
            return;
        }
        single::Start::First(guard) => guard,
    };
    // Texts written while the settings load (default prompts) follow Windows; then the saved choice.
    i18n::set_language("system");
    // Data an older build left in `target`, if the user chose to import it on the last run.
    let imported = legacy::apply_pending(&base, |from, to| {
        config::copy_secrets(from, to, |name| Box::new(secret::KeyringSecret::new(name)))
    });
    let settings = ConfigStore::new(base.join("config.json"));
    i18n::set_language(&settings.get().language);
    // A ZIP copy the user chose to restore on the last run takes the database's place.
    let restored = restore::apply_pending(&base);
    let (db, db_notice) = Db::open_or_recover(&base.join("lLLM.db"));
    // Agent replies the app did not finish (closed or crashed meanwhile) come back as messages.
    let recovered = match db.recover_interrupted() {
        Ok(sessions) if !sessions.is_empty() => Some(tr!("journal.recovered", count = sessions.len())),
        Ok(_) => None,
        Err(e) => {
            log::warn!("interrupted agent replies could not be recovered: {}", e.0);
            None
        }
    };
    let startup_notice = [db_notice, legacy::notice(&imported), restore::notice(&restored), recovered]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    let startup_notice = (!startup_notice.is_empty()).then(|| startup_notice.join("\n"));
    let client = Arc::new(OpenAiClient::new());

    if let Some(notice) = &startup_notice {
        eprintln!("lLLM: {notice}");
    }
    let logs = {
        use tauri_plugin_log::{RotationStrategy, Target, TargetKind};
        // Next to config.json; only events and errors, never conversation content.
        tauri_plugin_log::Builder::new()
            .targets([Target::new(TargetKind::Folder { path: base.join("logs"), file_name: Some("lLLM".into()) })])
            .level(log::LevelFilter::Info)
            .max_file_size(2_000_000)
            .rotation_strategy(RotationStrategy::KeepSome(3))
            .build()
    };

    tauri::Builder::default()
        .plugin(logs)
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| quick::on_shortcut(app, event.state()))
                .build(),
        )
        // Size, position and maximized state of the window survive a restart.
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_denylist(&[quick::QUICK_LABEL])
                // Not whether it was visible: the window is shown by `quick::reveal_main` once
                // the app has drawn (closed to the tray, it would otherwise never show again).
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::all() - tauri_plugin_window_state::StateFlags::VISIBLE,
                )
                .build(),
        )
        .manage(AppState {
            settings,
            db,
            client,
            cancels: cancel::Cancellations::with_power(awake::system()),
            steering: Default::default(),
            live: Default::default(),
            memory: memory::MemoryStore::new(base.join("memory")),
            approvals: Default::default(),
            mcp: Default::default(),
            startup_notice,
            contexts: Default::default(),
            knowledge_checked: Default::default(),
            knowledge_gate: Default::default(),
            project_files: Default::default(),
            requests: Default::default(),
            processes: Default::default(),
            artifacts: Default::default(),
            staged_update: Default::default(),
        })
        // Artifact previews: own CSP per page, see `artifact.rs`.
        .register_uri_scheme_protocol(artifact::SCHEME, |ctx, request| {
            artifact::serve(&ctx.app_handle().state::<AppState>().artifacts, request.uri().path())
        })
        .invoke_handler(tauri::generate_handler![
            settings::get_config,
            settings::set_config,
            settings::refresh_models,
            settings::test_connection,
            settings::startup_notice,
            settings::open_url,
            settings::transcribe,
            settings::check_update,
            settings::install_update,
            settings::download_update,
            settings::install_downloaded_update,
            settings::release_notes,
            settings::release_history,
            commands::memory::list_memories,
            commands::memory::create_memory,
            commands::knowledge::knowledge_bases,
            commands::knowledge::save_knowledge_base,
            commands::knowledge::delete_knowledge_base,
            commands::knowledge::add_knowledge_files,
            commands::knowledge::remove_knowledge_source,
            commands::knowledge::refresh_knowledge,
            commands::knowledge::set_session_knowledge,
            commands::memory::update_memory,
            commands::memory::delete_memory,
            commands::memory::open_memory_folder,
            commands::artifact::put_artifact,
            commands::artifact::save_artifact,
            commands::data::export_data,
            commands::data::import_data,
            commands::data::backup_info,
            commands::data::backup_now,
            commands::data::open_backup_folder,
            commands::data::legacy_data,
            commands::data::import_legacy_data,
            commands::data::inspect_backup_copy,
            commands::data::restore_backup_copy,
            chat::agent::steer_chat,
            settings::model_context,
            settings::server_models,
            settings::load_model,
            settings::unload_model,
            settings::count_tokens,
            sessions::list_sessions,
            sessions::request_log,
            sessions::session_processes,
            sessions::live_tool_calls,
            sessions::stop_process,
            sessions::create_session,
            sessions::rename_session,
            sessions::delete_session,
            sessions::get_messages,
            sessions::message_context,
            sessions::reply_running,
            sessions::search_messages,
            sessions::export_session,
            sessions::set_session_folders,
            sessions::open_folder,
            sessions::open_terminal,
            sessions::git_branches,
            sessions::switch_git_branch,
            sessions::fork_session,
            sessions::set_session_agent,
            sessions::set_session_assistant,
            sessions::set_session_profile,
            settings::model_capabilities,
            settings::probe_model,
            settings::set_model_check,
            settings::forget_model_checks,
            sessions::set_session_read_only,
            sessions::set_session_autonomous,
            sessions::set_session_in_project,
            sessions::set_session_lean_tools,
            sessions::set_session_mcp_off,
            sessions::set_session_tools_off,
            sessions::set_session_pinned,
            sessions::usage_stats,
            sessions::project_files,
            sessions::project_kit,
            sessions::set_project_kit,
            sessions::open_project_kit,
            sessions::create_project_copy,
            sessions::merge_project_copy,
            sessions::remove_project_copy,
            sessions::project_check,
            sessions::set_project_check,
            sessions::pick_folder,
            chat::chat_stream,
            chat::agent::chat_agent,
            chat::cancel_chat,
            chat::scheduled::scheduled_tasks,
            chat::scheduled::save_scheduled_task,
            chat::scheduled::delete_scheduled_task,
            chat::scheduled::run_scheduled_task,
            chat::agent::resolve_tool_call,
            chat::replies::inspect_attachment,
            chat::replies::rewind_session,
            chat::compaction::compact_session,
            chat::compaction::session_summary,
            chat::continue_reply,
            chat::replies::restore_checkpoint,
            chat::replies::checkpoint_changes,
            chat::replies::revert_hunk,
            chat::replies::revert_file,
            chat::replies::reply_versions,
            chat::replies::switch_reply_version,
            chat::replies::reply_version_list,
            chat::replies::attachment_image,
            mcp_cmd::list_mcp_servers,
            mcp_cmd::add_mcp_server,
            mcp_cmd::update_mcp_server,
            mcp_cmd::delete_mcp_server,
            mcp_cmd::test_mcp_server,
            mcp_cmd::login_mcp_server,
            mcp_cmd::cancel_mcp_login,
            mcp_cmd::logout_mcp_server,
            mcp_cmd::export_mcp_file,
            mcp_cmd::import_mcp_file,
            quick::quick_ask,
            quick::window_ready,
            quick::hide_quick_ask
        ])
        .on_window_event(|window, event| match (window.label(), event) {
            // With "Zamknięcie okna chowa je do zasobnika" the main window only hides.
            (quick::MAIN_LABEL, tauri::WindowEvent::CloseRequested { api, .. })
                if quick::hides_on_close(&window.state::<AppState>().settings.get()) =>
            {
                api.prevent_close();
                let _ = window.hide();
            }
            // The hidden quick-ask window must not keep the app running after the main one closed.
            (quick::MAIN_LABEL, tauri::WindowEvent::Destroyed) => {
                if let Some(q) = window.app_handle().get_webview_window(quick::QUICK_LABEL) {
                    let _ = q.destroy();
                }
            }
            // The quick-ask window goes away when the user clicks elsewhere.
            (quick::QUICK_LABEL, tauri::WindowEvent::Focused(false)) => {
                let _ = window.hide();
            }
            _ => {}
        })
        .setup(|app| {
            let _ = RUNNING_APP.set(app.handle().clone());
            log::info!("lLLM {} started, data: {}", env!("CARGO_PKG_VERSION"), data_dir().display());
            if let Some(notice) = &app.state::<AppState>().startup_notice {
                log::warn!("{notice}");
            }
            // Built here (`create: false` in tauri.conf.json), because only the builder can allow reading
            // the clipboard without a question — "Wklej" in the app's own right-click menu.
            for window in app.config().app.windows.iter().filter(|w| w.label == quick::MAIN_LABEL) {
                tauri::WebviewWindowBuilder::from_config(app.handle(), window)?.enable_clipboard_access().build()?;
            }
            let shown = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(quick::REVEAL_FALLBACK);
                quick::reveal_main(&shown);
            });
            commands::data::backup_scheduler(app.handle());
            commands::chat::scheduled::task_scheduler(app.handle());
            if let Err(e) = quick::apply(app.handle(), &app.state::<AppState>().settings.get()) {
                log::warn!("tray / quick-ask shortcut: {e}");
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building lLLM")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                // Stop MCP server processes (drop is not guaranteed at process exit).
                tauri::async_runtime::block_on(app.state::<AppState>().mcp.shutdown());
                // Dev servers and watchers the agent started in the background.
                app.state::<AppState>().processes.stop_all();
            }
        });
}
