//! Artifact preview commands (`crate::artifact`).

use tauri::State;

use crate::AppState;

/// Keeps a preview page and returns the address the sandboxed frame opens.
#[tauri::command]
pub fn put_artifact(state: State<'_, AppState>, html: String) -> Result<String, String> {
    state.artifacts.put(html).map(|id| crate::artifact::url_for(&id))
}

/// "Zapisz plik": the block's code in Downloads, shown in Explorer; returns the path.
#[tauri::command]
pub fn save_artifact(kind: String, code: String) -> Result<String, String> {
    let stamp = chrono::Local::now().format("%Y-%m-%d-%H%M%S").to_string();
    let path = crate::export::downloads_dir().join(crate::artifact::file_name(&kind, &stamp));
    std::fs::write(&path, code).map_err(|e| format!("Nie udało się zapisać {}: {e}", path.display()))?;
    let _ = tauri_plugin_opener::reveal_item_in_dir(&path);
    Ok(path.display().to_string())
}
