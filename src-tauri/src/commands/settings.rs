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
    let mut kept = false;
    st.settings.update(|s| kept = keep_models(s, &settings, ids.clone())).map_err(|e| e.to_string())?;
    // The connection changed while the server answered: this list is not the current server's.
    if !kept {
        return Err(tr!("settings.connection-changed"));
    }
    Ok(ids)
}

/// A subtask runs on its parent reply's connection and generation settings (a profile switched
/// while the parent works does not move it); its own mode (agent, read-only…) stays.
pub fn keep_connection(mut child: AppSettings, parent: &AppSettings) -> AppSettings {
    child.api_base.clone_from(&parent.api_base);
    child.api_key.clone_from(&parent.api_key);
    child.context_length = parent.context_length;
    child.max_tokens = parent.max_tokens;
    child.temperature = parent.temperature;
    child.top_p = parent.top_p;
    child.min_p = parent.min_p;
    child.repetition_penalty = parent.repetition_penalty;
    child.seed = parent.seed;
    child.reasoning_effort.clone_from(&parent.reasoning_effort);
    child.model_efforts.clone_from(&parent.model_efforts);
    child
}

/// Saves the model list only when it came from the connection in use now (`asked` = the
/// settings it was asked with); returns whether it was saved.
fn keep_models(s: &mut AppSettings, asked: &AppSettings, ids: Vec<String>) -> bool {
    let same = s.api_base == asked.api_base && s.api_key == asked.api_key;
    if same {
        s.models = ids;
    }
    same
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

/// Context window of `model`: the setting, but never more than the server reports (cached).
pub async fn context_for(app: &AppHandle, model: &str) -> Option<u32> {
    let settings = app.state::<AppState>().settings.get();
    context_with(app, &settings, model).await
}

/// Context window of `model` on the connection of `settings` — the ones a running reply
/// What `model` can do for the UI (`capability::describe`): on the connection of `session_id`'s
/// chat, with `model_efforts` when the settings window edits them (unsaved), else the saved lists.
#[tauri::command]
pub fn model_capabilities(
    app: AppHandle,
    model: String,
    session_id: Option<String>,
    model_efforts: Option<Vec<crate::config::ModelEfforts>>,
) -> crate::capability::ModelCapabilities {
    let st = app.state::<AppState>();
    let settings = match session_id.as_deref() {
        Some(id) => crate::commands::chat::history::chat_settings(&st, id),
        None => st.settings.get(),
    };
    crate::capability::describe(&settings, model_efforts.as_deref(), &model, |part| {
        st.client.declined(&settings.api_base, &model, part)
    })
}

/// started with, so a profile switched meanwhile does not change its server.
pub async fn context_with(app: &AppHandle, settings: &AppSettings, model: &str) -> Option<u32> {
    let st = app.state::<AppState>();
    let set = settings.context_length;
    if let Some(known) = st.contexts.get(&settings.api_base, model, std::time::Instant::now()) {
        return crate::context::window(set, known);
    }
    // A failed question is not an answer: the server may be back for the next one.
    let Ok(found) = st.client.model_context(settings, model).await else {
        return crate::context::window(set, None);
    };
    st.contexts.put(&settings.api_base, model, found, std::time::Instant::now());
    crate::context::window(set, found)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_list_from_the_server_used_before_is_not_saved() {
        let asked = AppSettings { api_base: "http://a/v1".into(), api_key: "ka".into(), ..Default::default() };
        let mut now = AppSettings { api_base: "http://b/v1".into(), api_key: "kb".into(), ..Default::default() };
        now.models = vec!["B".into()];
        assert!(!keep_models(&mut now, &asked, vec!["A".into()]));
        assert_eq!(now.models, vec!["B".to_string()], "B's list stays");
        let mut same = asked.clone();
        assert!(keep_models(&mut same, &asked, vec!["A".into()]));
        assert_eq!(same.models, vec!["A".to_string()]);
        // Same address, another key (another profile on one server): not the same connection.
        let mut other_key = AppSettings { api_key: "inny".into(), ..asked.clone() };
        assert!(!keep_models(&mut other_key, &asked, vec!["A".into()]));
    }

    #[test]
    fn a_subtask_keeps_its_parents_connection_but_its_own_mode() {
        let parent = AppSettings {
            api_base: "http://a/v1".into(),
            api_key: "ka".into(),
            temperature: 0.3,
            reasoning_effort: "high".into(),
            context_length: 8192,
            agent_enabled: true,
            ..Default::default()
        };
        let child = AppSettings {
            api_base: "http://b/v1".into(),
            api_key: "kb".into(),
            agent_enabled: false,
            ..Default::default()
        };
        let kept = keep_connection(child, &parent);
        assert_eq!((kept.api_base.as_str(), kept.api_key.as_str()), ("http://a/v1", "ka"));
        assert_eq!((kept.temperature, kept.reasoning_effort.as_str(), kept.context_length), (0.3, "high", 8192));
        assert!(!kept.agent_enabled, "the subtask's own mode");
    }
}

/// The voluntary check of `model` on the active connection (`probe::run`); nothing is kept until
/// the user confirms a row (`set_model_check`).
#[tauri::command]
pub async fn probe_model(app: AppHandle, model: String) -> Vec<crate::probe::ProbeItem> {
    use crate::stream::{consume_stream_since, StreamOutcome};
    let st = app.state::<AppState>();
    let settings = st.settings.get();
    let client = st.client.clone();
    log::info!("checking the model {model}");
    crate::probe::run(&settings, &model, |request| {
        let (client, settings) = (client.clone(), settings.clone());
        async move {
            match client.start_chat_stream(&settings, request).await {
                Ok(res) => {
                    let read = consume_stream_since(
                        res.bytes_stream(),
                        &crate::cancel::CancelToken::new(),
                        std::time::Instant::now(),
                        |_| {},
                    )
                    .await;
                    match read {
                        Ok(StreamOutcome::Completed(reply)) | Ok(StreamOutcome::Cancelled(reply)) => Ok(reply),
                        Ok(StreamOutcome::Broken(_, why)) | Err(why) => Err((None, why)),
                    }
                }
                Err(crate::client::ClientError::Api { status, body }) => Err((Some(status), body)),
                Err(e) => Err((None, e.to_string())),
            }
        }
    })
    .await
}

/// Keeps (`works` set) or forgets the user's verdict about `part` of `model` on the active server.
#[tauri::command]
pub fn set_model_check(
    state: State<'_, AppState>,
    model: String,
    part: crate::probe::Part,
    works: Option<bool>,
) -> Result<AppSettings, String> {
    state.settings.update(|s| s.set_check(&model, part, works))
}

/// Forgets everything known about `model` on the active server: confirmed verdicts and what the
/// server refused in this run.
#[tauri::command]
pub fn forget_model_checks(state: State<'_, AppState>, model: String) -> Result<AppSettings, String> {
    let saved = state.settings.update(|s| s.forget_checks(&model))?;
    state.client.forget_declined(&saved.api_base, &model);
    Ok(saved)
}
