use crate::db::{Message, Session};
use crate::AppState;
use tauri::State;

#[tauri::command]
pub fn list_sessions(state: State<'_, AppState>) -> Vec<Session> {
    state.db.list_sessions().unwrap_or_default()
}

#[tauri::command]
pub fn create_session(state: State<'_, AppState>, title: String) -> Result<Session, String> {
    state.db.create_session(&title).map_err(|e| e.0)
}

#[tauri::command]
pub fn rename_session(state: State<'_, AppState>, id: String, title: String) -> Result<(), String> {
    state.db.rename_session(&id, &title).map_err(|e| e.0)
}

#[tauri::command]
/// Deletes a session with its subtasks; returns every id removed (the UI clears their panes).
pub fn delete_session(state: State<'_, AppState>, id: String) -> Result<Vec<String>, String> {
    let ids = state.db.delete_session(&id).map_err(|e| e.0)?;
    for sid in &ids {
        state.processes.forget_session(sid);
        state.cancels.cancel(sid);
    }
    Ok(ids)
}

#[tauri::command]
pub fn get_messages(state: State<'_, AppState>, session_id: String) -> Vec<Message> {
    state.db.messages_of(&session_id).unwrap_or_default()
}

/// Persist one message (used by the UI for user turns and tool results).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn add_message(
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

/// The Ctrl+K search window: matching titles and messages (`Db::search_messages`).
#[tauri::command]
pub fn search_messages(state: State<'_, AppState>, query: String) -> Result<crate::search::MessageSearch, String> {
    state.db.search_messages(&query).map_err(|e| e.0)
}

/// Saves the session as Markdown in the user's Downloads folder (the data folder when
/// there is none), shows it in Explorer and returns the path.
#[tauri::command]
pub fn export_session(state: State<'_, AppState>, session_id: String) -> Result<String, String> {
    let session = state
        .db
        .list_sessions()
        .map_err(|e| e.0)?
        .into_iter()
        .find(|s| s.id == session_id)
        .ok_or(tr!("sessions.no-such"))?;
    let messages = state.db.messages_of(&session_id).map_err(|e| e.0)?;
    let now = chrono::Local::now();
    let markdown = crate::export::session_markdown(&session, &messages, &now.format("%Y-%m-%d %H:%M").to_string());
    let dir = crate::export::downloads_dir();
    let path = dir.join(crate::export::file_name(&session.title, &now.format("%Y-%m-%d-%H%M").to_string()));
    std::fs::write(&path, markdown).map_err(|e| tr!("common.not-saved", path = path.display(), e))?;
    let _ = tauri_plugin_opener::reveal_item_in_dir(&path);
    Ok(path.display().to_string())
}

/// Pins a session to a project folder (`None` unpins it).
#[tauri::command]
pub fn set_session_project(state: State<'_, AppState>, session_id: String, dir: Option<String>) -> Result<(), String> {
    let dir = dir.map(|d| d.trim().to_string()).filter(|d| !d.is_empty());
    if let Some(d) = &dir {
        if !std::path::Path::new(d).is_dir() {
            return Err(tr!("sessions.no-folder", d));
        }
    }
    state.db.set_project_dir(&session_id, dir.as_deref()).map_err(|e| e.0)
}

/// "Rozgałęź": a new session with the conversation up to `message_id` (that reply included).
#[tauri::command]
pub fn fork_session(state: State<'_, AppState>, session_id: String, message_id: i64) -> Result<Session, String> {
    state.db.fork_session(&session_id, message_id).map_err(|e| e.0)
}

/// Agent mode of one session (chip "Agent"); `None` = the default from the settings.
#[tauri::command]
pub fn set_session_agent(state: State<'_, AppState>, session_id: String, agent: Option<bool>) -> Result<(), String> {
    state.db.set_session_agent(&session_id, agent).map_err(|e| e.0)
}

/// Usage statistics of the last `days` days (`None`/0 = everything) for the "Statystyki" view.
#[tauri::command]
pub fn usage_stats(state: State<'_, AppState>, days: Option<u32>) -> Result<crate::stats::UsageStats, String> {
    let today = chrono::Local::now().date_naive();
    let from = crate::stats::first_day(days, today);
    let rows = state.db.usage_rows(from.map(crate::stats::local_midnight_ms)).map_err(|e| e.0)?;
    Ok(crate::stats::summarize(&rows, from, today))
}

/// Read-only mode of the session (chip "Tylko odczyt").
/// Pins the session to the top of the sidebar (or unpins it); returns the pin time.
#[tauri::command]
pub fn set_session_pinned(state: State<'_, AppState>, session_id: String, pinned: bool) -> Result<i64, String> {
    state.db.set_session_pinned(&session_id, pinned).map_err(|e| e.0)
}

/// Autonomous mode of a session (chip "Autonomiczny", risky): tool calls run without asking.
#[tauri::command]
pub fn set_session_autonomous(state: State<'_, AppState>, session_id: String, autonomous: bool) -> Result<(), String> {
    state.db.set_session_autonomous(&session_id, autonomous).map_err(|e| e.0)
}

/// Read-only mode of a session (chip "Tylko odczyt").
#[tauri::command]
pub fn set_session_read_only(state: State<'_, AppState>, session_id: String, read_only: bool) -> Result<(), String> {
    state.db.set_session_read_only(&session_id, read_only).map_err(|e| e.0)
}

/// The session's assistant (chip "Asystent"); switches the session's model and agent mode where the
/// assistant sets them and returns the session as it is now. `None` = no assistant.
#[tauri::command]
pub fn set_session_assistant(
    state: State<'_, AppState>,
    session_id: String,
    assistant: Option<String>,
) -> Result<Session, String> {
    let settings = state.settings.get();
    let picked = match assistant.as_deref() {
        Some(id) => Some(settings.assistant(id).ok_or(tr!("sessions.no-assistant"))?),
        None => None,
    };
    state.db.apply_assistant(&session_id, picked).map_err(|e| e.0)?;
    state
        .db
        .list_sessions()
        .map_err(|e| e.0)?
        .into_iter()
        .find(|s| s.id == session_id)
        .ok_or_else(|| tr!("sessions.no-such"))
}

/// Files of a project folder for the "@" list in the composer.
#[tauri::command]
pub fn project_files(dir: String, query: String) -> Vec<String> {
    crate::project::list_files(std::path::Path::new(&dir), &query, 30)
}

/// Files of the project's `.agents` folder (rules, skills, commands, roles) with their switches.
#[tauri::command]
pub fn project_kit(state: State<'_, AppState>, dir: String) -> Vec<crate::kit::KitItem> {
    crate::kit::items(std::path::Path::new(&dir), &state.db.kit_off(&dir))
}

/// Switches one file of the `.agents` folder on or off for this project; returns the new list.
#[tauri::command]
pub fn set_project_kit(
    state: State<'_, AppState>,
    dir: String,
    path: String,
    enabled: bool,
) -> Result<Vec<crate::kit::KitItem>, String> {
    state.db.set_kit_enabled(&dir, &path, enabled).map_err(|e| e.0)?;
    Ok(project_kit(state, dir))
}

/// Opens the project's `.agents` folder, created first when there is none.
#[tauri::command]
pub fn open_project_kit(dir: String) -> Result<(), String> {
    let dir = std::path::Path::new(&dir);
    if !dir.is_dir() {
        return Err(tr!("sessions.no-folder", d = dir.display()));
    }
    crate::kit::create(dir).map_err(|e| tr!("kit.not-created", e))?;
    tauri_plugin_opener::open_path(dir.join(crate::kit::KIT_DIR), None::<&str>).map_err(|e| e.to_string())
}

/// Native "choose folder" dialog for the project picker; `None` when cancelled.
#[tauri::command]
pub async fn pick_folder(app: tauri::AppHandle) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().set_title(tr!("sessions.pick-project")).pick_folder(move |picked| {
        let _ = tx.send(picked);
    });
    rx.await.ok().flatten().map(|p| p.to_string())
}

/// Request inspector: the session's last requests to the model, newest first.
#[tauri::command]
pub fn request_log(state: State<'_, AppState>, session_id: String) -> Vec<crate::inspect::RequestEntry> {
    state.requests.for_session(&session_id)
}

/// Tool cards of the agent reply running in the session (a pane coming back to it shows them).
#[tauri::command]
pub fn live_tool_calls(state: State<'_, AppState>, session_id: String) -> Vec<crate::ipc::AgentToolPayload> {
    state.live.cards(&session_id)
}

/// The session's background processes ("Procesy w tle" panel in the chat).
#[tauri::command]
pub fn session_processes(state: State<'_, AppState>, session_id: String) -> Vec<crate::procs::ProcessInfo> {
    state.processes.info(&session_id)
}

/// "Zatrzymaj" in the processes panel.
#[tauri::command]
pub fn stop_process(state: State<'_, AppState>, session_id: String, id: String) -> Result<(), String> {
    state.processes.stop(&session_id, &id).map(|_| ())
}
