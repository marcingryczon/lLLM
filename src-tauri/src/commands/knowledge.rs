//! Knowledge bases: the "Wiedza" section of the settings and the bases a chat uses.

use crate::commands::in_background;
use crate::knowledge::{KnowledgeBase, KnowledgeProgress};
use crate::sync::LockExt;
use crate::AppState;
use tauri::{AppHandle, Emitter, Manager, State};

#[tauri::command]
pub fn knowledge_bases(state: State<'_, AppState>) -> Result<Vec<KnowledgeBase>, String> {
    state.db.knowledge_bases().map_err(|e| e.0)
}

/// Creates a base (empty `id`) or renames it; returns its id.
#[tauri::command]
pub fn save_knowledge_base(state: State<'_, AppState>, id: String, name: String) -> Result<String, String> {
    state.db.save_knowledge_base(&id, &name)
}

#[tauri::command]
pub async fn delete_knowledge_base(app: AppHandle, id: String) -> Result<(), String> {
    in_background(move || app.state::<AppState>().db.delete_knowledge_base(&id).map_err(|e| e.0)).await?
}

/// Adds files or a folder picked in a native dialog, then reads them; `false` = cancelled.
#[tauri::command]
pub async fn add_knowledge_files(app: AppHandle, id: String, folder: bool) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    let dialog = app.dialog().file();
    let paths: Vec<String> = in_background(move || {
        let picked = match folder {
            true => dialog.blocking_pick_folder().map(|f| vec![f]),
            false => dialog.blocking_pick_files(),
        };
        let paths = picked.unwrap_or_default().into_iter().filter_map(|p| p.into_path().ok());
        paths.map(|p| p.to_string_lossy().to_string()).collect()
    })
    .await?;
    if paths.is_empty() {
        return Ok(false);
    }
    app.state::<AppState>().db.add_knowledge_sources(&id, &paths).map_err(|e| e.0)?;
    refresh_knowledge(app, id).await.map(|()| true)
}

#[tauri::command]
pub async fn remove_knowledge_source(app: AppHandle, id: String, path: String) -> Result<(), String> {
    app.state::<AppState>().db.remove_knowledge_source(&id, &path).map_err(|e| e.0)?;
    refresh_knowledge(app, id).await
}

/// Reads new and changed files of a base (`knowledge/progress` meanwhile).
#[tauri::command]
pub async fn refresh_knowledge(app: AppHandle, id: String) -> Result<(), String> {
    in_background(move || {
        let report = |done, total| {
            let progress = KnowledgeProgress { id: id.clone(), done, total };
            let _ = app.emit(crate::ipc::events::KNOWLEDGE_PROGRESS, progress);
        };
        app.state::<AppState>().db.refresh_knowledge(&id, report).map_err(|e| e.0)
    })
    .await?
}

/// How long a base is taken for current: chats using it look for changed files this often.
const CHECK_EVERY: std::time::Duration = std::time::Duration::from_secs(600);

/// Looks for changed files in the session's bases, in the background: this message uses what is
/// indexed now, the next one the new text.
pub fn refresh_stale(app: &AppHandle, session_id: &str) {
    let st = app.state::<AppState>();
    let now = std::time::Instant::now();
    for id in st.db.session_knowledge(session_id) {
        let mut checked = st.knowledge_checked.lock_ok();
        if checked.get(&id).is_some_and(|at| now.duration_since(*at) < CHECK_EVERY) {
            continue;
        }
        checked.insert(id.clone(), now);
        tauri::async_runtime::spawn(refresh_knowledge(app.clone(), id));
    }
}

#[tauri::command]
pub fn set_session_knowledge(state: State<'_, AppState>, session_id: String, bases: Vec<String>) -> Result<(), String> {
    state.db.set_session_knowledge(&session_id, &bases).map_err(|e| e.0)
}
