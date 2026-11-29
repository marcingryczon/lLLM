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
