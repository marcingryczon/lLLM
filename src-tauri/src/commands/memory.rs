//! The "Pamięć" view: entries saved by the model (`remember`) or by hand.

use crate::memory::MemoryEntry;
use crate::AppState;
use tauri::State;

#[tauri::command]
pub fn list_memories(state: State<'_, AppState>) -> Vec<MemoryEntry> {
    state.memory.list()
}

#[tauri::command]
pub fn create_memory(state: State<'_, AppState>, title: String, content: String) -> Result<MemoryEntry, String> {
    state.memory.create(&title, &content)
}

#[tauri::command]
pub fn update_memory(
    state: State<'_, AppState>,
    id: String,
    title: String,
    content: String,
) -> Result<MemoryEntry, String> {
    state.memory.update(&id, &title, &content)
}

#[tauri::command]
pub fn delete_memory(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.memory.delete(&id)
}

/// Opens the memory folder in Explorer (created first, so it always opens).
#[tauri::command]
pub fn open_memory_folder(state: State<'_, AppState>) -> Result<(), String> {
    let dir = state.memory.dir();
    std::fs::create_dir_all(dir).map_err(|e| format!("Nie można utworzyć folderu pamięci: {e}"))?;
    tauri_plugin_opener::open_path(dir, None::<&str>).map_err(|e| e.to_string())
}
