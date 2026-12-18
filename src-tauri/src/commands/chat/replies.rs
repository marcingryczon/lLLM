//! What can be done with stored replies: file changes, versions, rewinding; attachments.

use super::*;

/// "Pokaż zmiany": what an agent reply changed in each file (backup against the disk now).
#[tauri::command]
pub async fn checkpoint_changes(
    app: AppHandle,
    session_id: String,
    checkpoint_id: String,
) -> Result<Vec<crate::diff::FileChange>, String> {
    crate::commands::in_background(move || app.state::<AppState>().db.checkpoint_changes(&session_id, &checkpoint_id))
        .await?
}

/// "Cofnij" on one hunk in "Pokaż zmiany"; returns the file's changes now.
#[tauri::command]
pub async fn revert_hunk(
    app: AppHandle,
    session_id: String,
    checkpoint_id: String,
    path: String,
    header: String,
    force: bool,
) -> Result<crate::diff::FileChange, String> {
    crate::commands::in_background(move || {
        app.state::<AppState>().db.revert_hunk(&session_id, &checkpoint_id, &path, &header, force)
    })
    .await?
}

/// "Cofnij plik" in "Pokaż zmiany": one file as it was before the reply.
#[tauri::command]
pub async fn revert_file(
    app: AppHandle,
    session_id: String,
    checkpoint_id: String,
    path: String,
    force: bool,
) -> Result<crate::diff::FileChange, String> {
    crate::commands::in_background(move || {
        app.state::<AppState>().db.revert_file(&session_id, &checkpoint_id, &path, force)
    })
    .await?
}

/// "Cofnij zmiany plików": puts back the files an agent reply changed; files changed later stay
/// unless listed in `force` (see `undo::RestoreReport`).
#[tauri::command]
pub async fn restore_checkpoint(
    app: AppHandle,
    session_id: String,
    checkpoint_id: String,
    force: Vec<String>,
) -> Result<crate::undo::RestoreReport, String> {
    let report = crate::commands::in_background(move || {
        app.state::<AppState>().db.restore_checkpoint(&session_id, &checkpoint_id, &force)
    })
    .await??;
    log::info!(
        "agent changes reverted: {} files, {} left (changed later), {} failed",
        report.restored.len(),
        report.conflicts.len(),
        report.failed.len()
    );
    Ok(report)
}

/// Prepares "Ponów" / edit: optionally replaces the message's text, then removes
/// everything after it. The next `chat_*` call with `regenerate` answers it again.
#[tauri::command]
pub fn rewind_session(
    state: State<'_, AppState>,
    session_id: String,
    message_id: i64,
    content: Option<String>,
) -> Result<(), String> {
    match content {
        // Edited question: old replies no longer answer it.
        Some(text) => {
            state.db.set_content(&session_id, message_id, &text).map_err(|e| e.0)?;
            state.db.drop_versions_from(&session_id, message_id).map_err(|e| e.0)?;
        }
        // "Ponów": the current reply stays available as a version ("‹ 1/2 ›"), in one step with
        // its removal; it comes back when the new one never arrives (`Db::bring_back_reply`).
        None => return state.db.rewind_for_retry(&session_id, message_id).map_err(|e| e.0),
    }
    state.db.truncate_after(&session_id, message_id).map_err(|e| e.0)
}

/// Versions of the reply to the last question (`None` when there is only one).
#[tauri::command]
pub fn reply_versions(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Option<crate::db::VersionInfo>, String> {
    state.db.reply_versions(&session_id).map_err(|e| e.0)
}

/// Shows version `index` (1-based) of the last reply instead of the current one.
#[tauri::command]
pub fn switch_reply_version(
    state: State<'_, AppState>,
    session_id: String,
    index: i64,
) -> Result<Option<String>, String> {
    state.db.switch_reply_version(&session_id, index).map_err(|e| e.0)
}

/// Every version of the last reply, for "Pokaż wersje obok siebie".
#[tauri::command]
pub fn reply_version_list(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Vec<crate::db::ReplyVersion>, String> {
    state.db.reply_version_list(&session_id).map_err(|e| e.0)
}

/// Checks a file picked in the composer (what the model will get, or why it cannot be used).
/// Runs on a blocking thread: PDF/spreadsheet parsing can take a while.
#[tauri::command]
pub async fn inspect_attachment(
    app: AppHandle,
    input: AttachmentInput,
    model: String,
) -> Result<AttachmentCheck, String> {
    let context = crate::commands::settings::context_for(&app, &model).await;
    crate::commands::in_background(move || {
        let mut file = [prepare_input(&input)?];
        crate::knowledge::mark_long(&mut file, 0, context);
        Ok(file[0].check())
    })
    .await?
}

/// A stored image attachment as a `data:` URL (thumbnail in the history).
#[tauri::command]
pub async fn attachment_image(app: AppHandle, id: i64) -> Result<Option<String>, String> {
    crate::commands::in_background(move || app.state::<AppState>().db.attachment_image(id).map_err(|e| e.0)).await?
}
