//! MCP server connection probes.
//!
//! A server counts as "responding" (`Połączono`) when:
//! - `stdio`: the process launches and answers an MCP `initialize` call over
//!   stdio; we then try `tools/list` and report the tool count;
//! - `sse` (legacy HTTP+SSE) and `http` (Streamable HTTP): a real MCP handshake
//!   through `McpClient`, then `tools/list` for the tool count.

use crate::config::McpServer;
use std::io::Write;
use std::time::{Duration, Instant};

/// Total budget a stdio server gets to answer `initialize`.
const STDIO_BUDGET: Duration = Duration::from_secs(6);
/// Timeout for the URL check in tests.
#[cfg(test)]
const SSE_PROBE_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone)]
pub struct ProbeResult {
    pub ok: bool,
    pub message: String,
    /// `tools/list` count for stdio servers (None: not known / not a stdio transport).
    pub tools: Option<usize>,
}

impl ProbeResult {
    pub fn ok(message: &str) -> Self {
        Self { ok: true, message: message.to_string(), tools: None }
    }
    pub fn fail(message: &str) -> Self {
        Self { ok: false, message: message.to_string(), tools: None }
    }
}

fn missing_field() -> ProbeResult {
    ProbeResult::fail(&tr!("mcp.missing-field"))
}

/// Validates a server, then delegates the real probe to `probe_fn` so tests
/// never spawn processes or hit the network.
#[cfg(test)]
pub async fn probe_server(r: &McpServer, probe_fn: impl FnOnce(&McpServer) -> ProbeResult) -> ProbeResult {
    let t = r.transport.trim().to_ascii_lowercase();
    match t.as_str() {
        "stdio" => {
            if r.name.trim().is_empty() || r.command.trim().is_empty() {
                return missing_field();
            }
            probe_fn(r)
        }
        "sse" => {
            if r.name.trim().is_empty() || r.url.trim().is_empty() {
                return missing_field();
            }
            fetch_probe(r.url.trim()).await
        }
        other => ProbeResult::fail(&tr!("mcp.unknown-transport", other)),
    }
}

/// Production entry: validates the input and dispatches to the real probe.
pub async fn probe(r: &McpServer) -> ProbeResult {
    let t = r.transport.trim().to_ascii_lowercase();
    match t.as_str() {
        "stdio" => {
            if r.name.trim().is_empty() || r.command.trim().is_empty() {
                return missing_field();
            }
            probe_stdio(r).await
        }
        "sse" => {
            if r.name.trim().is_empty() || r.url.trim().is_empty() {
                return missing_field();
            }
            probe_http(r).await
        }
        "http" => {
            if r.name.trim().is_empty() || r.url.trim().is_empty() {
                return missing_field();
            }
            probe_http(r).await
        }
        other => ProbeResult::fail(&tr!("mcp.unknown-transport", other)),
    }
}

/// Streamable HTTP or legacy SSE: a real MCP handshake and the tool list.
pub async fn probe_http(r: &McpServer) -> ProbeResult {
    let client = match crate::mcp_client::McpClient::connect(r).await {
        Ok(c) => c,
        Err(e) => return ProbeResult::fail(&e),
    };
    match client.list_tools().await {
        Ok(tools) => {
            let n = tools.len();
            ProbeResult {
                ok: true,
                message: tr!("mcp.responds-tools", tools = tr!("mcp.tools", count = n)),
                tools: Some(n),
            }
        }
        Err(e) => ProbeResult::fail(&tr!("mcp.tools-failed", e)),
    }
}

// ---------------------------------------------------------------------------
// stdio: launch + minimal MCP handshake (initialize → tools/list)
// ---------------------------------------------------------------------------

/// Real stdio probe. Runs off the async runtime so a hanging binary cannot
/// stall the app.
pub async fn probe_stdio(r: &McpServer) -> ProbeResult {
    let r = r.clone();
    tokio::task::spawn_blocking(move || stdio_probe_sync(&r, STDIO_BUDGET))
        .await
        .unwrap_or_else(|e| ProbeResult::fail(&tr!("mcp.spawn-failed", e)))
}

/// The process for a stdio MCP server: stdin/stdout piped (JSON-RPC), stderr
/// discarded (an unread pipe could block the server), no console window.
/// The servers a chat uses and the names of those it switched off (`sessions.mcp_off`, ids): the
/// first are started and offered to the model, the second only named in the prompt.
pub fn split_by_choice(all: &[McpServer], off: &[String]) -> (Vec<McpServer>, Vec<String>) {
    // A server switched off in the settings is not there for any chat.
    let all: Vec<McpServer> = all.iter().filter(|s| !s.disabled).cloned().collect();
    let (off_servers, on): (Vec<&McpServer>, Vec<&McpServer>) = all.iter().partition(|s| off.contains(&s.id));
    (on.into_iter().cloned().collect(), off_servers.into_iter().map(|s| s.name.clone()).collect())
}

pub fn server_command(r: &McpServer) -> std::process::Command {
    use std::process::{Command, Stdio};

    let mut cmd = if r.command.to_ascii_lowercase().ends_with(".exe")
        || r.command.contains('/')
        || r.command.contains('\\')
        || r.command.contains('.')
    {
        let mut c = Command::new(&r.command);
        c.args(&r.args);
        c
    } else {
        // Bare name (npx, node, uvx…) on Windows usually lives as .cmd/.bat —
        // only `cmd /c` resolves it through PATHEXT.
        #[cfg(windows)]
        {
            let mut c = Command::new("cmd");
            c.arg("/c").arg(&r.command).args(&r.args);
            c
        }
        #[cfg(not(windows))]
        {
            let mut c = Command::new(&r.command);
            c.args(&r.args);
            c
        }
    };
    cmd.envs(&r.env);
    if !r.cwd.is_empty() {
        cmd.current_dir(&r.cwd);
    }
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn stdio_probe_sync(r: &McpServer, budget: Duration) -> ProbeResult {
    let mut cmd = server_command(r);

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return ProbeResult::fail(&tr!("mcp.cannot-run", command = r.command, e)),
    };

    let result = handshake_with(&mut child, budget, &r.command);
    let _ = child.kill();
    let _ = child.wait();
    result
}

/// Minimal MCP client: `initialize`, then `tools/list`. Returns the outcome.
fn handshake_with(child: &mut std::process::Child, budget: Duration, command: &str) -> ProbeResult {
    use std::io::{BufRead, BufReader};
    use std::sync::mpsc;

    let stdin = child.stdin.take();
    let stdout = match child.stdout.take() {
        Some(o) => o,
        None => return ProbeResult::fail(&tr!("mcp.no-output")),
    };

    // Line reader on its own thread — `read_line` blocks, so the deadline can
    // only be enforced on the receiving side.
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    {
        let reader = BufReader::new(stdout);
        std::thread::spawn(move || {
            for line in reader.lines() {
                match line {
                    Ok(l) => {
                        if tx.send(l.into_bytes()).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });
    }
    let stdin = match stdin {
        Some(s) => s,
        None => return ProbeResult::fail(&tr!("mcp.no-input")),
    };

    let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"lLLM","version":"0.1.0"}}}"#;
    let initialized = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
    let tools_list = r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#;

    let mut stdin = stdin;
    let mut send = |line: &str| -> Result<(), std::io::Error> {
        stdin.write_all(line.as_bytes())?;
        stdin.write_all(b"\n")?;
        stdin.flush()
    };

    let deadline = Instant::now() + budget;
    if send(init).is_err() {
        return ProbeResult::fail(&tr!("mcp.cannot-start", command));
    }
    let mut init_seen = false;
    let mut tools: Option<usize> = None;
    let mut tools_sent = false;

    while Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(150)) {
            Ok(bytes) => {
                let line = String::from_utf8_lossy(&bytes);
                let v: Option<serde_json::Value> = serde_json::from_str(line.trim()).ok();
                let Some(v) = v else { continue };
                if let Some(id) = v.get("id").and_then(|i| i.as_i64()) {
                    if id == 1 && (v.get("result").is_some() || v.get("error").is_some()) {
                        init_seen = true;
                        if !tools_sent {
                            let _ = send(initialized);
                            let _ = send(tools_list);
                            tools_sent = true;
                        }
                    }
                    if id == 2 {
                        if let Some(n) = v.pointer("/result/tools").and_then(|t| t.as_array()).map(|a| a.len()) {
                            tools = Some(n);
                        }
                        if init_seen {
                            break; // full handshake done
                        }
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if tools_sent && Instant::now() > deadline - Duration::from_millis(300) {
                    break; // give up on tools/list, keep what we have
                }
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break, // stdout closed
        }
    }

    if !init_seen {
        // No initialize answer: process died early or speaks no JSON-RPC.
        return ProbeResult::fail(&tr!("mcp.no-handshake", command));
    }

    match tools {
        Some(n) if n > 0 => ProbeResult {
            ok: true,
            message: tr!("mcp.responds-tools", tools = tr!("mcp.tools", count = n)),
            tools: Some(n),
        },
        Some(0) => {
            let mut r = ProbeResult::ok(&tr!("mcp.responds-tools", tools = tr!("mcp.tools", count = 0)));
            r.tools = Some(0);
            r
        }
        _ => ProbeResult::ok(&tr!("mcp.responds")),
    }
}

/// URL check used by `probe_server` in tests (the app probes through `McpClient`).
#[cfg(test)]
pub async fn fetch_probe(url: &str) -> ProbeResult {
    if url.starts_with("http://") || url.starts_with("https://") {
        match reqwest::ClientBuilder::new().timeout(SSE_PROBE_TIMEOUT).build() {
            Ok(client) => match client.get(url).send().await {
                Ok(resp) if resp.status().is_success() => ProbeResult::ok(&tr!("mcp.responds")),
                Ok(resp) => ProbeResult::fail(&tr!("mcp.http-status", status = resp.status())),
                Err(e) => ProbeResult::fail(&tr!("mcp.connect-failed", url, e)),
            },
            Err(e) => ProbeResult::fail(&tr!("mcp.http-client", e)),
        }
    } else {
        ProbeResult::fail(&tr!("mcp.bad-url", url))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn servers_switched_off_for_a_chat_are_left_out_and_named() {
        let server = |id: &str, name: &str| McpServer { id: id.into(), name: name.into(), ..Default::default() };
        let all = [server("1", "lmock"), server("2", "blender"), server("3", "playwright")];
        let (on, off) = split_by_choice(&all, &["2".into(), "gone".into()]);
        assert_eq!(on.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["lmock", "playwright"]);
        assert_eq!(off, ["blender"]);
        let mut gone = server("4", "sculta");
        gone.disabled = true;
        let with_gone = [all.to_vec(), vec![gone]].concat();
        let (on, off) = split_by_choice(&with_gone, &["2".into()]);
        assert_eq!((on.len(), off), (2, vec!["blender".to_string()]), "off in the settings: in no chat, not named");
        let (on, off) = split_by_choice(&all, &[]);
        assert_eq!((on.len(), off.len()), (3, 0), "no choice = every server, as before");
    }

    use super::*;

    #[test]
    fn server_command_passes_env_and_working_directory() {
        let mut server = McpServer { command: "node".into(), cwd: "C:/Temp".into(), ..Default::default() };
        server.env.insert("API_KEY".into(), "sekret".into());
        let cmd = server_command(&server);
        let envs: Vec<_> = cmd.get_envs().collect();
        assert!(envs.contains(&(std::ffi::OsStr::new("API_KEY"), Some(std::ffi::OsStr::new("sekret")))));
        assert_eq!(cmd.get_current_dir(), Some(std::path::Path::new("C:/Temp")));
        let plain = server_command(&McpServer { command: "node".into(), ..Default::default() });
        assert_eq!(plain.get_current_dir(), None);
    }

    fn server(transport: &str, command: &str, url: &str) -> McpServer {
        McpServer {
            id: "t1".into(),
            name: "test".into(),
            transport: transport.into(),
            command: command.into(),
            args: Vec::new(),
            url: url.into(),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn stdio_requires_command() {
        let r = server("stdio", "", "");
        let out = probe_server(&r, |_| ProbeResult::ok("x")).await;
        assert!(!out.ok);
        assert!(out.message.contains("Podaj nazwę"));
    }

    #[tokio::test]
    async fn sse_requires_url() {
        let r = server("sse", "", "");
        let out = probe_server(&r, |_| ProbeResult::ok("x")).await;
        assert!(!ok_true(&out));
        assert!(out.message.contains("Podaj nazwę"));
    }

    fn ok_true(p: &ProbeResult) -> bool {
        p.ok
    }

    #[tokio::test]
    async fn unknown_transport_fails() {
        let r = server("ws", "", "");
        let out = probe_server(&r, |_| ProbeResult::ok("x")).await;
        assert!(!out.ok);
        assert!(out.message.contains("Nieznany transport"));
    }

    #[tokio::test]
    async fn sse_rejects_non_http_url() {
        let r = server("sse", "", "ftp://host/x");
        let out = probe_server(&r, |_| ProbeResult::ok("x")).await;
        assert!(!out.ok);
        assert!(out.message.contains("Nieprawidłowy adres"));
    }

    #[tokio::test]
    async fn sse_ok_on_2xx() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let mock = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/sse"))
            .respond_with(ResponseTemplate::new(200))
            .expect(1)
            .mount(&mock)
            .await;

        let r = server("sse", "", &format!("{}/sse", mock.uri()));
        let out = probe_server(&r, |_| ProbeResult::ok("x")).await;
        assert!(out.ok, "2xx must count as responding: {}", out.message);
        assert!(out.message.contains("odpowiada"));
        assert!(out.tools.is_none());
    }

    #[tokio::test]
    async fn sse_fails_on_http_error_status() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let mock = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/sse"))
            .respond_with(ResponseTemplate::new(500))
            .expect(1)
            .mount(&mock)
            .await;

        let r = server("sse", "", &format!("{}/sse", mock.uri()));
        let out = probe_server(&r, |_| ProbeResult::ok("x")).await;
        assert!(!out.ok);
        assert!(out.message.contains("500"));
    }

    #[tokio::test]
    async fn sse_fails_when_unreachable() {
        // Port 1 — nothing listens there.
        let r = server("sse", "", "http://127.0.0.1:1/never");
        let out = probe_server(&r, |_| ProbeResult::ok("x")).await;
        assert!(!out.ok);
        assert!(out.message.contains("Nie udało się połączyć"));
    }

    #[test]
    fn stdio_handshake_against_fake_mcp_server() {
        // Skips itself when `node` is not on PATH; runs for real elsewhere.
        let fake = r#"
let buf='';
process.stdin.setEncoding('utf8');
process.stdin.on('data', d => {
  buf += d;
  let i;
  while ((i = buf.indexOf('\n')) >= 0) {
    const line = buf.slice(0, i);
    buf = buf.slice(i + 1);
    let m;
    try { m = JSON.parse(line); } catch { continue; }
    if (!m.id) continue;
    if (m.method === 'initialize') {
      process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: m.id, result: {
        protocolVersion: m.params.protocolVersion,
        capabilities: {}, serverInfo: { name: 'fake-mcp', version: '0.0.1' } } }) + '\n');
    } else if (m.method === 'tools/list') {
      process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: m.id, result: {
        tools: [
          { name: 'tool-a', description: 'a' },
          { name: 'tool-b', description: 'b' },
          { name: 'tool-c', description: 'c' }
        ] } }) + '\n');
    }
  }
});
"#;
        let Some(node) = find_on_path("node") else {
            eprintln!("node not on PATH — skipping stdio handshake test");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fake_mcp.js");
        std::fs::write(&script, fake).unwrap();

        let srv = McpServer {
            id: String::new(),
            name: "fake".into(),
            transport: "stdio".into(),
            command: node,
            args: vec![script.to_string_lossy().to_string()],
            url: String::new(),
            ..Default::default()
        };
        let out =
            tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(probe_stdio(&srv));
        println!("fake probe: ok={}, msg={}", out.ok, out.message);
        assert!(out.ok, "stdio handshake must succeed against a real MCP resp.: {}", out.message);
        assert_eq!(out.tools, Some(3));
        assert!(out.message.contains("3 narzędzia"));
    }

    #[cfg(windows)]
    fn find_on_path(name: &str) -> Option<String> {
        let path_var = std::env::var_os("PATH")?;
        for dir in std::env::split_paths(&path_var) {
            for ext in ["exe", "cmd", "bat"] {
                let candidate = dir.join(format!("{name}.{ext}"));
                if candidate.is_file() {
                    return Some(candidate.to_string_lossy().to_string());
                }
            }
        }
        None
    }

    #[cfg(not(windows))]
    fn find_on_path(name: &str) -> Option<String> {
        let path_var = std::env::var_os("PATH")?;
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate.to_string_lossy().to_string());
            }
        }
        None
    }
}
