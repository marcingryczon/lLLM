//! MCP client for the agent: talks JSON-RPC to MCP servers — local processes (stdio)
//! or remote endpoints (Streamable HTTP, legacy HTTP+SSE) — lists their tools and calls them.
//! Connections live in a pool between messages.

use crate::agent::ToolExecutor;
use crate::client::{ToolFunctionSpec, ToolSpec};
use crate::config::McpServer;
use crate::sync::LockExt;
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
    /// The server marked it `annotations.readOnlyHint: true`: it only looks, so a read-only chat
    /// (and its subtasks) may use it. A tool without the mark stays refused there.
    pub read_only: bool,
}

struct Io {
    stdin: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
    next_id: u64,
}

/// Streamable HTTP: every JSON-RPC message is a `POST`; the reply is JSON or an SSE stream.
struct Http {
    http: reqwest::Client,
    url: String,
    /// `Mcp-Session-Id` given by the server on `initialize`.
    session: std::sync::Mutex<Option<String>>,
    next_id: std::sync::atomic::AtomicU64,
}

// One per connected server: the variants' size difference does not matter.
#[allow(clippy::large_enum_variant)]
enum Transport {
    Stdio { child: Mutex<Child>, io: Mutex<Io> },
    Http(Http),
    Sse(Sse),
}

/// One connected MCP server. Dropping a stdio client kills the process.
pub struct McpClient {
    /// The configuration it was started with (a change means reconnect).
    pub server: McpServer,
    transport: Transport,
    /// `tools/list` result: asked once per connection (a reconnect starts with an empty cache).
    tools: std::sync::Mutex<Option<Vec<McpTool>>>,
}

impl McpClient {
    pub async fn connect(server: &McpServer) -> Result<Self, String> {
        let client = match server.transport.as_str() {
            "http" => Self::open_http(server)?,
            "stdio" => Self::spawn_stdio(server)?,
            "sse" => Self {
                server: server.clone(),
                tools: Default::default(),
                transport: Transport::Sse(Sse::open(&server.url).await?),
            },
            other => return Err(tr!("mcp.agent-transport", other)),
        };
        let init = json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": { "name": "lLLM", "version": env!("CARGO_PKG_VERSION") },
        });
        client
            .request("initialize", init, START_TIMEOUT)
            .await
            .map_err(|e| tr!("mcp.no-initialize", name = server.name, e))?;
        client.notify("notifications/initialized").await?;
        Ok(client)
    }

    fn open_http(server: &McpServer) -> Result<Self, String> {
        let http = reqwest::ClientBuilder::new()
            .no_proxy()
            .connect_timeout(crate::client::CONNECT_TIMEOUT)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            server: server.clone(),
            tools: Default::default(),
            transport: Transport::Http(Http {
                http,
                url: server.url.trim().to_string(),
                session: Default::default(),
                next_id: std::sync::atomic::AtomicU64::new(1),
            }),
        })
    }

    fn spawn_stdio(server: &McpServer) -> Result<Self, String> {
        let mut cmd = tokio::process::Command::from(crate::mcp::server_command(server));
        cmd.kill_on_drop(true);
        let mut child = cmd.spawn().map_err(|e| tr!("mcp.cannot-run", command = server.command, e))?;
        let stdin = child.stdin.take().ok_or(tr!("mcp.no-stdin"))?;
        let stdout = child.stdout.take().ok_or(tr!("mcp.no-stdout"))?;
        Ok(Self {
            server: server.clone(),
            tools: Default::default(),
            transport: Transport::Stdio {
                child: Mutex::new(child),
                io: Mutex::new(Io { stdin, lines: BufReader::new(stdout).lines(), next_id: 1 }),
            },
        })
    }

    /// `false` once a stdio server process has exited (HTTP servers are assumed up).
    pub async fn is_alive(&self) -> bool {
        match &self.transport {
            Transport::Stdio { child, .. } => matches!(child.lock().await.try_wait(), Ok(None)),
            Transport::Http(_) => true,
            Transport::Sse(s) => s.alive.load(std::sync::atomic::Ordering::Relaxed),
        }
    }

    pub async fn list_tools(&self) -> Result<Vec<McpTool>, String> {
        if let Some(cached) = self.tools.lock_ok().clone() {
            return Ok(cached);
        }
        let tools = self.fetch_tools().await?;
        *self.tools.lock_ok() = Some(tools.clone());
        Ok(tools)
    }

    async fn fetch_tools(&self) -> Result<Vec<McpTool>, String> {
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
                            input_schema: t.get("inputSchema").cloned().unwrap_or_else(|| json!({ "type": "object" })),
                            read_only: t["annotations"]["readOnlyHint"].as_bool() == Some(true)
                                && t["annotations"]["destructiveHint"].as_bool() != Some(true),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    /// Calls a tool; MCP's `isError` becomes a failed outcome the model can read.
    pub async fn call_tool(&self, name: &str, arguments: Value) -> Result<ToolOutcome, String> {
        let result = self.request("tools/call", json!({ "name": name, "arguments": arguments }), CALL_TIMEOUT).await?;
        Ok(tool_outcome(&result))
    }

    async fn notify(&self, method: &str) -> Result<(), String> {
        let msg = json!({ "jsonrpc": "2.0", "method": method });
        match &self.transport {
            Transport::Stdio { io, .. } => write_line(&mut io.lock().await.stdin, &msg).await,
            Transport::Http(h) => h.post(&msg, LIST_TIMEOUT).await.map(|_| ()),
            Transport::Sse(s) => s.post(&msg).await.map(|_| ()),
        }
    }

    async fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        match &self.transport {
            Transport::Stdio { io, .. } => stdio_request(io, method, params, timeout).await,
            Transport::Http(h) => h.request(method, params, timeout).await,
            Transport::Sse(s) => s.request(method, params, timeout).await,
        }
    }
}

/// Sends a request with the server's token, if the user signed in to it (`mcp_auth.rs`); a refused
/// token is refreshed and tried once more, then the error says to sign in.
async fn send_signed_in(
    server_url: &str,
    request: impl Fn() -> reqwest::RequestBuilder,
) -> Result<reqwest::Response, String> {
    let mut token = crate::mcp_auth::bearer(server_url).await;
    for _ in 0..2 {
        let req = match &token {
            Some(token) => request().bearer_auth(token),
            None => request(),
        };
        let res = req.send().await.map_err(|e| tr!("mcp.connection-error", e))?;
        if res.status() != reqwest::StatusCode::UNAUTHORIZED {
            crate::mcp_auth::accepted(server_url);
            return Ok(res);
        }
        let said = res.headers().get(reqwest::header::WWW_AUTHENTICATE).and_then(|v| v.to_str().ok());
        token = crate::mcp_auth::rejected(server_url, said, token.as_deref()).await;
        if token.is_none() {
            break;
        }
    }
    Err(tr!("mcp.needs-login"))
}

impl Http {
    /// Sends one message; returns the reply body (JSON or SSE) and its content type.
    async fn post(&self, msg: &Value, timeout: Duration) -> Result<(String, String), String> {
        let res = send_signed_in(&self.url, || {
            let mut req = self
                .http
                .post(&self.url)
                .header("Accept", "application/json, text/event-stream")
                .header("MCP-Protocol-Version", PROTOCOL_VERSION)
                .timeout(timeout)
                .json(msg);
            if let Some(id) = self.session.lock_ok().clone() {
                req = req.header("Mcp-Session-Id", id);
            }
            req
        })
        .await?;
        let status = res.status();
        if let Some(id) = res.headers().get("mcp-session-id").and_then(|v| v.to_str().ok()) {
            *self.session.lock_ok() = Some(id.to_string());
        }
        let kind = res
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let body = res.text().await.map_err(|e| tr!("mcp.read-error", e))?;
        if !status.is_success() {
            return Err(format!("HTTP {}: {}", status.as_u16(), body.chars().take(200).collect::<String>()));
        }
        Ok((body, kind))
    }

    async fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let msg = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let (body, kind) = self.post(&msg, timeout).await?;
        let messages: Vec<Value> = if kind.starts_with("text/event-stream") {
            let mut parser = crate::sse::SseParser::new();
            parser
                .feed(body.as_bytes())
                .into_iter()
                .chain(parser.feed(b"\n\n"))
                .filter_map(|ev| serde_json::from_str(&ev.data).ok())
                .collect()
        } else {
            match serde_json::from_str::<Value>(&body).map_err(|e| tr!("mcp.bad-reply", e))? {
                Value::Array(batch) => batch,
                one => vec![one],
            }
        };
        let reply =
            messages.into_iter().find(|m| m["id"].as_u64() == Some(id)).ok_or_else(|| tr!("mcp.no-reply", method))?;
        if let Some(err) = reply.get("error") {
            return Err(err["message"].as_str().unwrap_or(&tr!("mcp.server-error")).to_string());
        }
        Ok(reply["result"].clone())
    }
}

/// Legacy HTTP+SSE transport (MCP 2024-11-05, e.g. many Python servers at `…/sse`): a `GET`
/// keeps an event stream open; its first `endpoint` event names the URL that takes every
/// JSON-RPC message as a `POST`, and the replies come back on the stream.
struct Sse {
    http: reqwest::Client,
    /// Where messages are posted (from the `endpoint` event).
    endpoint: String,
    /// The server's address, whose token goes with the messages (`None` = another host takes them).
    signed_in_to: Option<String>,
    pending: Pending,
    alive: Arc<std::sync::atomic::AtomicBool>,
    next_id: std::sync::atomic::AtomicU64,
    /// Reads the stream; stopped when the client is dropped.
    reader: tokio::task::JoinHandle<()>,
}

/// Requests waiting for their reply on the stream, by id.
type Pending = Arc<std::sync::Mutex<HashMap<u64, tokio::sync::oneshot::Sender<Value>>>>;

impl Drop for Sse {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

impl Sse {
    async fn open(url: &str) -> Result<Self, String> {
        use futures_util::StreamExt;
        let http = reqwest::ClientBuilder::new()
            .no_proxy()
            .connect_timeout(crate::client::CONNECT_TIMEOUT)
            .tcp_keepalive(Duration::from_secs(30))
            .build()
            .map_err(|e| e.to_string())?;
        let base = url::Url::parse(url.trim()).map_err(|_| tr!("mcp.bad-url", url))?;
        let res = send_signed_in(url, || http.get(base.clone()).header("Accept", "text/event-stream")).await?;
        if !res.status().is_success() {
            return Err(format!("HTTP {}", res.status().as_u16()));
        }
        let pending: Pending = Arc::default();
        let alive = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let (endpoint_tx, endpoint_rx) = tokio::sync::oneshot::channel::<String>();
        let reader = {
            let (pending, alive, http, base) = (pending.clone(), alive.clone(), http.clone(), base.clone());
            tokio::spawn(async move {
                let mut endpoint_tx = Some(endpoint_tx);
                let mut endpoint: Option<String> = None;
                let mut parser = crate::sse::SseParser::new();
                let mut stream = res.bytes_stream();
                while let Some(Ok(chunk)) = stream.next().await {
                    for event in parser.feed(&chunk) {
                        if event.event.as_deref() == Some("endpoint") {
                            if let Ok(url) = base.join(event.data.trim()) {
                                endpoint = Some(url.to_string());
                                if let Some(tx) = endpoint_tx.take() {
                                    let _ = tx.send(url.to_string());
                                }
                            }
                            continue;
                        }
                        let Ok(msg) = serde_json::from_str::<Value>(&event.data) else { continue };
                        match (msg.get("method"), msg.get("id")) {
                            // The server asks something: lLLM offers no client features.
                            (Some(_), Some(id)) => {
                                if let Some(endpoint) = &endpoint {
                                    let reply = json!({ "jsonrpc": "2.0", "id": id,
                                        "error": { "code": -32601, "message": "Method not supported by lLLM" } });
                                    let _ = http.post(endpoint).json(&reply).timeout(LIST_TIMEOUT).send().await;
                                }
                            }
                            (None, Some(id)) => {
                                let waiting = id.as_u64().and_then(|id| pending.lock_ok().remove(&id));
                                if let Some(tx) = waiting {
                                    let _ = tx.send(msg);
                                }
                            }
                            _ => {}
                        }
                    }
                }
                alive.store(false, std::sync::atomic::Ordering::Relaxed);
                // Waiting requests end with "the server closed the connection".
                pending.lock_ok().clear();
            })
        };
        let endpoint = match tokio::time::timeout(START_TIMEOUT, endpoint_rx).await {
            Ok(Ok(endpoint)) => endpoint,
            _ => {
                reader.abort();
                return Err(tr!("mcp.no-endpoint"));
            }
        };
        // The token goes only to the server itself, whatever address the stream names.
        let own = url::Url::parse(&endpoint).is_ok_and(|e| e.origin() == base.origin());
        let signed_in_to = own.then(|| url.trim().to_string());
        Ok(Self { http, endpoint, signed_in_to, pending, alive, next_id: std::sync::atomic::AtomicU64::new(1), reader })
    }

    async fn post(&self, msg: &Value) -> Result<String, String> {
        let request = || self.http.post(&self.endpoint).timeout(LIST_TIMEOUT).json(msg);
        let res = match &self.signed_in_to {
            Some(url) => send_signed_in(url, request).await?,
            None => request().send().await.map_err(|e| tr!("mcp.connection-error", e))?,
        };
        let status = res.status();
        let body = res.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(format!("HTTP {}: {}", status.as_u16(), body.chars().take(200).collect::<String>()));
        }
        Ok(body)
    }

    async fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.pending.lock_ok().insert(id, tx);
        let msg = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let body = match self.post(&msg).await {
            Ok(body) => body,
            Err(e) => {
                self.pending.lock_ok().remove(&id);
                return Err(e);
            }
        };
        // Some servers answer in the POST itself instead of on the stream.
        let direct = serde_json::from_str::<Value>(&body).ok().filter(|m| m["id"].as_u64() == Some(id));
        let reply = match direct {
            Some(reply) => {
                self.pending.lock_ok().remove(&id);
                reply
            }
            None => match tokio::time::timeout(timeout, rx).await {
                Ok(Ok(reply)) => reply,
                Ok(Err(_)) => return Err(tr!("mcp.server-exited")),
                Err(_) => {
                    self.pending.lock_ok().remove(&id);
                    return Err(tr!("mcp.no-reply", method));
                }
            },
        };
        if let Some(err) = reply.get("error") {
            return Err(err["message"].as_str().unwrap_or(&tr!("mcp.server-error")).to_string());
        }
        Ok(reply["result"].clone())
    }
}

/// Sends a request to a stdio server and waits for its response. Requests from the
/// server in the meantime are answered ("method not found"), notifications ignored.
async fn stdio_request(io: &Mutex<Io>, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
    {
        let mut io = io.lock().await;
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
                    .map_err(|e| tr!("mcp.read-error", e))?
                    .ok_or(tr!("mcp.server-exited"))?;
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
                    return Err(err["message"].as_str().unwrap_or(&tr!("mcp.server-error")).to_string());
                }
                return Ok(msg["result"].clone());
            }
        };
        tokio::time::timeout(timeout, exchange)
            .await
            .map_err(|_| tr!("mcp.no-reply-in", method, seconds = timeout.as_secs()))?
    }
}

async fn write_line(stdin: &mut ChildStdin, msg: &Value) -> Result<(), String> {
    let mut bytes = serde_json::to_vec(msg).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    stdin.write_all(&bytes).await.map_err(|e| tr!("mcp.write-error", e))?;
    stdin.flush().await.map_err(|e| tr!("mcp.write-error", e))
}

/// Pictures of one result sent to the model; each costs context (about a screen of text).
const PICTURES_PER_RESULT: usize = 2;
/// A sent picture's size at most: a tall phone or page screen keeps its width readable.
const PICTURE_AREA: u64 = 1280 * 1024;

/// An MCP tool result for the model: its text, and its pictures for a model that sees them.
fn tool_outcome(result: &Value) -> ToolOutcome {
    let mut pictures = Vec::new();
    let text = content_text(&result["content"], &mut pictures);
    let mut outcome =
        if result["isError"].as_bool() == Some(true) { ToolOutcome::err(text) } else { ToolOutcome::ok(text) };
    outcome.images = pictures;
    outcome
}

/// MCP result content as text for the model; pictures go to `pictures`, other parts are named.
fn content_text(content: &Value, pictures: &mut Vec<String>) -> String {
    content
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|c| match c["type"].as_str() {
                    Some("text") => c["text"].as_str().unwrap_or_default().to_string(),
                    Some("image") => {
                        let sent = (pictures.len() < PICTURES_PER_RESULT).then(|| sent_picture(c)).flatten();
                        match sent {
                            Some(url) => {
                                pictures.push(url);
                                tr!("mcp.image-sent")
                            }
                            None => tr!("mcp.image", mime = c["mimeType"].as_str().unwrap_or("")),
                        }
                    }
                    Some("audio") => tr!("mcp.audio"),
                    Some("resource") => tr!("mcp.resource", uri = c["resource"]["uri"].as_str().unwrap_or("")),
                    Some(other) => format!("[{other}]"),
                    None => String::new(),
                })
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

/// An image part as a JPEG `data:` URL of at most `PICTURE_AREA`; `None` = not a picture we read.
fn sent_picture(part: &Value) -> Option<String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD.decode(part["data"].as_str()?).ok()?;
    let picture = image::load_from_memory(&bytes).ok()?.to_rgba8();
    let area = u64::from(picture.width()) * u64::from(picture.height());
    let scale = (PICTURE_AREA as f64 / area as f64).sqrt().min(1.0);
    let longest = f64::from(picture.width().max(picture.height())) * scale;
    crate::desktop::picture_url(&picture, longest as u32).ok()
}

impl Drop for McpClient {
    /// `npx`/`uvx` run through `cmd /c` on Windows: killing `cmd.exe` alone
    /// (what `kill_on_drop` does) would orphan the real server, so kill the tree.
    fn drop(&mut self) {
        if let Transport::Stdio { child, .. } = &mut self.transport {
            if let Some(pid) = child.get_mut().id() {
                crate::tools::kill_process_tree(pid);
            }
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
        s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
    };
    let mut name = format!("{}{}", crate::mcp_admin::exposed_prefix(server), clean(tool));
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
        let mut routes = Vec::new();
        let mut problems = Vec::new();
        // A server switched off in the settings is neither started nor asked for tools.
        let servers: Vec<&McpServer> = servers.iter().filter(|s| !s.disabled).collect();
        clients.retain(|id, _| servers.iter().any(|s| &s.id == id));
        for server in servers {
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
                        problems.push(tr!("mcp.server-problem", name = server.name, e));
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
                Err(e) => problems.push(tr!("mcp.server-problem", name = server.name, e)),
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
    /// MCP tools; replaced when the agent adds, changes or removes a server (`mcp_admin`).
    routes: std::sync::Mutex<Vec<McpRoute>>,
    /// Managing MCP servers (`mcp_admin` tools): agent mode only, not in subtasks.
    admin: Option<McpAdmin>,
    /// The reply's token: "Zatrzymaj" also stops a running shell command.
    cancel: crate::cancel::CancelToken,
    /// The session's project folder: relative paths and commands run there.
    /// The session's folders, the project first.
    dirs: Vec<String>,
    /// Checkpoint hook before a file changes.
    backup: Option<Backup>,
    /// Internet access: `Some(searxng_url)` (empty = DuckDuckGo) when the switch is on.
    web: Option<String>,
    /// Built-in file/shell tools (off when only internet access is on).
    local: bool,
    /// Read-only session: only `readonly::allows` tools and MCP tools marked read-only are offered and run.
    read_only: bool,
    /// Names of the MCP tools marked read-only, shared with the approval gate (it runs apart from
    /// this value); refreshed whenever the routes change.
    reading: ReadingTools,
    /// "Mniej narzędzi": tools `tools::left_out_when_lean` names are neither offered nor run.
    lean: bool,
    /// The schemas of MCP tools are asked for (`mcp_demand`).
    on_demand: bool,
    /// Tools on demand asked for so far, in that order: described from the next request on.
    fetched: std::sync::Mutex<Vec<String>>,
    /// Groups of built-in tools this chat switched off (`tools::group_of`).
    off: Vec<String>,
    /// Memory between conversations (`remember`).
    memory: Option<crate::memory::MemoryStore>,
    /// Background processes (pool, session id): offered with the built-in tools.
    processes: Option<(crate::procs::ProcessPool, String)>,
    /// Computer control (`settings.computer_use`): agent mode only, not in subtasks.
    desktop: Option<crate::desktop::DesktopTools>,
    /// The project's check command (`check.rs`), run by the app after the agent's edits.
    check: Option<crate::check::Check>,
    /// `search_documents`: the session's long attachments and knowledge bases.
    documents: Option<DocumentSearch>,
}

/// Exposed names of the MCP tools their servers marked read-only (see [`McpTool::read_only`]).
pub type ReadingTools = Arc<std::sync::Mutex<std::collections::HashSet<String>>>;

fn reading_of(routes: &[McpRoute]) -> std::collections::HashSet<String> {
    routes.iter().filter(|r| r.tool.read_only).map(|r| r.exposed.clone()).collect()
}

/// What the `mcp_admin` tools need from the app: the saved servers, saving a changed list, and
/// connecting to a list (`McpPool::tools`: the routes and the problems).
#[derive(Clone)]
pub struct McpAdmin {
    pub load: Arc<dyn Fn() -> Vec<McpServer> + Send + Sync>,
    pub save: SaveFn,
    pub connect: ConnectFn,
}

/// The servers' tools after connecting (and the problems), as `McpPool::tools` returns them.
pub type Connected = std::pin::Pin<Box<dyn std::future::Future<Output = (Vec<McpRoute>, Vec<String>)> + Send>>;
/// Saves the server list (see [`McpAdmin`]).
pub type SaveFn = Arc<dyn Fn(&[McpServer]) -> Result<(), String> + Send + Sync>;
/// Connects to a server list (see [`McpAdmin`]).
pub type ConnectFn = Arc<dyn Fn(Vec<McpServer>) -> Connected + Send + Sync>;

/// Finds the parts of the session's documents that fit a question (`Db::search_documents`).
pub type DocumentSearch = Arc<dyn Fn(&str) -> Result<String, String> + Send + Sync>;

/// When the checkpoint hook runs for a file the agent changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileMoment {
    /// Before the change: back it up (`Db::backup_file`); an error cancels the change.
    Before,
    /// After a successful change: what the agent left (`Db::record_after`, used by undo).
    After,
}

/// Checkpoint hook of the files the agent changes.
pub type Backup = Arc<dyn Fn(&std::path::Path, FileMoment) -> Result<(), String> + Send + Sync>;

impl AgentTools {
    pub fn new(routes: Vec<McpRoute>) -> Self {
        let reading: ReadingTools = Arc::new(std::sync::Mutex::new(reading_of(&routes)));
        Self {
            reading,
            routes: std::sync::Mutex::new(routes),
            admin: None,
            cancel: crate::cancel::CancelToken::new(),
            dirs: Vec::new(),
            backup: None,
            web: None,
            local: true,
            memory: None,
            processes: None,
            read_only: false,
            lean: false,
            off: Vec::new(),
            on_demand: false,
            fetched: Default::default(),
            desktop: None,
            check: None,
            documents: None,
        }
    }

    pub fn with_mcp_admin(mut self, admin: Option<McpAdmin>) -> Self {
        self.admin = admin;
        self
    }

    /// `mcp_admin` tools: list, or change the saved servers and reconnect at once.
    async fn manage(&self, admin: &McpAdmin, name: &str, args: &Value) -> ToolOutcome {
        let servers = (admin.load)();
        if name == crate::mcp_admin::LIST_TOOL {
            return ToolOutcome::ok(crate::mcp_admin::describe(&servers));
        }
        let (next, mut message) =
            match crate::mcp_admin::apply(&servers, name, args, || uuid::Uuid::new_v4().to_string()) {
                Ok(done) => done,
                Err(e) => return ToolOutcome::err(e),
            };
        if let Err(e) = (admin.save)(&next) {
            return ToolOutcome::err(tr!("mcpadmin.save-failed", e));
        }
        let (routes, problems) = (admin.connect)(next.clone()).await;
        if name != crate::mcp_admin::REMOVE_TOOL {
            let wanted = args["new_name"].as_str().or(args["name"].as_str()).unwrap_or_default().trim();
            let server = next.iter().find(|s| s.name.eq_ignore_ascii_case(wanted));
            let prefix = server.map(|s| crate::mcp_admin::exposed_prefix(&s.name)).unwrap_or_default();
            let tools: Vec<&str> =
                routes.iter().filter(|r| r.exposed.starts_with(&prefix)).map(|r| r.exposed.as_str()).collect();
            message.push(' ');
            message.push_str(&if !tools.is_empty() {
                tr!("mcpadmin.tools-ready", tools = tools.join(", "))
            } else if !problems.is_empty() {
                tr!("mcpadmin.problems", problems = problems.join("; "))
            } else {
                tr!("mcpadmin.no-tools")
            });
        }
        *self.reading.lock_ok() = reading_of(&routes);
        *self.routes.lock_ok() = routes;
        ToolOutcome::ok(message)
    }

    /// The set of read-only MCP tools, for the approval gate (kept current by this value).
    pub fn reading(&self) -> ReadingTools {
        self.reading.clone()
    }

    /// May a read-only chat use this tool?
    fn looks_only(&self, name: &str) -> bool {
        crate::readonly::allows(name) || self.reading.lock_ok().contains(name)
    }

    pub fn with_web(mut self, searxng_url: Option<String>) -> Self {
        self.web = searxng_url;
        self
    }

    pub fn with_memory(mut self, memory: Option<crate::memory::MemoryStore>) -> Self {
        self.memory = memory;
        self
    }

    pub fn with_processes(mut self, processes: Option<(crate::procs::ProcessPool, String)>) -> Self {
        self.processes = processes;
        self
    }

    pub fn with_desktop(mut self, desktop: Option<crate::desktop::DesktopTools>) -> Self {
        self.desktop = desktop;
        self
    }

    pub fn with_documents(mut self, documents: Option<DocumentSearch>) -> Self {
        self.documents = documents;
        self
    }

    pub fn with_check(mut self, check: Option<crate::check::Check>) -> Self {
        self.check = check;
        self
    }

    pub fn with_lean(mut self, lean: bool) -> Self {
        self.lean = lean;
        self
    }

    /// Describes MCP tools only once asked for when all their descriptions would take more than
    /// half of `context` (tokens; `None` = never). `fetched` are those the chat asked for before.
    /// Call after `with_lean` and `with_read_only`: they decide which tools count.
    pub fn with_on_demand(mut self, context: Option<u32>, fetched: Vec<String>) -> Self {
        self.on_demand = context.is_some_and(|context| {
            self.on_demand = true;
            let full: Vec<ToolSpec> = self.deferred().iter().map(Self::mcp_spec).collect();
            crate::context::specs_tokens(&full) > context as usize / 2
        });
        self.fetched = std::sync::Mutex::new(fetched);
        self
    }

    /// The routes of the MCP tools on demand that this chat may use.
    fn deferred(&self) -> Vec<McpRoute> {
        if self.lean || !self.on_demand {
            return Vec::new();
        }
        let routes = self.routes.lock_ok();
        routes.iter().filter(|r| !self.read_only || self.looks_only(&r.exposed)).cloned().collect()
    }

    /// Servers whose tools are described: those of the tools asked for, in that order.
    fn opened(&self, deferred: &[McpRoute]) -> Vec<String> {
        let mut servers: Vec<String> = Vec::new();
        for name in self.fetched.lock_ok().iter() {
            if let Some(route) = deferred.iter().find(|r| &r.exposed == name) {
                if !servers.contains(&route.server_name) {
                    servers.push(route.server_name.clone());
                }
            }
        }
        servers
    }

    /// The one MCP tool a made-up `mcp_<tool>` name can stand for.
    fn meant(&self, name: &str) -> Option<String> {
        let tool = name.strip_prefix("mcp_")?.trim_start_matches('_');
        let built_in =
            name == crate::mcp_demand::TOOL || crate::mcp_admin::tool_specs().iter().any(|s| s.function.name == name);
        let routes = self.routes.lock_ok();
        if built_in || self.lean || routes.iter().any(|r| r.exposed == name) {
            return None;
        }
        let suffix = format!("__{tool}");
        let mut matching =
            routes.iter().filter(|r| r.exposed.ends_with(&suffix) && (!self.read_only || self.looks_only(&r.exposed)));
        let found = matching.next()?.exposed.clone();
        matching.next().is_none().then_some(found)
    }

    /// The result of `mcp_tool_schema`.
    fn schemas(&self, args: &Value) -> ToolOutcome {
        let routes = self.deferred();
        let asked = crate::mcp_demand::names(args);
        if asked.is_empty() {
            return ToolOutcome::err(tr!("demand.no-names"));
        }
        let (found, unknown): (Vec<String>, Vec<String>) =
            asked.into_iter().partition(|name| routes.iter().any(|r| &r.exposed == name));
        let mut lines: Vec<String> = unknown.iter().map(|name| tr!("demand.unknown", name)).collect();
        if !found.is_empty() {
            let mut fetched = self.fetched.lock_ok();
            for name in &found {
                if !fetched.contains(name) {
                    fetched.push(name.clone());
                }
            }
            lines.insert(0, tr!("demand.added", names = found.join(", ")));
        }
        ToolOutcome::ok(lines.join("\n"))
    }

    fn mcp_spec(r: &McpRoute) -> ToolSpec {
        ToolSpec {
            r#type: "function".into(),
            function: ToolFunctionSpec {
                name: r.exposed.clone(),
                description: Some(format!("[MCP: {}] {}", r.server_name, r.tool.description)),
                parameters: object_schema(r.tool.input_schema.clone()),
            },
        }
    }

    pub fn with_off(mut self, off: Vec<String>) -> Self {
        self.off = off;
        self
    }

    fn switched_off(&self, name: &str) -> bool {
        crate::tools::group_of(name).is_some_and(|g| self.off.iter().any(|o| o == g))
    }

    pub fn with_read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    pub fn with_local(mut self, local: bool) -> Self {
        self.local = local;
        self
    }

    /// Called with the target path before `write_file` / `edit_file`; an error cancels the change.
    pub fn with_backup(mut self, backup: Backup) -> Self {
        self.backup = Some(backup);
        self
    }

    pub fn with_project(mut self, dirs: Vec<String>) -> Self {
        self.dirs = dirs;
        self
    }

    pub fn with_cancel(mut self, cancel: crate::cancel::CancelToken) -> Self {
        self.cancel = cancel;
        self
    }
}

impl AgentTools {
    async fn run(&self, name: &str, args: &Value) -> Result<ToolOutcome, ToolError> {
        if self.read_only && !self.looks_only(name) {
            return Ok(ToolOutcome::err(crate::readonly::refusal(name)));
        }
        if self.lean && crate::tools::left_out_when_lean(name) {
            return Ok(ToolOutcome::err(tr!("tools.lean-refused", name)));
        }
        if self.switched_off(name) {
            return Ok(ToolOutcome::err(tr!("tools.group-refused", name)));
        }
        if name == crate::mcp_demand::TOOL {
            return Ok(self.schemas(args));
        }
        let route = self.routes.lock_ok().iter().find(|r| r.exposed == name).cloned();
        match route {
            Some(route) => Ok(route
                .client
                .call_tool(&route.tool.name, crate::toolcall::coerce_to_schema(&route.tool.input_schema, args))
                .await
                .unwrap_or_else(|e| ToolOutcome::err(tr!("mcp.server-failed", name = route.server_name, e)))),
            None if matches!(name, "web_search" | "fetch_url") => Ok(match (&self.web, name) {
                (None, _) => ToolOutcome::err(tr!("mcp.web-off")),
                (Some(searxng), "web_search") => {
                    crate::web::search(args["query"].as_str().unwrap_or_default(), searxng, crate::web::DUCKDUCKGO_URL)
                        .await
                }
                (Some(_), _) => crate::web::fetch(args["url"].as_str().unwrap_or_default(), false).await,
            }),
            None if crate::memory::is_memory_tool(name) => Ok(match &self.memory {
                None => ToolOutcome::err(tr!("mcp.memory-off")),
                Some(store) => match crate::memory::execute(store, name, args) {
                    Ok(msg) => ToolOutcome::ok(msg),
                    Err(e) => ToolOutcome::err(e),
                },
            }),
            None if name == crate::knowledge::SEARCH_TOOL => Ok(match &self.documents {
                None => ToolOutcome::err(tr!("knowledge.off")),
                Some(search) => {
                    let (search, query) = (search.clone(), args["query"].as_str().unwrap_or_default().to_string());
                    match tokio::task::spawn_blocking(move || search(&query)).await {
                        Ok(Ok(text)) => ToolOutcome::ok(text),
                        Ok(Err(e)) => ToolOutcome::err(e),
                        Err(e) => ToolOutcome::err(e.to_string()),
                    }
                }
            }),
            None if !self.local => Ok(ToolOutcome::err(tr!("mcp.agent-off", name))),
            None if crate::mcp_admin::is_admin_tool(name) => Ok(match &self.admin {
                Some(admin) => self.manage(admin, name, args).await,
                None => ToolOutcome::err(tr!("mcpadmin.off")),
            }),
            None if name == crate::check::CHECK_TOOL => Ok(match &self.check {
                Some(check) => check.run(&self.cancel).await,
                None => ToolOutcome::err(tr!("check.off")),
            }),
            None if name == crate::plan::PLAN_TOOL => Ok(crate::plan::execute(args)),
            None if crate::desktop::is_desktop_tool(name) => Ok(match &self.desktop {
                Some(desktop) => {
                    let (desktop, name, args) = (desktop.clone(), name.to_string(), args.clone());
                    tokio::task::spawn_blocking(move || desktop.run(&name, &args))
                        .await
                        .unwrap_or_else(|e| ToolOutcome::err(e.to_string()))
                }
                None => ToolOutcome::err(tr!("desktop.off")),
            }),
            None => {
                let args = crate::project::resolve_args(name, args, &self.dirs);
                if crate::procs::is_process_tool(name) {
                    return Ok(match &self.processes {
                        Some((pool, session)) => crate::procs::execute(pool, session, name, &args).await,
                        None => ToolOutcome::err(tr!("mcp.processes-off")),
                    });
                }
                if let (Some(backup), "write_file" | "edit_file", Some(path)) =
                    (&self.backup, name, args["path"].as_str())
                {
                    if let Err(e) = backup(std::path::Path::new(path), FileMoment::Before) {
                        return Ok(ToolOutcome::err(e));
                    }
                }
                let outcome = crate::tools::execute_async(name, &args, &self.cancel).await;
                if let (Some(backup), "write_file" | "edit_file", Some(path), Ok(ToolOutcome { ok: true, .. })) =
                    (&self.backup, name, args["path"].as_str(), &outcome)
                {
                    if let Err(e) = backup(std::path::Path::new(path), FileMoment::After) {
                        log::warn!("the state after a file change was not recorded: {e}");
                    }
                }
                if let (Some(check), "write_file" | "edit_file", Ok(ToolOutcome { ok: true, .. })) =
                    (&self.check, name, &outcome)
                {
                    check.file_changed();
                }
                outcome
            }
        }
    }
}

impl ToolExecutor for AgentTools {
    fn unlisted(&self) -> Vec<String> {
        self.deferred().into_iter().map(|r| r.exposed).collect()
    }

    fn not_described(&self, name: &str, arguments: &str) -> Option<ToolOutcome> {
        if let Some(meant) = self.meant(name) {
            self.fetched.lock_ok().push(meant.clone());
            return Some(ToolOutcome::err(tr!("demand.meant", name, meant)));
        }
        let route = self.deferred().into_iter().find(|r| r.exposed == name)?;
        let takes = route.tool.input_schema["properties"].as_object().is_some_and(|p| !p.is_empty());
        let empty = crate::toolcall::repair_json(arguments).is_some_and(|a| a.as_object().is_none_or(|a| a.is_empty()));
        if !takes || !empty || self.opened(&self.deferred()).contains(&route.server_name) {
            return None;
        }
        self.fetched.lock_ok().push(route.exposed);
        Some(ToolOutcome::err(tr!("demand.call-again", name)))
    }

    fn specs(&self) -> Vec<ToolSpec> {
        let mut specs = if self.local { crate::tools::tool_specs() } else { Vec::new() };
        if self.local {
            specs.extend(crate::plan::tool_specs());
        }
        if self.local && self.processes.is_some() {
            specs.extend(crate::procs::tool_specs());
        }
        if self.web.is_some() {
            specs.extend(crate::web::tool_specs());
        }
        if self.memory.is_some() {
            specs.extend(crate::memory::tool_specs());
        }
        if self.documents.is_some() {
            specs.push(crate::knowledge::tool_spec());
        }
        if self.local && self.admin.is_some() {
            specs.extend(crate::mcp_admin::tool_specs());
        }
        if self.local && self.desktop.is_some() {
            specs.extend(crate::desktop::tool_specs());
        }
        if let (true, Some(check)) = (self.local, &self.check) {
            specs.push(check.spec());
        }
        let deferred = self.deferred();
        if !deferred.is_empty() {
            let lines: Vec<String> =
                deferred.iter().map(|r| crate::mcp_demand::index_line(&r.exposed, &r.tool.description)).collect();
            specs.push(crate::mcp_demand::spec(&lines));
        }
        if !self.on_demand {
            specs.extend(self.routes.lock_ok().iter().map(Self::mcp_spec));
        }
        // Appended, so the start of the request stays the same for the server's cache.
        for server in self.opened(&deferred) {
            specs.extend(deferred.iter().filter(|r| r.server_name == server).map(Self::mcp_spec));
        }
        if self.read_only {
            specs.retain(|s| self.looks_only(&s.function.name));
        }
        if self.lean {
            specs.retain(|s| !crate::tools::left_out_when_lean(&s.function.name));
        }
        specs.retain(|s| !self.switched_off(&s.function.name));
        specs
    }

    /// Nothing starts after "Zatrzymaj", and a tool that only waits for an answer (a server, a web
    /// page, a process) is left at once. `run_command` and the project's check stop by themselves;
    /// a file being written is finished.
    async fn exec(&self, name: &str, args: &Value) -> Result<ToolOutcome, ToolError> {
        if self.cancel.is_cancelled() {
            return Ok(ToolOutcome::err(tr!("agent.stopped")));
        }
        let waits = matches!(name, "web_search" | "fetch_url")
            || name == crate::knowledge::SEARCH_TOOL
            || crate::procs::is_process_tool(name)
            || self.routes.lock_ok().iter().any(|r| r.exposed == name);
        if !waits {
            return self.run(name, args).await;
        }
        tokio::select! {
            biased;
            _ = self.cancel.cancelled() => Ok(ToolOutcome::err(tr!("agent.interrupted"))),
            outcome = self.run(name, args) => outcome,
        }
    }

    fn closing_call(&self) -> Option<(&'static str, Value)> {
        if self.read_only || !self.local {
            return None;
        }
        Some((crate::check::CHECK_TOOL, self.check.as_ref()?.closing()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use tempfile::TempDir;

    fn png(width: u32, height: u32) -> String {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(width, height).write_to(&mut out, image::ImageFormat::Png).unwrap();
        base64::engine::general_purpose::STANDARD.encode(out.into_inner())
    }

    #[test]
    fn a_picture_in_a_tool_result_goes_to_the_model_scaled_down() {
        let picture = json!({ "type": "image", "mimeType": "image/png", "data": png(2200, 3000) });
        let out = tool_outcome(&json!({ "content": [{ "type": "text", "text": "ekran" }, picture] }));
        assert!(out.ok && out.message.starts_with("ekran"), "{}", out.message);
        assert!(out.message.contains("zobaczysz"), "{}", out.message);
        let data = out.images[0].strip_prefix("data:image/jpeg;base64,").expect("a JPEG data URL");
        let bytes = base64::engine::general_purpose::STANDARD.decode(data).unwrap();
        let sent = image::load_from_memory(&bytes).unwrap();
        assert!(u64::from(sent.width()) * u64::from(sent.height()) <= PICTURE_AREA);
        assert!(sent.width() > 900, "a tall screen stays readable: {}", sent.width());
    }

    #[test]
    fn only_two_pictures_of_one_result_are_sent_and_a_broken_one_stays_a_name() {
        let picture = json!({ "type": "image", "mimeType": "image/png", "data": png(10, 10) });
        let broken = json!({ "type": "image", "mimeType": "image/png", "data": "" });
        let out = tool_outcome(&json!({ "content": [broken, picture, picture, picture] }));
        assert_eq!(out.images.len(), 2);
        assert_eq!(out.message.matches("[obraz image/png]").count(), 2, "{}", out.message);
        let failed = tool_outcome(&json!({ "content": [{ "type": "text", "text": "nie ma" }], "isError": true }));
        assert!(!failed.ok && failed.images.is_empty());
    }

    /// Every new conversation starts with the model reading these: about 3.6 s for a 12B model
    /// on a local server before they were shortened in 1.5.0.
    #[test]
    fn the_check_is_offered_with_the_agent_and_runs_after_a_changed_file() {
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = tmp.path().to_string_lossy().to_string();
        let tools = |read_only| {
            AgentTools::new(Vec::new())
                .with_project(vec![dir.clone()])
                .with_read_only(read_only)
                .with_check(crate::check::Check::new("npm test", &dir))
        };
        let offered = |t: &AgentTools| t.specs().iter().any(|s| s.function.name == crate::check::CHECK_TOOL);
        assert!(offered(&tools(false)) && !offered(&tools(true)));
        let agent = tools(false);
        assert_eq!(agent.closing_call(), None);
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let edit = |path: &str| json!({ "path": path, "content": "x" });
            assert!(agent.exec("write_file", &edit("a.txt")).await.unwrap().ok);
        });
        assert_eq!(agent.closing_call().unwrap().1["command"], "npm test");
    }

    #[tokio::test]
    async fn documents_are_searched_also_without_agent_mode_and_read_only() {
        let search: DocumentSearch = Arc::new(|q| Ok(format!("fragmenty o: {q}")));
        let tools = AgentTools::new(Vec::new()).with_local(false).with_read_only(true).with_documents(Some(search));
        let names: Vec<_> = tools.specs().into_iter().map(|s| s.function.name).collect();
        assert_eq!(names, [crate::knowledge::SEARCH_TOOL]);
        let out = tools.exec(crate::knowledge::SEARCH_TOOL, &json!({ "query": "urlop" })).await.unwrap();
        assert!(out.ok && out.message == "fragmenty o: urlop");
    }

    #[test]
    fn tool_definitions_stay_short() {
        let mut specs = crate::tools::tool_specs();
        specs.extend(crate::web::tool_specs());
        specs.extend(crate::memory::tool_specs());
        specs.extend(crate::procs::tool_specs());
        specs.extend(crate::mcp_admin::tool_specs());
        specs.extend(crate::plan::tool_specs());
        specs.push(crate::delegate::spec());
        let size = serde_json::to_string(&specs).unwrap().chars().count();
        assert!(size < 10_700, "{size} characters in {} tools", specs.len());
    }

    /// A legacy HTTP+SSE MCP server: `GET /sse` opens the stream and names the message endpoint,
    /// every `POST` is answered on that stream. Before a tool call's result it also asks the
    /// client something (servers may), which must not get in the way.
    async fn legacy_sse_server() -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        // One event stream per `GET` (session n); its messages go to `/messages?session=n`.
        let sessions: Arc<std::sync::Mutex<Vec<tokio::sync::mpsc::UnboundedSender<String>>>> = Arc::default();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else { return };
                let sessions = sessions.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 4096];
                    let (head, body) = loop {
                        let n = sock.read(&mut chunk).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                        let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                        let head = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
                        let len = head
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length:"))
                            .map_or(0, |v| v.trim().parse::<usize>().unwrap());
                        while buf.len() < end + 4 + len {
                            let n = sock.read(&mut chunk).await.unwrap();
                            buf.extend_from_slice(&chunk[..n]);
                        }
                        break (head, buf[end + 4..end + 4 + len].to_vec());
                    };
                    if head.starts_with("get /sse") {
                        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
                        let n = {
                            let mut list = sessions.lock_ok();
                            list.push(tx);
                            list.len() - 1
                        };
                        let open = format!(
                            "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\r\n\
                             event: endpoint\ndata: /messages?session={n}\n\n"
                        );
                        sock.write_all(open.as_bytes()).await.unwrap();
                        while let Some(event) = rx.recv().await {
                            if sock.write_all(event.as_bytes()).await.is_err() {
                                return;
                            }
                        }
                    // One request per connection, and it says so: a client that kept it would send
                    // the next one into a socket being closed.
                    } else if let Some(rest) = head.strip_prefix("post /messages?session=") {
                        let n: usize = rest.split(' ').next().unwrap().parse().unwrap();
                        let tx = sessions.lock_ok()[n].clone();
                        let msg: Value = serde_json::from_slice(&body).unwrap();
                        let send = |v: Value| tx.send(format!("event: message\ndata: {v}\n\n")).unwrap();
                        let result = match msg["method"].as_str() {
                            Some("initialize") => Some(json!({"protocolVersion": "2024-11-05"})),
                            Some("tools/list") => Some(json!({"tools": [
                                {"name": "render", "description": "Renderuje scenę", "inputSchema": {"type": "object"}}
                            ]})),
                            Some("tools/call") => {
                                send(json!({"jsonrpc": "2.0", "id": "srv-1", "method": "roots/list"}));
                                Some(json!({"content": [{"type": "text", "text": "Wyrenderowano"}]}))
                            }
                            _ => None,
                        };
                        if let (Some(id), Some(result)) = (msg.get("id"), result) {
                            send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
                        }
                        let accepted =
                            "HTTP/1.1 202 Accepted\r\ncontent-length: 8\r\nconnection: close\r\n\r\nAccepted";
                        sock.write_all(accepted.as_bytes()).await.unwrap();
                    } else {
                        let _ = sock
                            .write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
                            .await;
                    }
                });
            }
        });
        format!("http://{addr}/sse")
    }

    #[tokio::test]
    async fn a_legacy_sse_server_gives_the_agent_its_tools() {
        let server = McpServer {
            id: "blender".into(),
            name: "Blender".into(),
            transport: "sse".into(),
            url: legacy_sse_server().await,
            ..Default::default()
        };
        let pool = McpPool::default();
        let (routes, problems) = pool.tools(std::slice::from_ref(&server)).await;
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].exposed, "mcp__Blender__render");
        let out = routes[0].client.call_tool("render", json!({})).await.unwrap();
        assert!(out.ok && out.message == "Wyrenderowano", "{out:?}");
        assert!(routes[0].client.is_alive().await);
        let probe = crate::mcp::probe(&server).await;
        assert!(probe.ok && probe.tools == Some(1), "settings probe does the real handshake: {}", probe.message);
    }

    fn names(tools: &AgentTools) -> Vec<String> {
        tools.specs().into_iter().map(|s| s.function.name).collect()
    }

    #[tokio::test]
    async fn the_agent_adds_a_server_uses_its_tools_in_the_same_reply_and_removes_it() {
        let saved: Arc<std::sync::Mutex<Vec<McpServer>>> = Arc::default();
        let pool = Arc::new(McpPool::default());
        let admin = McpAdmin {
            load: {
                let s = saved.clone();
                Arc::new(move || s.lock_ok().clone())
            },
            save: {
                let s = saved.clone();
                Arc::new(move |list: &[McpServer]| {
                    *s.lock_ok() = list.to_vec();
                    Ok(())
                })
            },
            connect: {
                let pool = pool.clone();
                Arc::new(move |list: Vec<McpServer>| {
                    let pool = pool.clone();
                    Box::pin(async move { pool.tools(&list).await })
                })
            },
        };
        let tools = AgentTools::new(vec![]).with_mcp_admin(Some(admin));
        assert!(names(&tools).contains(&"mcp_add_server".to_string()));
        let empty = tools.exec("mcp_list_servers", &json!({})).await.unwrap();
        assert!(empty.ok, "{}", empty.message);

        let url = legacy_sse_server().await;
        let added = tools.exec("mcp_add_server", &json!({"name": "blender", "url": url})).await.unwrap();
        assert!(added.ok && added.message.contains("mcp__blender__render"), "{}", added.message);
        assert_eq!(saved.lock_ok().len(), 1, "saved like the settings view saves it");
        assert!(!saved.lock_ok()[0].trusted);
        assert!(names(&tools).contains(&"mcp__blender__render".to_string()), "offered at once");
        let out = tools.exec("mcp__blender__render", &json!({})).await.unwrap();
        assert_eq!(out.message, "Wyrenderowano");
        let listed = tools.exec("mcp_list_servers", &json!({})).await.unwrap();
        assert!(listed.message.contains("blender (sse)"), "{}", listed.message);

        let removed = tools.exec("mcp_remove_server", &json!({"name": "blender"})).await.unwrap();
        assert!(removed.ok, "{}", removed.message);
        assert!(!names(&tools).contains(&"mcp__blender__render".to_string()));
        assert!(saved.lock_ok().is_empty());

        let no_admin = AgentTools::new(vec![]);
        assert!(!names(&no_admin).contains(&"mcp_add_server".to_string()), "not offered without the app's hook");
        let read_only = AgentTools::new(vec![]).with_mcp_admin(tools.admin.clone()).with_read_only(true);
        let ro = names(&read_only);
        assert!(ro.contains(&"mcp_list_servers".to_string()) && !ro.contains(&"mcp_add_server".to_string()));
    }

    /// A Streamable HTTP MCP server: JSON for initialize/tools/list, SSE for tools/call.
    async fn http_server() -> wiremock::MockServer {
        use wiremock::matchers::{body_partial_json, header, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/mcp"))
            .and(body_partial_json(json!({"method": "initialize"})))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("mcp-session-id", "sesja-1")
                    .set_body_json(json!({"jsonrpc": "2.0", "id": 1, "result": {"protocolVersion": PROTOCOL_VERSION}})),
            )
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/mcp"))
            .and(header("mcp-session-id", "sesja-1"))
            .and(body_partial_json(json!({"method": "notifications/initialized"})))
            .respond_with(ResponseTemplate::new(202))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/mcp"))
            .and(header("mcp-session-id", "sesja-1"))
            .and(body_partial_json(json!({"method": "tools/list"})))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"jsonrpc": "2.0", "id": 2, "result": {
                "tools": [{"name": "szukaj", "description": "Szuka", "inputSchema": {"type": "object"}}]
            }})))
            .mount(&server)
            .await;
        let sse = format!(
            "event: message\ndata: {}\n\nevent: message\ndata: {}\n\n",
            json!({"jsonrpc": "2.0", "method": "notifications/progress", "params": {}}),
            json!({"jsonrpc": "2.0", "id": 3, "result": {"content": [{"type": "text", "text": "wynik"}]}})
        );
        Mock::given(method("POST"))
            .and(path("/mcp"))
            .and(header("mcp-session-id", "sesja-1"))
            .and(body_partial_json(json!({"method": "tools/call"})))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("content-type", "text/event-stream")
                    .set_body_raw(sse, "text/event-stream"),
            )
            .mount(&server)
            .await;
        server
    }

    /// Every agent message asks the pool for tools; the server is asked only once per connection.
    #[tokio::test]
    async fn the_tool_list_is_fetched_once_per_connection() {
        let mock = http_server().await;
        let server = McpServer {
            name: "zdalny".into(),
            transport: "http".into(),
            url: format!("{}/mcp", mock.uri()),
            ..Default::default()
        };
        let client = McpClient::connect(&server).await.unwrap();
        let first = client.list_tools().await.unwrap();
        let second = client.list_tools().await.unwrap();
        assert_eq!(first, second);
        let lists = mock
            .received_requests()
            .await
            .unwrap()
            .iter()
            .filter(|r| String::from_utf8_lossy(&r.body).contains("tools/list"))
            .count();
        assert_eq!(lists, 1);
    }

    #[tokio::test]
    async fn web_tools_are_offered_only_when_the_switch_is_on() {
        let names = |t: &AgentTools| t.specs().into_iter().map(|s| s.function.name).collect::<Vec<_>>();
        let off = AgentTools::new(vec![]);
        assert!(!names(&off).contains(&"web_search".to_string()));
        let refused = off.exec("web_search", &json!({"query": "x"})).await.unwrap();
        assert!(!refused.ok && refused.message.contains("wyłączon"), "{}", refused.message);

        let web_only = AgentTools::new(vec![]).with_web(Some(String::new())).with_local(false);
        let n = names(&web_only);
        assert!(n.contains(&"web_search".to_string()) && n.contains(&"fetch_url".to_string()));
        assert!(!n.contains(&"read_file".to_string()), "agent off: no local tools, {n:?}");
        let local = web_only.exec("read_file", &json!({"path": "C:/x.txt"})).await.unwrap();
        assert!(!local.ok);

        let both = AgentTools::new(vec![]).with_web(Some(String::new()));
        assert!(names(&both).contains(&"read_file".to_string()));
        let empty = both.exec("web_search", &json!({"query": "  "})).await.unwrap();
        assert!(!empty.ok, "dispatched to web::search (empty query refused before any request)");
    }

    #[tokio::test]
    async fn a_read_only_session_offers_and_runs_only_tools_that_look() {
        let names = |t: &AgentTools| t.specs().into_iter().map(|s| s.function.name).collect::<Vec<_>>();
        let dir = TempDir::new().unwrap();
        let pool = crate::procs::ProcessPool::default();
        let tools = AgentTools::new(vec![])
            .with_web(Some(String::new()))
            .with_processes(Some((pool, "s".into())))
            .with_read_only(true);
        let n = names(&tools);
        for t in ["read_file", "search_files", "git_diff", "update_plan", "web_search"] {
            assert!(n.contains(&t.to_string()), "{t} in {n:?}");
        }
        for t in ["write_file", "edit_file", "run_command", "start_process", "git_commit"] {
            assert!(!n.contains(&t.to_string()), "{t} in {n:?}");
        }
        let target = dir.path().join("a.txt");
        let refused =
            tools.exec("write_file", &json!({"path": target.to_str().unwrap(), "content": "x"})).await.unwrap();
        assert!(!refused.ok && refused.message.contains("tylko do odczytu"), "{}", refused.message);
        assert!(!target.exists(), "nothing was written");
        assert!(names(&AgentTools::new(vec![])).contains(&"write_file".to_string()), "full descriptions without it");
    }

    /// "Mniej narzędzi": the core tools and what the user switched on stay; git, processes, MCP
    /// and its management go — from the list the model sees and from what runs.
    #[tokio::test]
    async fn fewer_tools_offers_only_the_core_and_what_the_user_switched_on() {
        let names = |t: &AgentTools| t.specs().into_iter().map(|s| s.function.name).collect::<Vec<_>>();
        let dir = TempDir::new().unwrap();
        let full = || {
            AgentTools::new(vec![])
                .with_web(Some(String::new()))
                .with_processes(Some((crate::procs::ProcessPool::default(), "s".into())))
                .with_mcp_admin(Some(McpAdmin {
                    load: Arc::new(Vec::new),
                    save: Arc::new(|_| Ok(())),
                    connect: Arc::new(|_| Box::pin(async { (Vec::new(), Vec::new()) })),
                }))
        };
        let lean = full().with_lean(true);
        let n = names(&lean);
        for t in ["read_file", "list_directory", "search_files", "write_file", "edit_file", "run_command"] {
            assert!(n.contains(&t.to_string()), "{t} in {n:?}");
        }
        for t in ["update_plan", "get_local_time", "web_search", "fetch_url"] {
            assert!(n.contains(&t.to_string()), "{t} in {n:?}");
        }
        for t in ["git_status", "git_commit", "start_process", "list_processes", "mcp_list_servers", "mcp_add_server"] {
            assert!(!n.contains(&t.to_string()), "{t} in {n:?}");
        }
        assert!(names(&full()).len() > n.len() + 8, "the full list is longer: {:?}", names(&full()));
        let refused = lean.exec("git_status", &json!({"path": dir.path().to_str().unwrap()})).await.unwrap();
        assert!(!refused.ok && refused.message.contains("git_status"), "{}", refused.message);
        assert!(names(&full()).contains(&"git_status".to_string()), "off by default");
        // The definitions the model reads first are at least a third shorter.
        let size = |t: &AgentTools| serde_json::to_string(&t.specs()).unwrap().len();
        assert!(size(&lean) * 3 < size(&full()) * 2, "{} vs {}", size(&lean), size(&full()));
    }

    /// A chat switches groups of built-in tools off: neither offered nor run; the rest stays.
    #[tokio::test]
    async fn switched_off_groups_are_neither_offered_nor_run() {
        let names = |t: &AgentTools| t.specs().into_iter().map(|s| s.function.name).collect::<Vec<_>>();
        let full = || {
            AgentTools::new(vec![])
                .with_processes(Some((crate::procs::ProcessPool::default(), "s".into())))
                .with_mcp_admin(Some(McpAdmin {
                    load: Arc::new(Vec::new),
                    save: Arc::new(|_| Ok(())),
                    connect: Arc::new(|_| Box::pin(async { (Vec::new(), Vec::new()) })),
                }))
        };
        let off = full().with_off(vec!["git".into(), "mcp-admin".into()]);
        let n = names(&off);
        for t in ["git_status", "git_commit", "mcp_list_servers", "mcp_add_server"] {
            assert!(!n.contains(&t.to_string()), "{t} in {n:?}");
        }
        for t in ["read_file", "run_command", "start_process", "update_plan"] {
            assert!(n.contains(&t.to_string()), "{t} in {n:?}");
        }
        for t in ["git_status", "mcp_add_server"] {
            let refused = off.exec(t, &json!({})).await.unwrap();
            assert!(!refused.ok && refused.message.contains(t), "{}", refused.message);
        }
        let procs_off = full().with_off(vec!["processes".into()]);
        assert!(!names(&procs_off).contains(&"start_process".to_string()));
        assert!(names(&procs_off).contains(&"git_status".to_string()));
    }

    /// One window ("Notatnik") that records typed text.
    #[derive(Default)]
    struct OneWindow {
        typed: std::sync::Mutex<String>,
    }

    impl crate::desktop::Desktop for OneWindow {
        fn windows(&self) -> Result<Vec<crate::desktop::WindowInfo>, String> {
            let rect = crate::desktop::Rect { left: 0, top: 0, width: 100, height: 100 };
            Ok(vec![crate::desktop::WindowInfo { id: 7, title: "Notatnik".into(), app: "notepad.exe".into(), rect }])
        }
        fn focus(&self, _id: isize) -> Result<(), String> {
            Ok(())
        }
        fn capture(&self, _w: Option<isize>) -> Result<(image::RgbaImage, crate::desktop::Rect), String> {
            Err("no picture".into())
        }
        fn elements(&self, _id: isize) -> Result<Vec<crate::desktop::Element>, String> {
            Ok(vec![])
        }
        fn click(&self, _x: i32, _y: i32, _b: crate::desktop::Button, _d: bool) -> Result<(), String> {
            Ok(())
        }
        fn type_text(&self, text: &str) -> Result<(), String> {
            self.typed.lock_ok().push_str(text);
            Ok(())
        }
        fn keys(&self, _keys: &[u16]) -> Result<(), String> {
            Ok(())
        }
        fn scroll(&self, _x: i32, _y: i32, _n: i32) -> Result<(), String> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn desktop_tools_are_offered_and_run_only_with_computer_control_on_and_never_read_only() {
        let desktop = Arc::new(OneWindow::default());
        let control = crate::desktop::DesktopTools::new(desktop.clone(), &[]);
        let tools = AgentTools::new(vec![]).with_desktop(Some(control.clone()));
        let n = names(&tools);
        for t in crate::desktop::TOOLS {
            assert!(n.contains(&t.to_string()), "{t} in {n:?}");
        }
        assert!(tools.exec("focus_window", &json!({"window": "notatnik"})).await.unwrap().ok);
        let typed = tools.exec("type_text", &json!({"text": "zażółć"})).await.unwrap();
        assert!(typed.ok, "{}", typed.message);
        assert_eq!(*desktop.typed.lock_ok(), "zażółć");

        let off = AgentTools::new(vec![]);
        assert!(!names(&off).contains(&"click".to_string()), "off by default");
        assert!(!off.exec("type_text", &json!({"text": "x"})).await.unwrap().ok);
        let read_only = AgentTools::new(vec![]).with_desktop(Some(control)).with_read_only(true);
        assert!(!names(&read_only).iter().any(|t| crate::desktop::is_desktop_tool(t)));
        assert!(!read_only.exec("type_text", &json!({"text": "x"})).await.unwrap().ok);
        assert_eq!(*desktop.typed.lock_ok(), "zażółć", "nothing typed while off or read-only");
    }

    #[tokio::test]
    async fn remember_is_offered_only_with_memory_on() {
        let names = |t: &AgentTools| t.specs().into_iter().map(|s| s.function.name).collect::<Vec<_>>();
        let dir = TempDir::new().unwrap();
        let off = AgentTools::new(vec![]).with_local(false);
        assert!(!names(&off).contains(&"remember".to_string()));
        assert!(!off.exec("remember", &json!({"title": "a", "content": "b"})).await.unwrap().ok);

        let store = crate::memory::MemoryStore::new(dir.path().to_path_buf());
        let on = AgentTools::new(vec![]).with_local(false).with_memory(Some(store.clone()));
        assert_eq!(names(&on), ["remember", "recall", "forget"], "memory only: no file or web tools");
        let saved = on.exec("remember", &json!({"title": "Kot", "content": "Filemon"})).await.unwrap();
        assert!(saved.ok, "{}", saved.message);
        assert_eq!(store.list()[0].content, "Filemon");
    }

    #[tokio::test]
    async fn background_processes_run_in_the_project_and_only_in_agent_mode() {
        let names = |t: &AgentTools| t.specs().into_iter().map(|s| s.function.name).collect::<Vec<_>>();
        let pool = crate::procs::ProcessPool::default();
        let without = AgentTools::new(vec![]);
        assert!(!names(&without).contains(&"start_process".to_string()), "no pool, no process tools");
        let web_only = AgentTools::new(vec![]).with_local(false).with_processes(Some((pool.clone(), "s1".into())));
        assert!(!names(&web_only).contains(&"start_process".to_string()), "agent mode off");
        assert!(!web_only.exec("start_process", &json!({"command": "cd"})).await.unwrap().ok);

        let dir = TempDir::new().unwrap();
        let tools = AgentTools::new(vec![])
            .with_project(vec![dir.path().display().to_string()])
            .with_processes(Some((pool.clone(), "s1".into())));
        for tool in crate::procs::TOOLS {
            assert!(names(&tools).contains(&tool.to_string()), "{tool}");
        }
        assert!(names(&tools).contains(&"update_plan".to_string()), "the plan comes with agent mode");
        assert!(!names(&web_only).contains(&"update_plan".to_string()));
        let plan =
            tools.exec("update_plan", &json!({"items": [{"text": "A", "status": "in_progress"}]})).await.unwrap();
        assert!(plan.ok && plan.message.contains("Teraz: A"), "{}", plan.message);
        let started = tools.exec("start_process", &json!({"command": "cd", "wait_seconds": 5})).await.unwrap();
        let folder = dir.path().file_name().unwrap().to_string_lossy().to_string();
        assert!(started.message.contains(&folder), "runs in the project folder: {}", started.message);
        assert!(pool.list("s1").contains("p1"), "in the session's pool");
    }

    #[tokio::test]
    async fn file_changes_are_backed_up_first_and_blocked_when_that_fails() {
        let dir = TempDir::new().unwrap();
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        let tools = AgentTools::new(vec![]).with_project(vec![dir.path().display().to_string()]).with_backup(Arc::new(
            move |p: &std::path::Path, moment: FileMoment| {
                log.lock_ok().push((p.to_path_buf(), moment));
                if p.ends_with("zablokowany.txt") {
                    Err("za duży".into())
                } else {
                    Ok(())
                }
            },
        ));
        let ok = tools.exec("write_file", &json!({"path": "a.txt", "content": "x"})).await.unwrap();
        assert!(ok.ok);
        assert_eq!(
            seen.lock_ok()[..],
            [(dir.path().join("a.txt"), FileMoment::Before), (dir.path().join("a.txt"), FileMoment::After)],
            "backed up with the resolved path before writing, recorded after"
        );

        let blocked = tools.exec("write_file", &json!({"path": "zablokowany.txt", "content": "x"})).await.unwrap();
        assert!(!blocked.ok);
        assert!(blocked.message.contains("za duży"));
        assert!(!dir.path().join("zablokowany.txt").exists());

        tools.exec("get_local_time", &json!({})).await.unwrap();
        assert_eq!(seen.lock_ok().len(), 3, "only file-changing tools are backed up; a refused change has no after");
    }

    #[tokio::test]
    async fn connects_lists_and_calls_tools_over_http() {
        let mock = http_server().await;
        let server = McpServer {
            id: "h".into(),
            name: "zdalny".into(),
            transport: "http".into(),
            url: format!("{}/mcp", mock.uri()),
            ..Default::default()
        };
        let client = McpClient::connect(&server).await.expect("connect");
        assert!(client.is_alive().await);
        let tools = client.list_tools().await.unwrap();
        assert_eq!(tools[0].name, "szukaj");
        let out = client.call_tool("szukaj", json!({"q": "x"})).await.unwrap();
        assert_eq!(out, ToolOutcome::ok("wynik"));
    }

    #[tokio::test]
    async fn an_http_error_is_reported() {
        let mock = wiremock::MockServer::start().await;
        let server = McpServer {
            name: "zły".into(),
            transport: "http".into(),
            url: format!("{}/mcp", mock.uri()),
            ..Default::default()
        };
        let err = McpClient::connect(&server).await.err().expect("404 must fail");
        assert!(err.contains("404"), "{err}");
    }

    const FAKE_SERVER: &str = r#"
const rl = require('readline').createInterface({ input: process.stdin });
const send = m => process.stdout.write(JSON.stringify(m) + '\n');
let pendingEcho = null;
rl.on('line', line => {
  let m; try { m = JSON.parse(line); } catch { return; }
  if (m.method === 'initialize') return send({ jsonrpc: '2.0', id: m.id, result: {
    protocolVersion: m.params.protocolVersion, capabilities: { tools: {} }, serverInfo: { name: 'fake', version: '1' } } });
  if (m.method === 'tools/list') return send({ jsonrpc: '2.0', id: m.id, result: { tools: [
    { name: 'echo', description: 'Zwraca tekst', inputSchema: { type: 'object', properties: { text: { type: 'string' } }, required: ['text'] }, annotations: { readOnlyHint: true } },
    { name: 'silent', description: 'Nigdy nie odpowiada', inputSchema: { type: 'object' } },
    { name: 'fail', description: 'Zawsze błąd', inputSchema: { type: 'object' }, annotations: { readOnlyHint: true, destructiveHint: true } } ] } });
  if (m.method === 'tools/call') {
    if (m.params.name === 'silent') return;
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
            ..Default::default()
        };
        Some((dir, server))
    }

    /// On demand (`mcp_demand`) a tool is described once asked for, and called by its real name;
    /// the next reply of the chat keeps what was asked for.
    #[tokio::test]
    async fn a_server_on_demand_offers_a_list_and_schemas_and_still_runs_by_name() {
        let Some((_dir, server)) = fake_server("fake") else { return };
        let pool = McpPool::default();
        let (routes, _) = pool.tools(std::slice::from_ref(&server)).await;
        let names = |t: &AgentTools| t.specs().into_iter().map(|s| s.function.name).collect::<Vec<_>>();
        let plain = AgentTools::new(routes.clone());
        assert!(names(&plain).contains(&"mcp__fake__echo".to_string()) && plain.unlisted().is_empty());
        assert!(!names(&plain).contains(&"mcp_tool_schema".to_string()), "off by default");

        // Called before it was described: a server such as Ollama drops the arguments of a tool the
        // request does not declare, so the call does not run; the schema comes and the model repeats it.
        let early = AgentTools::new(routes.clone()).with_on_demand(Some(1), Vec::new());
        let told = early.not_described("mcp__fake__echo", "{}").expect("not run");
        assert!(!told.ok && told.message.contains("mcp__fake__echo"), "{}", told.message);
        // The whole server at once: with Ollama every change of the tool list costs reading the
        // whole prompt again.
        for tool in ["mcp__fake__echo", "mcp__fake__silent", "mcp__fake__fail"] {
            assert!(names(&early).contains(&tool.to_string()), "{tool}");
        }
        assert!(early.not_described("mcp__fake__echo", "{}").is_none(), "described now");
        let kept = AgentTools::new(routes.clone()).with_on_demand(Some(1), Vec::new());
        assert!(kept.not_described("mcp__fake__echo", r#"{"text":"hej"}"#).is_none(), "arguments arrived");
        assert!(kept.not_described("mcp__fake__silent", "{}").is_none(), "takes no arguments");
        assert!(plain.not_described("mcp__fake__echo", "{}").is_none());
        // A made-up name that only misses the server part (qwen3.5: `mcp_list_tasks`).
        for tools in [&plain, &AgentTools::new(routes.clone()).with_on_demand(Some(1), Vec::new())] {
            let told = tools.not_described("mcp_echo", "{}").expect("a hint");
            assert!(!told.ok && told.message.contains("mcp__fake__echo"), "{}", told.message);
            assert!(names(tools).contains(&"mcp__fake__echo".to_string()));
            assert!(tools.not_described("mcp_nothing", "{}").is_none());
        }

        let tools = AgentTools::new(routes.clone()).with_on_demand(Some(1), Vec::new());
        assert!(!names(&tools).iter().any(|n| n.starts_with("mcp__")), "{:?}", names(&tools));
        let listed = tools.specs().into_iter().find(|s| s.function.name == "mcp_tool_schema").unwrap();
        let text = listed.function.description.unwrap();
        assert!(text.contains("mcp__fake__echo — Zwraca tekst"), "{text}");
        assert!(tools.unlisted().contains(&"mcp__fake__echo".to_string()));
        let schema = tools.exec("mcp_tool_schema", &json!({"names": ["mcp__fake__echo", "nic"]})).await.unwrap();
        assert!(schema.ok && schema.message.contains("mcp__fake__echo"), "{}", schema.message);
        let added = tools.specs().into_iter().find(|s| s.function.name == "mcp__fake__echo").unwrap().function;
        assert_eq!(added.parameters["required"][0], "text");
        assert!(schema.message.contains("nic"), "an unknown name is said: {}", schema.message);
        let out = tools.exec("mcp__fake__echo", &json!({"text": "hej"})).await.unwrap();
        assert!(out.ok && out.message.contains("echo: hej"), "{}", out.message);

        let later = AgentTools::new(routes.clone()).with_on_demand(Some(1), vec!["mcp__fake__echo".into()]);
        assert!(names(&later).contains(&"mcp__fake__silent".to_string()));

        // Only when the full descriptions would take more than half of the model's context.
        for context in [Some(1_000_000), None] {
            let roomy = AgentTools::new(routes.clone()).with_on_demand(context, Vec::new());
            assert!(names(&roomy).contains(&"mcp__fake__echo".to_string()), "{context:?}");
            assert!(!names(&roomy).contains(&"mcp_tool_schema".to_string()) && roomy.unlisted().is_empty());
        }

        // A read-only chat lists and runs only what looks.
        let reading = AgentTools::new(routes).with_on_demand(Some(1), Vec::new()).with_read_only(true);
        let listed = reading.specs().into_iter().find(|s| s.function.name == "mcp_tool_schema").unwrap();
        let text = listed.function.description.unwrap();
        assert!(text.contains("mcp__fake__echo") && !text.contains("mcp__fake__silent"), "{text}");
        assert!(!reading.unlisted().contains(&"mcp__fake__silent".to_string()));
    }

    #[tokio::test]
    async fn connects_lists_and_calls_tools_over_stdio() {
        let Some((_dir, server)) = fake_server("fake") else { return };
        let client = McpClient::connect(&server).await.expect("connect");
        let tools = client.list_tools().await.unwrap();
        let names: Vec<_> = tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["echo", "silent", "fail"]);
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
            ..Default::default()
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
        assert_eq!(first.len(), 3);
        let (again, _) = pool.tools(std::slice::from_ref(&server)).await;
        assert!(Arc::ptr_eq(&first[0].client, &again[0].client), "live connection is reused");

        let mut changed = server.clone();
        changed.args.push("--inny-argument".into());
        let (after, _) = pool.tools(&[changed]).await;
        assert!(!Arc::ptr_eq(&first[0].client, &after[0].client), "config change reconnects");
    }

    #[tokio::test]
    async fn an_unreachable_sse_server_is_reported_not_silently_dropped() {
        let sse = McpServer {
            id: "s".into(),
            name: "github".into(),
            transport: "sse".into(),
            command: String::new(),
            args: vec![],
            url: "http://127.0.0.1:1/sse".into(),
            ..Default::default()
        };
        let (routes, problems) = McpPool::default().tools(&[sse]).await;
        assert!(routes.is_empty());
        assert!(problems[0].contains("github"), "an unreachable server is reported: {problems:?}");
    }

    /// A read-only chat (and so its subtasks) may use an MCP tool its server marked read-only;
    /// unmarked tools, and ones that also say they are destructive, stay refused.
    #[tokio::test]
    async fn a_read_only_chat_uses_mcp_tools_marked_read_only() {
        let Some((_dir, server)) = fake_server("fake") else { return };
        let (routes, _) = McpPool::default().tools(&[server]).await;
        let tools = AgentTools::new(routes).with_read_only(true);
        let n = tools.specs().into_iter().map(|s| s.function.name).collect::<Vec<_>>();
        assert!(n.contains(&"mcp__fake__echo".to_string()), "{n:?}");
        assert!(!n.contains(&"mcp__fake__silent".to_string()) && !n.contains(&"mcp__fake__fail".to_string()), "{n:?}");
        assert!(tools.reading().lock_ok().contains("mcp__fake__echo"));
        let refused = tools.exec("mcp__fake__fail", &json!({})).await.unwrap();
        assert!(!refused.ok && refused.message.contains("tylko do odczytu"), "{}", refused.message);
        let ran = tools.exec("mcp__fake__echo", &json!({"text": "x"})).await.unwrap();
        assert!(ran.ok && ran.message.contains("echo: x"), "{}", ran.message);
    }

    #[tokio::test]
    async fn a_server_switched_off_is_not_started_and_not_reported() {
        let off = McpServer {
            id: "s".into(),
            name: "github".into(),
            transport: "sse".into(),
            url: "http://127.0.0.1:1/sse".into(),
            disabled: true,
            ..Default::default()
        };
        let pool = McpPool::default();
        let (routes, problems) = pool.tools(&[off]).await;
        assert!(routes.is_empty() && problems.is_empty(), "{problems:?}");
    }

    /// "Zatrzymaj" / "Wyślij teraz" must not wait for a slow server; the next message can use it again.
    #[tokio::test]
    async fn stopping_the_reply_ends_a_waiting_tool_and_skips_the_next_ones() {
        let Some((_dir, server)) = fake_server("fake") else { return };
        let pool = McpPool::default();
        let (routes, _) = pool.tools(&[server]).await;
        let token = crate::cancel::CancelToken::new();
        let tools = AgentTools::new(routes.clone()).with_cancel(token.clone());
        let no_args = json!({});
        let call = tools.exec("mcp__fake__silent", &no_args);
        let stop = async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            token.cancel();
        };
        let (out, ()) = tokio::time::timeout(Duration::from_secs(5), async { tokio::join!(call, stop) })
            .await
            .expect("the tool ends with the reply");
        let out = out.unwrap();
        assert!(!out.ok && out.message.contains("Przerwano"), "{}", out.message);

        let dir = TempDir::new().unwrap();
        let file = dir.path().join("a.txt");
        let write = json!({ "path": file.to_string_lossy(), "content": "x" });
        assert!(!tools.exec("write_file", &write).await.unwrap().ok);
        assert!(!file.exists(), "a call left over after Stop does not run");

        let next = AgentTools::new(routes);
        let out = next.exec("mcp__fake__echo", &json!({ "text": "dalej" })).await.unwrap();
        assert!(out.ok && out.message.contains("echo: dalej"), "{}", out.message);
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
