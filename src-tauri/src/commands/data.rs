//! Settings tab "Dane": export/import through native file dialogs and ZIP copies of the database.

use crate::backup::{self, BackupInfo, ImportParts, ImportReport};
use crate::config::data_dir;
use crate::AppState;
use std::path::PathBuf;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

fn backup_dir(settings: &crate::config::AppSettings) -> PathBuf {
    backup::copy_dir(settings, &data_dir())
}

fn now() -> chrono::NaiveDateTime {
    chrono::Local::now().naive_local()
}

pub(super) fn today() -> chrono::NaiveDate {
    chrono::Local::now().date_naive()
}

/// Native "save as" dialog for a JSON file; `None` = cancelled.
pub(super) async fn pick_save(app: &AppHandle, title: String, filter: String, name: String) -> Option<PathBuf> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().set_title(title).add_filter(filter, &["json"]).set_file_name(name).save_file(move |picked| {
        let _ = tx.send(picked);
    });
    rx.await.ok().flatten().and_then(|p| p.into_path().ok())
}

/// Native "open" dialog for a JSON file; `None` = cancelled.
pub(super) async fn pick_open(app: &AppHandle, title: String, filter: String) -> Option<PathBuf> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().set_title(title).add_filter(filter, &["json"]).pick_file(move |picked| {
        let _ = tx.send(picked);
    });
    rx.await.ok().flatten().and_then(|p| p.into_path().ok())
}

/// Saves everything to a JSON file the user picks; `None` = dialog cancelled.
#[tauri::command]
pub async fn export_data(app: AppHandle) -> Result<Option<String>, String> {
    let name = format!("lLLM-{}.json", today().format("%Y-%m-%d"));
    let picked = pick_save(&app, tr!("data.export-title"), tr!("data.file-filter"), name).await;
    let Some(path) = picked else { return Ok(None) };
    let st = app.state::<AppState>();
    let now = chrono::Utc::now().timestamp_millis();
    let file = backup::export(&st.db, &st.settings.get(), &st.memory.list(), env!("CARGO_PKG_VERSION"), now)?;
    let bytes = serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())?;
    std::fs::write(&path, bytes).map_err(|e| tr!("data.not-written", e))?;
    log::info!("data export: {} sessions", file.sessions.len());
    Ok(Some(path.to_string_lossy().into_owned()))
}

/// Reads a file the user picks and adds the chosen parts; `None` = dialog cancelled.
#[tauri::command]
pub async fn import_data(app: AppHandle, parts: ImportParts) -> Result<Option<ImportReport>, String> {
    let picked = pick_open(&app, tr!("data.import-title"), tr!("data.file-filter")).await;
    let Some(path) = picked else { return Ok(None) };
    let text = std::fs::read_to_string(&path).map_err(|e| tr!("data.not-read", e))?;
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
    log::info!("data import: {} sessions, {} skipped", report.sessions, report.sessions_skipped);
    Ok(Some(report))
}

#[tauri::command]
pub fn backup_info(state: State<'_, AppState>) -> BackupInfo {
    backup::info(&backup_dir(&state.settings.get()))
}

/// "Utwórz kopię teraz" (also the only way in the "Jednorazowo" mode).
#[tauri::command]
pub async fn backup_now(app: AppHandle) -> Result<BackupInfo, String> {
    super::in_background(move || {
        let state = app.state::<AppState>();
        let settings = state.settings.get();
        let dir = backup_dir(&settings);
        let path = backup::backup_now(&state.db, &dir, now(), settings.db_backup_keep)?;
        log::info!("backup: {}", path.display());
        Ok(backup::info(&dir))
    })
    .await?
}

#[tauri::command]
pub fn open_backup_folder(state: State<'_, AppState>) -> Result<(), String> {
    let dir = backup_dir(&state.settings.get());
    std::fs::create_dir_all(&dir).map_err(|e| tr!("backup.no-folder", e))?;
    tauri_plugin_opener::open_path(dir, None::<&str>).map_err(|e| e.to_string())
}

/// How often the background thread looks whether a copy is due.
const CHECK_EVERY: std::time::Duration = std::time::Duration::from_secs(60);

/// Automatic copies (cyclic mode): checked at start and then every minute, so a changed
/// setting takes effect without a restart; the newest copy in the folder says when the last one was.
pub fn backup_scheduler(app: &AppHandle) {
    let app = app.clone();
    let mut checks = 0u64;
    std::thread::spawn(move || loop {
        let st = app.state::<AppState>();
        // Housekeeping, never right at start: room of deleted chats every minute (cheap when there
        // is none), old file backups once an hour.
        if checks > 0 {
            let now = chrono::Utc::now().timestamp_millis();
            let done = if checks % 60 == 1 {
                st.db.tidy(now)
            } else {
                st.db.give_room_back(now).map(|freed_bytes| crate::db::Tidied { freed_bytes, ..Default::default() })
            };
            match done {
                Ok(d) if d != crate::db::Tidied::default() => {
                    log::info!(
                        "database tidied: {} file backups removed, {} MB freed",
                        d.checkpoints,
                        d.freed_bytes >> 20
                    )
                }
                Ok(_) => {}
                Err(e) => log::warn!("database tidying failed: {e}"),
            }
        }
        checks += 1;
        let settings = st.settings.get();
        let dir = backup_dir(&settings);
        if backup::is_due(&settings, backup::info(&dir).last_ms, chrono::Utc::now().timestamp_millis()) {
            match backup::backup_now(&st.db, &dir, now(), settings.db_backup_keep) {
                Ok(path) => log::info!("backup: {}", path.display()),
                // Not again every minute: a failing folder is retried after the next interval check.
                Err(e) => {
                    log::warn!("backup failed: {e}");
                    std::thread::sleep(CHECK_EVERY * 59);
                }
            }
        }
        std::thread::sleep(CHECK_EVERY);
    });
}

/// Folders an older build of this one left data in (see `legacy`), for `legacy_data`.
fn legacy_candidates() -> Vec<PathBuf> {
    let at = crate::config::data_location();
    crate::legacy::candidates(&crate::config::install_dir(), at.source, &at.dir)
}

/// An older data folder (inside the crate's `target`) to offer for import, while the data folder
/// holds no conversation yet; `None` almost always (installs never have one).
#[tauri::command]
pub async fn legacy_data() -> Result<Option<crate::legacy::LegacyData>, String> {
    super::in_background(|| crate::legacy::find(&data_dir(), &legacy_candidates())).await
}

/// Imports `path` (one of `legacy_data`'s folders, nothing else) on the next start. True = the
/// app restarts now; false = a development build (`tauri dev` would end with it): start it again.
#[tauri::command]
pub fn import_legacy_data(app: AppHandle, path: String) -> Result<bool, String> {
    let from = PathBuf::from(&path);
    if !legacy_candidates().contains(&from) {
        return Err(crate::tr!("legacy.not-offered"));
    }
    crate::legacy::request(&data_dir(), &from).map_err(|e| e.to_string())?;
    if cfg!(debug_assertions) {
        return Ok(false);
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    std::process::Command::new(exe).arg(crate::single::AFTER_RESTART).spawn().map_err(|e| e.to_string())?;
    log::info!("restarting to import older data");
    app.exit(0);
    Ok(true)
}

/// „Przywróć z kopii”: what the ZIP copy holds. `path` = a copy picked before; `None` = the user
/// picks one (from the copies folder); `Ok(None)` = dialog cancelled.
#[tauri::command]
pub async fn inspect_backup_copy(
    app: AppHandle,
    path: Option<String>,
) -> Result<Option<crate::restore::CopyInfo>, String> {
    let zip = match path {
        Some(path) => PathBuf::from(path),
        None => {
            let (tx, rx) = tokio::sync::oneshot::channel();
            let dir = backup_dir(&app.state::<AppState>().settings.get());
            app.dialog()
                .file()
                .set_title(tr!("restore.pick-title"))
                .add_filter(tr!("restore.file-filter"), &["zip"])
                .set_directory(dir)
                .pick_file(move |picked| {
                    let _ = tx.send(picked);
                });
            let Some(zip) = rx.await.ok().flatten().and_then(|p| p.into_path().ok()) else { return Ok(None) };
            zip
        }
    };
    super::in_background(move || crate::restore::inspect(&zip, &data_dir())).await?.map(Some)
}

/// The user confirmed: the copy is unpacked and checked now, swapped in at the next start, and a
/// release build starts again at once (`false` = a debug build: start it again by hand).
#[tauri::command]
pub async fn restore_backup_copy(app: AppHandle, path: String) -> Result<bool, String> {
    let zip = PathBuf::from(path);
    let info = super::in_background(move || crate::restore::request(&zip, &data_dir())).await??;
    log::info!("restoring a copy with {} sessions at the next start", info.sessions);
    if cfg!(debug_assertions) {
        return Ok(false);
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    std::process::Command::new(exe).arg(crate::single::AFTER_RESTART).spawn().map_err(|e| e.to_string())?;
    app.exit(0);
    Ok(true)
}
