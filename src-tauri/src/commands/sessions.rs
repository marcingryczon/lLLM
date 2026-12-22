use super::in_background;
use crate::db::{Message, Session};
use crate::AppState;
use tauri::{AppHandle, Manager, State};

/// The sidebar's list; a failed read is an error (the UI keeps what it shows), never an empty list.
#[tauri::command]
pub async fn list_sessions(app: AppHandle) -> Result<Vec<Session>, String> {
    in_background(move || app.state::<AppState>().db.list_sessions().map_err(|e| e.0)).await?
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

/// Whether a reply of the session is still running (a pane that comes back to it takes it up).
#[tauri::command]
pub fn reply_running(state: State<'_, AppState>, session_id: String) -> bool {
    state.cancels.is_running(&session_id)
}

/// The session's messages. A question left without a reply while nothing runs there gets its
/// newest stored version back first (`Db::bring_back_reply`: a "Ponów" that failed, was stopped
/// before any text or was cut short by closing the app). A failed read is an error, never an
/// empty list (the UI keeps the history it shows).
#[tauri::command]
pub async fn get_messages(app: AppHandle, session_id: String) -> Result<Vec<Message>, String> {
    in_background(move || {
        let st = app.state::<AppState>();
        if !st.cancels.is_running(&session_id) {
            if let Err(e) = st.db.bring_back_reply(&session_id) {
                log::warn!("the previous reply could not be brought back: {}", e.0);
            }
        }
        let mut messages = st.db.messages_of(&session_id).map_err(|e| e.0)?;
        st.db.mark_changed_sources(&mut messages);
        Ok(messages)
    })
    .await?
}

/// The fragments of documents that went with a user message („Pokaż użyte fragmenty”).
#[tauri::command]
pub async fn message_context(app: AppHandle, message_id: i64) -> Result<Option<String>, String> {
    in_background(move || app.state::<AppState>().db.message_context(message_id).map_err(|e| e.0)).await?
}

/// The Ctrl+K search window: matching titles and messages (`Db::search_messages`).
#[tauri::command]
pub async fn search_messages(app: AppHandle, query: String) -> Result<crate::search::MessageSearch, String> {
    in_background(move || app.state::<AppState>().db.search_messages(&query).map_err(|e| e.0)).await?
}

/// Saves the session as Markdown in the user's Downloads folder (the data folder when
/// there is none), shows it in Explorer and returns the path.
#[tauri::command]
pub async fn export_session(app: AppHandle, session_id: String) -> Result<String, String> {
    in_background(move || export_markdown(&app.state::<AppState>(), &session_id)).await?
}

fn export_markdown(state: &AppState, session_id: &str) -> Result<String, String> {
    let session = state
        .db
        .list_sessions()
        .map_err(|e| e.0)?
        .into_iter()
        .find(|s| s.id == session_id)
        .ok_or(tr!("sessions.no-such"))?;
    let messages = state.db.messages_of(session_id).map_err(|e| e.0)?;
    let now = chrono::Local::now();
    let markdown = crate::export::session_markdown(&session, &messages, &now.format("%Y-%m-%d %H:%M").to_string());
    let dir = crate::export::downloads_dir();
    let path = dir.join(crate::export::file_name(&session.title, &now.format("%Y-%m-%d-%H%M").to_string()));
    std::fs::write(&path, markdown).map_err(|e| tr!("common.not-saved", path = path.display(), e))?;
    let _ = tauri_plugin_opener::reveal_item_in_dir(&path);
    Ok(path.display().to_string())
}

/// The folders a session works in: the first is the project (relative paths, commands,
/// `AGENTS.md`), the others were added to it. An empty list unpins the session.
#[tauri::command]
pub fn set_session_folders(state: State<'_, AppState>, session_id: String, dirs: Vec<String>) -> Result<(), String> {
    if let Some(d) = dirs.iter().find(|d| !std::path::Path::new(d).is_dir()) {
        return Err(tr!("sessions.no-folder", d));
    }
    state.db.set_folders(&session_id, &dirs).map_err(|e| e.0)
}

/// Opens a folder of the session in the file manager (folders only, never runs a file).
#[tauri::command]
pub fn open_folder(dir: String) -> Result<(), String> {
    if !std::path::Path::new(&dir).is_dir() {
        return Err(tr!("sessions.no-folder", d = dir));
    }
    tauri_plugin_opener::open_path(dir, None::<&str>).map_err(|e| e.to_string())
}

/// "Rozgałęź": a new session with the conversation up to `message_id` (that reply included).
#[tauri::command]
pub async fn fork_session(app: AppHandle, session_id: String, message_id: i64) -> Result<Session, String> {
    in_background(move || app.state::<AppState>().db.fork_session(&session_id, message_id).map_err(|e| e.0)).await?
}

/// Agent mode of one session (chip "Agent"); `None` = the default from the settings.
#[tauri::command]
pub fn set_session_agent(state: State<'_, AppState>, session_id: String, agent: Option<bool>) -> Result<(), String> {
    state.db.set_session_agent(&session_id, agent).map_err(|e| e.0)
}

/// The chat's connection profile, picked by hand (`None` = follow the active connection).
#[tauri::command]
pub fn set_session_profile(
    state: State<'_, AppState>,
    session_id: String,
    profile: Option<String>,
) -> Result<(), String> {
    state.db.set_session_profile(&session_id, profile.as_deref()).map_err(|e| e.0)
}

/// Usage statistics of the last `days` days (`None`/0 = everything) for the "Statystyki" view.
#[tauri::command]
pub async fn usage_stats(app: AppHandle, days: Option<u32>) -> Result<crate::stats::UsageStats, String> {
    in_background(move || {
        let today = chrono::Local::now().date_naive();
        let from = crate::stats::first_day(days, today);
        let since = from.map(crate::stats::local_midnight_ms);
        let rows = app.state::<AppState>().db.usage_rows(since).map_err(|e| e.0)?;
        Ok(crate::stats::summarize(&rows, from, today))
    })
    .await?
}

/// Read-only mode of the session (chip "Tylko odczyt").
/// Pins the session to the top of the sidebar (or unpins it); returns the pin time.
#[tauri::command]
pub fn set_session_pinned(state: State<'_, AppState>, session_id: String, pinned: bool) -> Result<i64, String> {
    state.db.set_session_pinned(&session_id, pinned).map_err(|e| e.0)
}

/// "Mniej narzędzi" of a session: its agent gets the core tools only.
/// Switches MCP servers off for a chat (ids; empty = all on). Changing it changes the tool list,
/// so the server reads the prompt again once.
#[tauri::command]
pub fn set_session_mcp_off(state: State<'_, AppState>, session_id: String, off: Vec<String>) -> Result<(), String> {
    state.db.set_session_mcp_off(&session_id, &off).map_err(|e| e.0)
}

#[tauri::command]
pub fn set_session_tools_off(state: State<'_, AppState>, session_id: String, off: Vec<String>) -> Result<(), String> {
    state.db.set_session_tools_off(&session_id, &off).map_err(|e| e.0)
}

#[tauri::command]
pub fn set_session_lean_tools(state: State<'_, AppState>, session_id: String, lean_tools: bool) -> Result<(), String> {
    state.db.set_session_lean_tools(&session_id, lean_tools).map_err(|e| e.0)
}

/// Autonomous mode of a session (chip "Autonomiczny", risky): tool calls run without asking.
#[tauri::command]
pub fn set_session_autonomous(state: State<'_, AppState>, session_id: String, autonomous: bool) -> Result<(), String> {
    state.db.set_session_autonomous(&session_id, autonomous).map_err(|e| e.0)
}

/// "Autonomiczny w projekcie": what stays in the chat's folders runs without asking.
#[tauri::command]
pub fn set_session_in_project(state: State<'_, AppState>, session_id: String, in_project: bool) -> Result<(), String> {
    state.db.set_session_in_project(&session_id, in_project).map_err(|e| e.0)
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

/// Opens a terminal window in a folder of the session.
#[tauri::command]
pub fn open_terminal(dir: String) -> Result<(), String> {
    let path = std::path::Path::new(&dir);
    if !path.is_dir() {
        return Err(tr!("sessions.no-folder", d = dir));
    }
    crate::shell::open_terminal(path).map_err(|e| tr!("sessions.no-terminal", e))
}

/// Branch of the project folder and the other branches (`None` = not a git repository).
#[tauri::command]
pub async fn git_branches(dir: String) -> Option<crate::git::GitBranches> {
    in_background(move || crate::git::branches(std::path::Path::new(&dir))).await.ok().flatten()
}

/// Switches the project folder to another branch; returns the branches as they are now.
#[tauri::command]
pub async fn switch_git_branch(dir: String, branch: String) -> Result<crate::git::GitBranches, String> {
    in_background(move || crate::git::switch(std::path::Path::new(&dir), &branch)).await?
}

/// A separate copy of the project (git worktree on a new branch); returns its folder.
#[tauri::command]
pub async fn create_project_copy(app: AppHandle, dir: String, branch: String) -> Result<String, String> {
    in_background(move || {
        let copy = crate::git::add_copy(std::path::Path::new(&dir), &branch)?.to_string_lossy().to_string();
        app.state::<AppState>().db.copy_project_settings(&dir, &copy).map_err(|e| e.0)?;
        Ok(copy)
    })
    .await?
}

/// Merges the copy's branch into the main folder's branch; returns that branch.
#[tauri::command]
pub async fn merge_project_copy(dir: String) -> Result<String, String> {
    in_background(move || crate::git::merge_copy(std::path::Path::new(&dir))).await?
}

/// Removes the copy; its chats go back to the main folder, which is returned.
#[tauri::command]
pub async fn remove_project_copy(app: AppHandle, dir: String) -> Result<String, String> {
    in_background(move || {
        let main = crate::git::remove_copy(std::path::Path::new(&dir))?.to_string_lossy().to_string();
        app.state::<AppState>().db.move_project(&dir, &main).map_err(|e| e.0)?;
        Ok(main)
    })
    .await?
}

/// Files of the session's folders for the "@" list in the composer.
#[tauri::command]
pub async fn project_files(app: AppHandle, dirs: Vec<String>, query: String) -> Vec<String> {
    let now = std::time::Instant::now();
    in_background(move || app.state::<AppState>().project_files.search(&dirs, &query, 30, now))
        .await
        .unwrap_or_default()
}

/// Files of the project's `.agents` folder (rules, skills, commands, roles) with their switches.
#[tauri::command]
pub async fn project_kit(app: AppHandle, dir: String) -> Vec<crate::kit::KitItem> {
    in_background(move || crate::kit::items(std::path::Path::new(&dir), &app.state::<AppState>().db.kit_off(&dir)))
        .await
        .unwrap_or_default()
}

/// Switches one file of the `.agents` folder on or off for this project; returns the new list.
#[tauri::command]
pub async fn set_project_kit(
    app: AppHandle,
    dir: String,
    path: String,
    enabled: bool,
) -> Result<Vec<crate::kit::KitItem>, String> {
    app.state::<AppState>().db.set_kit_enabled(&dir, &path, enabled).map_err(|e| e.0)?;
    Ok(project_kit(app, dir).await)
}

/// The project's check command (run after the agent's edits) with commands that fit the project.
#[tauri::command]
pub async fn project_check(app: AppHandle, dir: String) -> crate::check::ProjectCheck {
    in_background(move || {
        let (command, enabled) = app.state::<AppState>().db.project_check(&dir).unwrap_or_default();
        crate::check::ProjectCheck {
            command,
            enabled,
            suggestions: crate::check::suggestions(std::path::Path::new(&dir)),
        }
    })
    .await
    .unwrap_or_default()
}

#[tauri::command]
pub fn set_project_check(app: AppHandle, dir: String, command: String, enabled: bool) -> Result<(), String> {
    app.state::<AppState>().db.set_project_check(&dir, &command, enabled).map_err(|e| e.0)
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
pub async fn request_log(app: AppHandle, session_id: String) -> Vec<crate::inspect::RequestEntry> {
    app.state::<AppState>().requests.for_session(&session_id)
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
