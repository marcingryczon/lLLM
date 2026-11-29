//! MCP client for the agent: talks JSON-RPC to stdio MCP servers, lists their
//! tools and calls them. Connections live in a pool between messages.

use crate::agent::ToolExecutor;
use crate::client::{ToolFunctionSpec, ToolSpec};
use crate::config::McpServer;
use crate::tools::{ToolError, ToolOutcome};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::sync::Mutex;

const PROTOCOL_VERSION: &str = "2025-03-26";
/// First start may download the server (`npx -y …`).
const START_TIMEOUT: Duration = Duration::from_secs(60);
const LIST_TIMEOUT: Duration = Duration::from_secs(20);
const CALL_TIMEOUT: Duration = Duration::from_secs(120);

/// A tool offered by an MCP server.
#[derive(Debug, Clone, PartialEq)]
pub struct McpTool {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

struct Io {
    stdin: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
    next_id: u64,
}

/// One running stdio MCP server. Dropping the client kills the process.
pub struct McpClient {
    /// The configuration it was started with (a change means reconnect).
    pub server: McpServer,
    child: Mutex<Child>,
    io: Mutex<Io>,
}

impl McpClient {
    pub async fn connect(server: &McpServer) -> Result<Self, String> {
        let mut cmd = tokio::process::Command::from(crate::mcp::server_command(server));
        cmd.kill_on_drop(true);
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Nie można uruchomić „{}”: {e}", server.command))?;
        let stdin = child.stdin.take().ok_or("Brak wejścia procesu serwera.")?;
        let stdout = child.stdout.take().ok_or("Brak wyjścia procesu serwera.")?;
        let client = Self {
            server: server.clone(),
            child: Mutex::new(child),
            io: Mutex::new(Io { stdin, lines: BufReader::new(stdout).lines(), next_id: 1 }),
        };
        let init = json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": { "name": "lLLM", "version": env!("CARGO_PKG_VERSION") },
        });
        client
            .request("initialize", init, START_TIMEOUT)
            .await
            .map_err(|e| format!("Serwer „{}” nie odpowiedział na initialize: {e}", server.name))?;
        client.notify("notifications/initialized").await?;
        Ok(client)
    }

    /// `false` once the server process has exited.
    pub async fn is_alive(&self) -> bool {
        matches!(self.child.lock().await.try_wait(), Ok(None))
    }

    pub async fn list_tools(&self) -> Result<Vec<McpTool>, String> {
        let result = self.request("tools/list", json!({}), LIST_TIMEOUT).await?;
        Ok(result["tools"]
            .as_array()
            .map(|tools| {
                tools
                    .iter()
                    .filter_map(|t| {
                        Some(McpTool {
                            name: t["name"].as_str()?.to_string(),
                            description: t["description"].as_str().unwrap_or_default().to_string(),
                            input_schema: t
                                .get("inputSchema")
                                .cloned()
                                .unwrap_or_else(|| json!({ "type": "object" })),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    /// Calls a tool; MCP's `isError` becomes a failed outcome the model can read.
    pub async fn call_tool(&self, name: &str, arguments: Value) -> Result<ToolOutcome, String> {
        let result = self
            .request("tools/call", json!({ "name": name, "arguments": arguments }), CALL_TIMEOUT)
            .await?;
        let text = content_text(&result["content"]);
        Ok(if result["isError"].as_bool() == Some(true) {
            ToolOutcome::err(text)
        } else {
            ToolOutcome::ok(text)
        })
    }

    async fn notify(&self, method: &str) -> Result<(), String> {
        let mut io = self.io.lock().await;
        write_line(&mut io.stdin, &json!({ "jsonrpc": "2.0", "method": method })).await
    }

    /// Sends a request and waits for its response. Requests from the server in
    /// the meantime are answered ("method not found"), notifications ignored.
    async fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        let mut io = self.io.lock().await;
        let id = io.next_id;
        io.next_id += 1;
        let msg = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        write_line(&mut io.stdin, &msg).await?;
        let exchange = async {
            loop {
                let line = io
                    .lines
                    .next_line()
                    .await
                    .map_err(|e| format!("błąd odczytu: {e}"))?
                    .ok_or("serwer zakończył działanie")?;
                let Ok(msg) = serde_json::from_str::<Value>(line.trim()) else { continue };
                if msg.get("method").is_some() {
                    if let Some(server_id) = msg.get("id") {
                        let reply = json!({ "jsonrpc": "2.0", "id": server_id,
                            "error": { "code": -32601, "message": "Method not supported by lLLM" } });
                        write_line(&mut io.stdin, &reply).await?;
                    }
                    continue;
                }
                if msg["id"].as_u64() != Some(id) {
                    continue;
                }
                if let Some(err) = msg.get("error") {
                    return Err(err["message"].as_str().unwrap_or("błąd serwera").to_string());
                }
                return Ok(msg["result"].clone());
            }
        };
        tokio::time::timeout(timeout, exchange)
            .await
            .map_err(|_| format!("brak odpowiedzi na {method} w {} s", timeout.as_secs()))?
    }
}

async fn write_line(stdin: &mut ChildStdin, msg: &Value) -> Result<(), String> {
    let mut bytes = serde_json::to_vec(msg).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    stdin.write_all(&bytes).await.map_err(|e| format!("błąd zapisu do serwera: {e}"))?;
    stdin.flush().await.map_err(|e| format!("błąd zapisu do serwera: {e}"))
}

/// MCP result content as text for the model (non-text parts are named, not inlined).
fn content_text(content: &Value) -> String {
    content
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|c| match c["type"].as_str() {
                    Some("text") => c["text"].as_str().unwrap_or_default().to_string(),
                    Some("image") => format!("[obraz {}]", c["mimeType"].as_str().unwrap_or("")),
                    Some("audio") => "[dźwięk]".into(),
                    Some("resource") => format!("[zasób {}]", c["resource"]["uri"].as_str().unwrap_or("")),
                    Some(other) => format!("[{other}]"),
                    None => String::new(),
                })
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

impl Drop for McpClient {
    /// `npx`/`uvx` run through `cmd /c` on Windows: killing `cmd.exe` alone
    /// (what `kill_on_drop` does) would orphan the real server, so kill the tree.
    fn drop(&mut self) {
        #[cfg(windows)]
        if let Some(pid) = self.child.get_mut().id() {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let _ = std::process::Command::new("taskkill")
                .args(["/T", "/F", "/PID", &pid.to_string()])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        }
    }
}

/// A tool's input schema as strict servers accept it: always `"type": "object"`.
fn object_schema(schema: Value) -> Value {
    match schema {
        Value::Object(mut map) => {
            map.entry("type").or_insert_with(|| json!("object"));
            map.entry("properties").or_insert_with(|| json!({}));
            Value::Object(map)
        }
        _ => json!({ "type": "object", "properties": {} }),
    }
}

/// Function name shown to the model: `mcp__<server>__<tool>`, only `[A-Za-z0-9_-]`, max 64 chars.
pub fn exposed_name(server: &str, tool: &str) -> String {
    let clean = |s: &str| -> String {
        s.chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect()
    };
    let mut name = format!("mcp__{}__{}", clean(server), clean(tool));
    name.truncate(64);
    name
}

/// An MCP tool as offered to the model, with the connection that serves it.
#[derive(Clone)]
pub struct McpRoute {
    pub exposed: String,
    pub server_name: String,
    pub tool: McpTool,
    pub client: Arc<McpClient>,
}

/// Running MCP servers, kept between messages (keyed by server id).
#[derive(Default)]
pub struct McpPool {
    clients: Mutex<HashMap<String, Arc<McpClient>>>,
}

impl McpPool {
    /// Tools of all configured servers. Servers that cannot be used are listed
    /// in the second value (Polish, for the UI) instead of disappearing silently.
    pub async fn tools(&self, servers: &[McpServer]) -> (Vec<McpRoute>, Vec<String>) {
        let mut clients = self.clients.lock().await;
        clients.retain(|id, _| servers.iter().any(|s| &s.id == id));
        let mut routes = Vec::new();
        let mut problems = Vec::new();
        for server in servers {
            if server.transport != "stdio" {
                problems.push(format!(
                    "„{}”: transport SSE nie jest jeszcze obsługiwany w trybie agenta.",
                    server.name
                ));
                continue;
            }
            let reusable = match clients.get(&server.id) {
                Some(c) if c.server == *server && c.is_alive().await => Some(c.clone()),
                _ => None,
            };
            let client = match reusable {
                Some(c) => c,
                None => match McpClient::connect(server).await {
                    Ok(c) => {
                        let c = Arc::new(c);
                        clients.insert(server.id.clone(), c.clone());
                        c
                    }
                    Err(e) => {
                        clients.remove(&server.id);
                        problems.push(format!("„{}”: {e}", server.name));
                        continue;
                    }
                },
            };
            match client.list_tools().await {
                Ok(tools) => routes.extend(tools.into_iter().map(|tool| McpRoute {
                    exposed: exposed_name(&server.name, &tool.name),
                    server_name: server.name.clone(),
                    tool,
                    client: client.clone(),
                })),
                Err(e) => problems.push(format!("„{}”: {e}", server.name)),
            }
        }
        (routes, problems)
    }

    /// Stops every server (app exit).
    pub async fn shutdown(&self) {
        self.clients.lock().await.clear();
    }
}

/// Built-in tools plus the MCP tools available for this agent run.
pub struct AgentTools {
    routes: Vec<McpRoute>,
}

impl AgentTools {
    pub fn new(routes: Vec<McpRoute>) -> Self {
        Self { routes }
    }
}

impl ToolExecutor for AgentTools {
    fn specs(&self) -> Vec<ToolSpec> {
        let mut specs = crate::tools::tool_specs();
        specs.extend(self.routes.iter().map(|r| ToolSpec {
            r#type: "function".into(),
            function: ToolFunctionSpec {
                name: r.exposed.clone(),
                description: Some(format!("[MCP: {}] {}", r.server_name, r.tool.description)),
                parameters: object_schema(r.tool.input_schema.clone()),
            },
        }));
        specs
    }

    async fn exec(&self, name: &str, args: &Value) -> Result<ToolOutcome, ToolError> {
        match self.routes.iter().find(|r| r.exposed == name) {
            Some(route) => Ok(route
                .client
                .call_tool(&route.tool.name, args.clone())
                .await
                .unwrap_or_else(|e| ToolOutcome::err(format!("Serwer MCP „{}”: {e}", route.server_name)))),
            None => crate::tools::execute(name, args),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    const FAKE_SERVER: &str = r#"
const rl = require('readline').createInterface({ input: process.stdin });
const send = m => process.stdout.write(JSON.stringify(m) + '\n');
let pendingEcho = null;
rl.on('line', line => {
  let m; try { m = JSON.parse(line); } catch { return; }
  if (m.method === 'initialize') return send({ jsonrpc: '2.0', id: m.id, result: {
    protocolVersion: m.params.protocolVersion, capabilities: { tools: {} }, serverInfo: { name: 'fake', version: '1' } } });
  if (m.method === 'tools/list') return send({ jsonrpc: '2.0', id: m.id, result: { tools: [
    { name: 'echo', description: 'Zwraca tekst', inputSchema: { type: 'object', properties: { text: { type: 'string' } }, required: ['text'] } },
    { name: 'fail', description: 'Zawsze błąd', inputSchema: { type: 'object' } } ] } });
  if (m.method === 'tools/call') {
    if (m.params.name === 'echo') { pendingEcho = m; return send({ jsonrpc: '2.0', id: 'srv-1', method: 'roots/list' }); }
    return send({ jsonrpc: '2.0', id: m.id, result: { content: [{ type: 'text', text: 'boom' }], isError: true } });
  }
  if (m.id === 'srv-1' && pendingEcho) {
    const e = pendingEcho; pendingEcho = null;
    return send({ jsonrpc: '2.0', id: e.id, result: { content: [
      { type: 'text', text: 'echo: ' + e.params.arguments.text }, { type: 'image', data: '', mimeType: 'image/png' } ] } });
  }
});
"#;

    fn find_node() -> Option<String> {
        let path = std::env::var_os("PATH")?;
        std::env::split_paths(&path).find_map(|dir| {
            ["node.exe", "node"]
                .iter()
                .map(|n| dir.join(n))
                .find(|p| p.is_file())
                .map(|p| p.to_string_lossy().to_string())
        })
    }

    /// A stdio server config running the fake script; `None` when node is missing.
    fn fake_server(name: &str) -> Option<(TempDir, McpServer)> {
        let Some(node) = find_node() else {
            eprintln!("node not on PATH — skipping MCP client test");
            return None;
        };
        let dir = TempDir::new().unwrap();
        let script = dir.path().join("fake_mcp.js");
        std::fs::write(&script, FAKE_SERVER).unwrap();
        let server = McpServer {
            id: format!("id-{name}"),
            name: name.into(),
            transport: "stdio".into(),
            command: node,
            args: vec![script.to_string_lossy().to_string()],
            url: String::new(),
        };
        Some((dir, server))
    }

    #[tokio::test]
    async fn connects_lists_and_calls_tools_over_stdio() {
        let Some((_dir, server)) = fake_server("fake") else { return };
        let client = McpClient::connect(&server).await.expect("connect");
        let tools = client.list_tools().await.unwrap();
        let names: Vec<_> = tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["echo", "fail"]);
        assert_eq!(tools[0].input_schema["required"][0], "text");

        // The server asks the client something mid-call; the client must answer.
        let out = client.call_tool("echo", json!({ "text": "hej" })).await.unwrap();
        assert!(out.ok, "{}", out.message);
        assert!(out.message.contains("echo: hej"), "{}", out.message);
        assert!(out.message.contains("[obraz"), "{}", out.message);

        let bad = client.call_tool("fail", json!({})).await.unwrap();
        assert!(!bad.ok);
        assert_eq!(bad.message, "boom");
    }

    #[tokio::test]
    async fn a_server_that_does_not_speak_mcp_is_reported() {
        let server = McpServer {
            id: "x".into(),
            name: "zly".into(),
            transport: "stdio".into(),
            command: "nie-ma-takiego-programu-lllm".into(),
            args: vec![],
            url: String::new(),
        };
        let err = McpClient::connect(&server).await.err().expect("must fail");
        assert!(!err.is_empty());
    }

    #[test]
    fn mcp_schemas_without_a_type_become_objects() {
        assert_eq!(object_schema(json!({})), json!({ "type": "object", "properties": {} }));
        assert_eq!(object_schema(json!(null)), json!({ "type": "object", "properties": {} }));
        let full = json!({ "type": "object", "properties": { "a": { "type": "string" } } });
        assert_eq!(object_schema(full.clone()), full);
        let untyped = json!({ "properties": { "a": { "type": "string" } } });
        assert_eq!(object_schema(untyped)["type"], "object");
    }

    #[test]
    fn exposed_names_are_valid_function_names() {
        assert_eq!(exposed_name("filesystem", "read_file"), "mcp__filesystem__read_file");
        assert_eq!(exposed_name("Mój serwer!", "read file"), "mcp__M_j_serwer___read_file");
        let long = exposed_name(&"s".repeat(50), &"t".repeat(50));
        assert!(long.len() <= 64);
        assert!(long.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
    }

    #[tokio::test]
    async fn pool_reuses_live_connections_and_reconnects_after_a_config_change() {
        let Some((_dir, server)) = fake_server("fake") else { return };
        let pool = McpPool::default();
        let (first, problems) = pool.tools(std::slice::from_ref(&server)).await;
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(first.len(), 2);
        let (again, _) = pool.tools(std::slice::from_ref(&server)).await;
        assert!(Arc::ptr_eq(&first[0].client, &again[0].client), "live connection is reused");

        let mut changed = server.clone();
        changed.args.push("--inny-argument".into());
        let (after, _) = pool.tools(&[changed]).await;
        assert!(!Arc::ptr_eq(&first[0].client, &after[0].client), "config change reconnects");
    }

    #[tokio::test]
    async fn sse_servers_are_reported_not_silently_dropped() {
        let sse = McpServer {
            id: "s".into(),
            name: "github".into(),
            transport: "sse".into(),
            command: String::new(),
            args: vec![],
            url: "http://127.0.0.1:1/sse".into(),
        };
        let (routes, problems) = McpPool::default().tools(&[sse]).await;
        assert!(routes.is_empty());
        assert!(problems[0].contains("github") && problems[0].contains("SSE"), "{problems:?}");
    }

    #[tokio::test]
    async fn agent_tools_route_mcp_calls_and_keep_local_tools() {
        let Some((_dir, server)) = fake_server("fake") else { return };
        let pool = McpPool::default();
        let (routes, _) = pool.tools(&[server]).await;
        let tools = AgentTools::new(routes);
        let names: Vec<String> = tools.specs().into_iter().map(|s| s.function.name).collect();
        assert!(names.contains(&"get_local_time".to_string()));
        assert!(names.contains(&"mcp__fake__echo".to_string()));

        let out = tools.exec("mcp__fake__echo", &json!({ "text": "x" })).await.unwrap();
        assert!(out.ok && out.message.contains("echo: x"), "{}", out.message);
        assert!(tools.exec("get_local_time", &json!({})).await.unwrap().ok);
    }
}
