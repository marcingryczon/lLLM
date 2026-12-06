//! Settings tab "Dane": export/import through native file dialogs and the daily database copy.

use crate::backup::{self, BackupInfo, ImportParts, ImportReport};
use crate::config::data_dir;
use crate::AppState;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

fn backup_dir() -> std::path::PathBuf {
    data_dir().join(backup::BACKUP_DIR)
}

fn today() -> chrono::NaiveDate {
    chrono::Local::now().date_naive()
}

/// Saves everything to a JSON file the user picks; `None` = dialog cancelled.
#[tauri::command]
pub async fn export_data(app: AppHandle) -> Result<Option<String>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("Eksportuj dane lLLM")
        .add_filter("Kopia lLLM (JSON)", &["json"])
        .set_file_name(format!("lLLM-{}.json", today().format("%Y-%m-%d")))
        .save_file(move |picked| {
            let _ = tx.send(picked);
        });
    let Some(path) = rx.await.ok().flatten().and_then(|p| p.into_path().ok()) else { return Ok(None) };
    let st = app.state::<AppState>();
    let now = chrono::Utc::now().timestamp_millis();
    let file = backup::export(&st.db, &st.settings.get(), &st.memory.list(), env!("CARGO_PKG_VERSION"), now)?;
    let bytes = serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())?;
    std::fs::write(&path, bytes).map_err(|e| format!("Nie można zapisać pliku: {e}"))?;
    log::info!("eksport danych: {} rozmów", file.sessions.len());
    Ok(Some(path.to_string_lossy().into_owned()))
}

/// Reads a file the user picks and adds the chosen parts; `None` = dialog cancelled.
#[tauri::command]
pub async fn import_data(app: AppHandle, parts: ImportParts) -> Result<Option<ImportReport>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("Importuj dane lLLM")
        .add_filter("Kopia lLLM (JSON)", &["json"])
        .pick_file(move |picked| {
            let _ = tx.send(picked);
        });
    let Some(path) = rx.await.ok().flatten().and_then(|p| p.into_path().ok()) else { return Ok(None) };
    let text = std::fs::read_to_string(&path).map_err(|e| format!("Nie można odczytać pliku: {e}"))?;
    let file = backup::parse(&text)?;
    let st = app.state::<AppState>();
    let mut report = ImportReport::default();
    if parts.sessions {
        (report.sessions, report.sessions_skipped, report.messages) = backup::import_sessions(&st.db, &file.sessions)?;
    }
    if parts.memory {
        (report.memory, report.memory_skipped) = backup::import_memory(&st.memory, &file.memory);
    }
    if let (true, Some(imported)) = (parts.settings, file.settings) {
        let current = st.settings.get();
        st.settings.update(|s| *s = backup::keep_secrets(imported, &current))?;
        report.settings = true;
    }
    log::info!("import danych: {} rozmów, {} pominiętych", report.sessions, report.sessions_skipped);
    Ok(Some(report))
}

#[tauri::command]
pub fn backup_info() -> BackupInfo {
    backup::info(&backup_dir())
}

/// "Utwórz kopię teraz".
#[tauri::command]
pub fn backup_now(state: State<'_, AppState>) -> Result<BackupInfo, String> {
    backup::backup_now(&state.db, &backup_dir(), today(), state.settings.get().db_backup_keep)?;
    Ok(backup::info(&backup_dir()))
}

#[tauri::command]
pub fn open_backup_folder() -> Result<(), String> {
    let dir = backup_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Nie można utworzyć folderu kopii: {e}"))?;
    tauri_plugin_opener::open_path(dir, None::<&str>).map_err(|e| e.to_string())
}

/// At start (in the background): today's copy when the switch is on and there is none yet.
pub fn daily_backup_at_start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let st = app.state::<AppState>();
        let settings = st.settings.get();
        if !settings.db_backup {
            return;
        }
        match backup::daily_backup(&st.db, &backup_dir(), today(), settings.db_backup_keep) {
            Ok(Some(path)) => log::info!("kopia bazy: {}", path.display()),
            Ok(None) => {}
            Err(e) => log::warn!("kopia bazy nie powiodła się: {e}"),
        }
    });
}
