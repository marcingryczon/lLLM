use crate::config::{McpServer, McpServerInput};
use crate::ipc::ProbeStatus;
use crate::AppState;
use tauri::State;

fn not_found(id: &str) -> String {
    format!("Nie znaleziono serwera: {id}")
}

fn require_name(input: &McpServerInput) -> Result<(), String> {
    if input.name.trim().is_empty() {
        return Err("Nazwa serwera jest wymagana.".into());
    }
    Ok(())
}

#[tauri::command]
pub fn list_mcp_servers(state: State<'_, AppState>) -> Vec<McpServer> {
    state.settings.get().mcp_servers
}

#[tauri::command]
pub fn add_mcp_server(
    state: State<'_, AppState>,
    input: McpServerInput,
) -> Result<McpServer, String> {
    require_name(&input)?;
    let server = McpServer::from_input(uuid::Uuid::new_v4().to_string(), &input);
    state
        .settings
        .update(|s| s.mcp_servers.push(server.clone()))?;
    Ok(server)
}

#[tauri::command]
pub fn update_mcp_server(
    state: State<'_, AppState>,
    id: String,
    input: McpServerInput,
) -> Result<McpServer, String> {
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
    let before = state.settings.get().mcp_servers.len();
    let after = state
        .settings
        .update(|s| s.mcp_servers.retain(|x| x.id != id))?
        .mcp_servers
        .len();
    if after == before {
        return Err(not_found(&id));
    }
    Ok(())
}

/// Probes one server (payload may come from the dialog draft, without a real `id`).
#[tauri::command]
pub async fn test_mcp_server(input: McpServerInput) -> ProbeStatus {
    let server = McpServer::from_input(String::new(), &input);
    let r = crate::mcp::probe(&server).await;
    ProbeStatus {
        ok: r.ok,
        message: r.message,
    }
}
