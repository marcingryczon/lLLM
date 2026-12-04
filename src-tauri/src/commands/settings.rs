use crate::sync::LockExt;
use crate::config::AppSettings;
use crate::ipc::{ConnectionParams, ConnectionStatus, SettingsPatch};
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

/// Probes the endpoint. `params` lets the settings form test values before saving.
#[tauri::command]
pub async fn test_connection(app: AppHandle, params: Option<ConnectionParams>) -> ConnectionStatus {
    let st = app.state::<AppState>();
    let (api_base, api_key) = match params {
        Some(p) => (p.api_base, p.api_key),
        None => {
            let s = st.settings.get();
            (s.api_base, s.api_key)
        }
    };
    let client = st.client.clone();
    client.test_connection(&api_base, &api_key).await
}

/// What went wrong while starting, if anything (the UI shows it as a banner).
#[tauri::command]
pub fn startup_notice(state: State<'_, AppState>) -> Option<String> {
    state.startup_notice.clone()
}

/// Context window of `model`: the setting when set, else what the server reports (cached).
pub async fn context_for(app: &AppHandle, model: &str) -> Option<u32> {
    let st = app.state::<AppState>();
    let settings = st.settings.get();
    if settings.context_length > 0 {
        return Some(settings.context_length);
    }
    let key = (settings.api_base.clone(), model.to_string());
    if let Some(known) = st.contexts.lock_ok().get(&key) {
        return *known;
    }
    let found = st.client.model_context(&settings, model).await;
    st.contexts.lock_ok().insert(key, found);
    found
}

/// For the context meter in the composer.
#[tauri::command]
pub async fn model_context(app: AppHandle, model: String) -> Option<u32> {
    context_for(&app, &model).await
}
