use super::data::{pick_open, pick_save, today};
use crate::cancel::CancelToken;
use crate::config::{McpServer, McpServerInput};
use crate::ipc::ProbeStatus;
use crate::sync::LockExt;
use crate::AppState;
use std::path::Path;
use tauri::{AppHandle, State};

fn not_found(id: &str) -> String {
    tr!("mcp.not-found", id)
}

fn require_name(input: &McpServerInput) -> Result<(), String> {
    if input.name.trim().is_empty() {
        return Err(tr!("mcp.name-required"));
    }
    Ok(())
}

#[tauri::command]
pub fn list_mcp_servers(state: State<'_, AppState>) -> Vec<McpServer> {
    state.settings.get().mcp_servers
}

#[tauri::command]
pub fn add_mcp_server(state: State<'_, AppState>, input: McpServerInput) -> Result<McpServer, String> {
    require_name(&input)?;
    let server = McpServer::from_input(uuid::Uuid::new_v4().to_string(), &input);
    state.settings.update(|s| s.mcp_servers.push(server.clone()))?;
    Ok(server)
}

#[tauri::command]
pub fn update_mcp_server(state: State<'_, AppState>, id: String, input: McpServerInput) -> Result<McpServer, String> {
    require_name(&input)?;
    if !state.settings.get().mcp_servers.iter().any(|x| x.id == id) {
        return Err(not_found(&id));
    }
    let next = McpServer::from_input(id.clone(), &input);
    state.settings.update(|s| {
        if let Some(server) = s.mcp_servers.iter_mut().find(|x| x.id == id) {
            *server = next.clone();
        }
    })?;
    Ok(next)
}

#[tauri::command]
pub fn delete_mcp_server(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let before = state.settings.get().mcp_servers;
    let gone = before.iter().find(|x| x.id == id).ok_or_else(|| not_found(&id))?;
    let left = state.settings.update(|s| s.mcp_servers.retain(|x| x.id != id))?.mcp_servers;
    // Its sign-in goes too, unless another entry uses the same address.
    if !gone.url.is_empty() && !left.iter().any(|s| s.url == gone.url) {
        crate::mcp_auth::forget(&gone.url);
    }
    Ok(())
}

/// Probes one server (payload may come from the dialog draft, without a real `id`).
#[tauri::command]
pub async fn test_mcp_server(input: McpServerInput) -> ProbeStatus {
    let server = McpServer::from_input(String::new(), &input);
    let r = crate::mcp::probe(&server).await;
    let remote = server.transport != "stdio" && !server.url.is_empty();
    ProbeStatus {
        ok: r.ok,
        message: r.message,
        needs_login: remote && !r.ok && crate::mcp_auth::needs_login(&server.url),
        signed_in: remote && crate::mcp_auth::signed_in(&server.url),
    }
}

/// The sign-in going on now (one at a time).
static LOGIN: std::sync::Mutex<Option<CancelToken>> = std::sync::Mutex::new(None);

/// "Zaloguj": opens the server's sign-in page in the browser and waits for the user to finish.
#[tauri::command]
pub async fn login_mcp_server(url: String) -> Result<(), String> {
    let cancel = CancelToken::new();
    if let Some(before) = LOGIN.lock_ok().replace(cancel.clone()) {
        before.cancel();
    }
    let open = |page: &str| {
        let page = crate::web::openable(page).ok_or(tr!("settings.http-only"))?;
        tauri_plugin_opener::open_url(page, None::<&str>).map_err(|e| e.to_string())
    };
    crate::mcp_auth::login(&url, open, &cancel).await
}

#[tauri::command]
pub fn cancel_mcp_login() {
    if let Some(login) = LOGIN.lock_ok().take() {
        login.cancel();
    }
}

#[tauri::command]
pub fn logout_mcp_server(url: String) {
    crate::mcp_auth::forget(&url);
}

/// A text file without the byte order mark some Windows editors put in front (JSON refuses it).
fn read_text(path: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| tr!("data.not-read", e))?;
    Ok(text.strip_prefix('\u{feff}').map(String::from).unwrap_or(text))
}

/// Saves the servers (`text` in the `mcpServers` format, written by the UI without variable
/// values) to a file the user picks; returns its path, `None` = dialog cancelled.
#[tauri::command]
pub async fn export_mcp_file(app: AppHandle, text: String) -> Result<Option<String>, String> {
    let name = format!("lLLM-mcp-{}.json", today().format("%Y-%m-%d"));
    let picked = pick_save(&app, tr!("mcp.export-title"), tr!("mcp.file-filter"), name).await;
    let Some(path) = picked else { return Ok(None) };
    std::fs::write(&path, text).map_err(|e| tr!("data.not-written", e))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

/// Text of a file the user picks, `None` = dialog cancelled. Nothing is saved here: the UI shows
/// the servers in its JSON editor first.
#[tauri::command]
pub async fn import_mcp_file(app: AppHandle) -> Result<Option<String>, String> {
    let picked = pick_open(&app, tr!("mcp.import-title"), tr!("mcp.file-filter")).await;
    picked.map(|path| read_text(&path)).transpose()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_read_without_its_byte_order_mark() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("mcp.json");
        std::fs::write(&path, "\u{feff}{\"mcpServers\": {}}").unwrap();
        assert_eq!(read_text(&path).unwrap(), "{\"mcpServers\": {}}");
        assert!(read_text(&dir.path().join("brak.json")).is_err());
    }
}
