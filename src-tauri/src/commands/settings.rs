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
pub fn set_config(app: AppHandle, patch: SettingsPatch, state: State<'_, AppState>) -> Result<AppSettings, String> {
    // A shortcut that is not one is refused before anything is saved.
    if let Some(text) = &patch.quick_ask_shortcut {
        crate::quick::parse_shortcut(text)?;
    }
    let saved = state.settings.update(|s| patch.apply(s))?;
    // Backend texts, tray menu included, follow the language at once.
    crate::i18n::set_language(&saved.language);
    // Tray icon and shortcut follow the saved settings at once.
    crate::quick::apply(&app, &saved).map_err(|e| tr!("settings.saved-but", e))?;
    Ok(saved)
}

#[tauri::command]
pub async fn refresh_models(app: AppHandle) -> Result<Vec<String>, String> {
    let st = app.state::<AppState>();
    let settings = st.settings.get();
    let list = st.client.list_models(&settings).await.map_err(|e| e.to_string())?;
    let ids: Vec<String> = list.data.into_iter().map(|m| m.id).collect();
    st.settings.update(|s| s.models = ids.clone()).map_err(|e| e.to_string())?;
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
    if let Some(known) = st.contexts.get(&settings.api_base, model, std::time::Instant::now()) {
        return known;
    }
    // A failed question is not an answer: the server may be back for the next one.
    let found = st.client.model_context(&settings, model).await.ok()?;
    st.contexts.put(&settings.api_base, model, found, std::time::Instant::now());
    found
}

/// For the context meter in the composer.
#[tauri::command]
pub async fn model_context(app: AppHandle, model: String) -> Option<u32> {
    context_for(&app, &model).await
}

/// Model panel: what the TabbyAPI server has loaded and what it can load.
#[tauri::command]
pub async fn server_models(app: AppHandle) -> Result<crate::tabby::ServerModels, String> {
    let st = app.state::<AppState>();
    let settings = st.settings.get();
    st.client.server_models(&settings).await
}

/// Loads a model on the TabbyAPI server (admin key); the cached context size is dropped.
#[tauri::command]
pub async fn load_model(app: AppHandle, name: String) -> Result<(), String> {
    let st = app.state::<AppState>();
    let settings = st.settings.get();
    log::info!("loading model {name}");
    st.client.load_model(&settings, &name).await?;
    st.contexts.clear();
    Ok(())
}

/// Unloads the model on the TabbyAPI server (admin key).
#[tauri::command]
pub async fn unload_model(app: AppHandle) -> Result<(), String> {
    let st = app.state::<AppState>();
    let settings = st.settings.get();
    st.client.unload_model(&settings).await?;
    st.contexts.clear();
    Ok(())
}

/// Exact token count of the message being typed (`None` when the server cannot count).
#[tauri::command]
pub async fn count_tokens(app: AppHandle, text: String) -> Option<u32> {
    let st = app.state::<AppState>();
    let settings = st.settings.get();
    st.client.count_tokens(&settings, &text).await
}

/// Opens a web link (a source under a reply, a link in model output) in the default browser.
#[tauri::command]
pub fn open_url(url: String) -> Result<(), String> {
    let url = crate::web::openable(&url).ok_or(tr!("settings.http-only"))?;
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| e.to_string())
}

/// Dictation: the text of a recording (WAV, base64) from the user's speech server.
#[tauri::command]
pub async fn transcribe(app: tauri::AppHandle, audio: String) -> Result<String, String> {
    let settings = app.state::<AppState>().settings.get();
    crate::speech::transcribe(&settings, &audio).await
}

/// Looks for a newer version on the update server from the settings.
#[tauri::command]
pub async fn check_update(app: tauri::AppHandle) -> Result<crate::updater::UpdateStatus, String> {
    use tauri_plugin_updater::UpdaterExt;
    let url = crate::updater::manifest_url(&app.state::<AppState>().settings.get().update_url)?;
    let current_version = app.package_info().version.to_string();
    let update = app
        .updater_builder()
        .endpoints(vec![url])
        .map_err(|e| e.to_string())?
        .build()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| tr!("updates.check-failed", e))?;
    Ok(crate::updater::UpdateStatus {
        current_version,
        available: update.map(|u| crate::updater::AvailableUpdate {
            version: u.version.clone(),
            notes: u.body.clone().unwrap_or_default(),
            date: u.date.map(|d| d.to_string()),
        }),
    })
}

/// The newer version on the update server from the settings (error when there is none).
async fn find_update(app: &tauri::AppHandle) -> Result<tauri_plugin_updater::Update, String> {
    use tauri_plugin_updater::UpdaterExt;
    let url = crate::updater::manifest_url(&app.state::<AppState>().settings.get().update_url)?;
    app.updater_builder()
        .endpoints(vec![url])
        .map_err(|e| e.to_string())?
        .build()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| tr!("updates.check-failed", e))?
        .ok_or(tr!("updates.up-to-date"))
}

/// Downloads the installer (`update/progress` events); the plugin checks its signature.
async fn download(app: &tauri::AppHandle, update: &tauri_plugin_updater::Update) -> Result<Vec<u8>, String> {
    use tauri::Emitter;
    let mut downloaded = 0u64;
    let progress_app = app.clone();
    update
        .download(
            move |chunk, total| {
                downloaded += chunk as u64;
                let _ = progress_app
                    .emit(crate::ipc::events::UPDATE_PROGRESS, crate::updater::UpdateProgress { downloaded, total });
            },
            || {},
        )
        .await
        .map_err(|e| tr!("updates.failed", e))
}

/// Saves the notes for "Co nowego", runs the installer and restarts the app.
fn install_and_restart(
    app: &tauri::AppHandle,
    update: &tauri_plugin_updater::Update,
    bytes: &[u8],
) -> Result<(), String> {
    log::info!("update to {}", update.version);
    if let Err(e) = crate::updater::save_pending_notes(
        &crate::config::data_dir(),
        &update.version,
        update.body.as_deref().unwrap_or_default(),
    ) {
        log::warn!("update notes not saved: {e}");
    }
    update.install(bytes).map_err(|e| tr!("updates.failed", e))?;
    app.restart();
}

/// Downloads the new version (`update/progress` events), checks its signature, runs the
/// installer and restarts the app.
#[tauri::command]
pub async fn install_update(app: tauri::AppHandle) -> Result<(), String> {
    let update = find_update(&app).await?;
    let bytes = download(&app, &update).await?;
    install_and_restart(&app, &update, &bytes)
}

/// "Pobierz": downloads the new version and checks its signature, but installs nothing; returns
/// the version kept for `install_downloaded_update`.
#[tauri::command]
pub async fn download_update(app: tauri::AppHandle) -> Result<String, String> {
    let update = find_update(&app).await?;
    let bytes = download(&app, &update).await?;
    let version = update.version.clone();
    log::info!("update {version} downloaded");
    app.state::<AppState>().staged_update.put(&version, (update, bytes));
    Ok(version)
}

/// "Zainstaluj": installs the version downloaded by `download_update` and restarts the app.
#[tauri::command]
pub fn install_downloaded_update(app: tauri::AppHandle) -> Result<(), String> {
    let (_, (update, bytes)) = app.state::<AppState>().staged_update.take().ok_or(tr!("updates.not-downloaded"))?;
    install_and_restart(&app, &update, &bytes)
}

/// "Co nowego" at any time: every version's notes from the built-in CHANGELOG.md, newest first.
#[tauri::command]
pub fn release_history() -> Vec<crate::updater::ReleaseNotes> {
    crate::updater::changelog_sections(crate::updater::CHANGELOG)
}

/// "Co nowego": the notes of the version just installed by the updater, once.
#[tauri::command]
pub fn release_notes(app: tauri::AppHandle) -> Option<crate::updater::ReleaseNotes> {
    crate::updater::take_release_notes(&crate::config::data_dir(), &app.package_info().version.to_string())
}
