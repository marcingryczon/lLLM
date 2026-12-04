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
pub fn delete_session(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.db.delete_session(&id).map_err(|e| e.0)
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

/// Ids of sessions whose messages contain `query` (sidebar search, Ctrl+K).
#[tauri::command]
pub fn search_sessions(state: State<'_, AppState>, query: String) -> Result<Vec<String>, String> {
    state.db.search_sessions(&query).map_err(|e| e.0)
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
        .ok_or("Nie ma takiej sesji.")?;
    let messages = state.db.messages_of(&session_id).map_err(|e| e.0)?;
    let now = chrono::Local::now();
    let markdown = crate::export::session_markdown(&session, &messages, &now.format("%Y-%m-%d %H:%M").to_string());
    let dir = std::env::var_os("USERPROFILE")
        .map(|home| std::path::PathBuf::from(home).join("Downloads"))
        .filter(|d| d.is_dir())
        .unwrap_or_else(crate::data_dir);
    let path = dir.join(crate::export::file_name(&session.title, &now.format("%Y-%m-%d-%H%M").to_string()));
    std::fs::write(&path, markdown).map_err(|e| format!("Nie udało się zapisać {}: {e}", path.display()))?;
    let _ = tauri_plugin_opener::reveal_item_in_dir(&path);
    Ok(path.display().to_string())
}
