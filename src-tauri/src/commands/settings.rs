use crate::config::AppSettings;
use crate::ipc::SettingsPatch;
use crate::AppState;
use tauri::{AppHandle, Manager, State};

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> AppSettings {
    state.settings.get()
}

/// What the "save settings" button sends. Absent values stay unchanged.
#[tauri::command]
pub fn set_config(patch: SettingsPatch, state: State<'_, AppState>) -> Result<AppSettings, String> {
    state.settings.update(|s| patch.apply(s))
}

#[tauri::command]
pub async fn refresh_models(app: AppHandle) -> Result<Vec<String>, String> {
    let st = app.state::<AppState>();
    let settings = st.settings.get();
    let list = st
        .client
        .list_models(&settings)
        .await
        .map_err(|e| e.to_string())?;
    let ids: Vec<String> = list.data.into_iter().map(|m| m.id).collect();
    st.settings
        .update(|s| s.models = ids.clone())
        .map_err(|e| e.to_string())?;
    Ok(ids)
}
