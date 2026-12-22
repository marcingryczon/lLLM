//! Local "function-calling" tools usable in agent mode.
//!
//! Each tool is pure testable: `fn execute(name, args_json) -> Result<ToolOutcome, ToolError>`.
//! The agent layer wires the model's `tool_calls` into these.

/// A tool's output, in a form safe to feed back to the model.
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct ToolOutcome {
    pub ok: bool,
    pub message: String,
    /// A picture for the model (`data:` URL, e.g. a screenshot). Never stored or sent to the UI:
    /// `agent::run_agent` shows it to the model in this run only.
    #[serde(skip)]
    pub image: Option<String>,
}

impl ToolOutcome {
    pub fn ok(message: impl Into<String>) -> Self {
        Self { ok: true, message: message.into(), image: None }
    }
    pub fn err(message: impl Into<String>) -> Self {
        Self { ok: false, message: message.into(), image: None }
    }
    pub fn with_image(mut self, data_url: String) -> Self {
        self.image = Some(data_url);
        self
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    #[error("unknown tool: {0}")]
    Unknown(String),
    #[error("invalid arguments: {0}")]
    BadArgs(String),
}

/// `ToolSpec`s advertised to the model (OpenAI function-calling schema).
/// "Mniej narzędzi" (a chat or its assistant): the model gets the core tools only — files, search,
/// commands, the plan, and what the user switched on by hand (internet, memory, documents,
/// computer). Git, background processes, MCP servers and their management, and subtasks are left
/// out: a shorter list means a shorter prompt and fewer wrong calls from small local models.
pub fn left_out_when_lean(name: &str) -> bool {
    name.starts_with("git_")
        || name.starts_with("mcp_")
        || crate::procs::is_process_tool(name)
        || name == crate::delegate::TOOL
}

/// The group of built-in tools a chat can switch off (`sessions.tools_off`) `name` belongs to;
/// `None` = the core tools (files, search, commands, plan) and what has a switch of its own.
/// MCP servers are chosen one by one (`sessions.mcp_off`).
pub fn group_of(name: &str) -> Option<&'static str> {
    Some(match name {
        _ if name.starts_with("git_") => "git",
        _ if crate::procs::is_process_tool(name) => "processes",
        _ if crate::mcp_admin::is_admin_tool(name) => "mcp-admin",
        crate::delegate::TOOL => "delegate",
        _ if crate::memory::is_memory_tool(name) => "memory",
        _ if crate::desktop::is_desktop_tool(name) => "computer",
        _ => return None,
    })
}

pub fn tool_specs() -> Vec<crate::client::ToolSpec> {
    use crate::client::{ToolFunctionSpec, ToolSpec};
    let mut specs = vec![
        ToolSpec {
            r#type: "function".into(),
            function: ToolFunctionSpec {
                name: "get_local_time".into(),
                description: Some(tr!("tools.d-time")),
                parameters: serde_json::json!({ "type": "object", "properties": {} }),
            },
        },
        ToolSpec {
            r#type: "function".into(),
            function: ToolFunctionSpec {
                name: "list_directory".into(),
                description: Some(tr!("tools.d-list")),
                parameters: serde_json::json!({
                    "type":"object",
                    "properties":{"path":{"type":"string","description": tr!("tools.a-list-path")}},
                    "required":["path"]
                }),
            },
        },
        ToolSpec {
            r#type: "function".into(),
            function: ToolFunctionSpec {
                name: "read_file".into(),
                description: Some(tr!("tools.d-read")),
                parameters: serde_json::json!({
                    "type":"object",
                    "properties":{
                        "path":{"type":"string"},
                        "max_chars":{"type":"integer","description": tr!("tools.a-max-chars"),"default":20000},
                        "offset":{"type":"integer","description": tr!("tools.a-offset")},
                        "limit":{"type":"integer","description": tr!("tools.a-limit")}
                    },
                    "required":["path"]
                }),
            },
        },
        spec(
            "search_files",
            &tr!("tools.d-search"),
            serde_json::json!({
                "type":"object",
                "properties":{
                    "path":{"type":"string","description": tr!("tools.a-search-path")},
                    "pattern":{"type":"string","description": tr!("tools.a-pattern")},
                    "glob":{"type":"string","description": tr!("tools.a-glob")}
                },
                "required":["path","pattern"]
            }),
        ),
        spec(
            "write_file",
            &tr!("tools.d-write"),
            serde_json::json!({
                "type":"object",
                "properties":{"path":{"type":"string"},"content":{"type":"string"}},
                "required":["path","content"]
            }),
        ),
        spec(
            "edit_file",
            &tr!("tools.d-edit"),
            serde_json::json!({
                "type":"object",
                "properties":{
                    "path":{"type":"string"},
                    "old_text":{"type":"string","description": tr!("tools.a-old-text")},
                    "new_text":{"type":"string"}
                },
                "required":["path","old_text","new_text"]
            }),
        ),
        spec(
            "run_command",
            &tr!("tools.d-run"),
            serde_json::json!({
                "type":"object",
                "properties":{
                    "command":{"type":"string"},
                    "cwd":{"type":"string","description": tr!("tools.a-cwd")}
                },
                "required":["command"]
            }),
        ),
    ];
    specs.extend(crate::git::tool_specs());
    specs
}

fn spec(name: &str, description: &str, parameters: serde_json::Value) -> crate::client::ToolSpec {
    crate::client::ToolSpec {
        r#type: "function".into(),
        function: crate::client::ToolFunctionSpec {
            name: name.into(),
            description: Some(description.into()),
            parameters,
        },
    }
}

/// Like [`execute`], plus the tools that need to await (shell commands).
/// `cancel` is the reply's token: "Zatrzymaj" stops a running shell command too.
pub async fn execute_async(
    name: &str,
    args: &serde_json::Value,
    cancel: &crate::cancel::CancelToken,
) -> Result<ToolOutcome, ToolError> {
    match name {
        "run_command" => run_command(args, COMMAND_TIMEOUT, cancel).await,
        _ => execute(name, args),
    }
}

/// Dispatch a tool by name.
pub fn execute(name: &str, args: &serde_json::Value) -> Result<ToolOutcome, ToolError> {
    match name {
        "get_local_time" => Ok(get_local_time(args)),
        "list_directory" => list_directory(args),
        "read_file" => read_file(args),
        "search_files" => search_files(args),
        "write_file" => write_file(args),
        "edit_file" => edit_file(args),
        "run_command" => Err(ToolError::BadArgs("run_command must be awaited (execute_async)".into())),
        git if crate::git::is_git_tool(git) => crate::git::execute(git, args),
        other => Err(ToolError::Unknown(other.to_string())),
    }
}

fn get_local_time(_args: &serde_json::Value) -> ToolOutcome {
    ToolOutcome::ok(format_local_time(&chrono::Local::now()))
}

/// The weekday of `t` in the interface language (`date.weekdays`: Monday first, comma-separated).
fn weekday<Tz: chrono::TimeZone>(t: &chrono::DateTime<Tz>) -> String {
    use chrono::Datelike;
    let days = tr!("date.weekdays");
    days.split(',').nth(t.weekday().num_days_from_monday() as usize).unwrap_or_default().trim().to_string()
}

/// ISO 8601 with the UTC offset and the weekday, e.g.
/// `2026-11-29T21:41:40+01:00 (Sunday)` — the model must not guess the time zone.
pub fn format_local_time<Tz: chrono::TimeZone>(t: &chrono::DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    format!("{} ({})", t.format("%Y-%m-%dT%H:%M:%S%:z"), weekday(t))
}

/// The date with the weekday, e.g. `2026-12-05 (Saturday)` — for the system prompt, which must
/// not change during the day (a clock there would defeat the server's prompt cache).
pub fn format_local_date<Tz: chrono::TimeZone>(t: &chrono::DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    format!("{} ({})", t.format("%Y-%m-%d"), weekday(t))
}

fn list_directory(args: &serde_json::Value) -> Result<ToolOutcome, ToolError> {
    let path = args.get("path").and_then(|v| v.as_str()).ok_or_else(|| ToolError::BadArgs("missing 'path'".into()))?;
    let rd = std::fs::read_dir(path).map_err(|e| ToolError::BadArgs(e.to_string()))?;
    let mut lines: Vec<String> = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let suffix =
            if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) { "/".to_string() } else { String::new() };
        lines.push(format!("{name}{suffix}"));
    }
    lines.sort();
    Ok(ToolOutcome::ok(lines.join("\n")))
}

fn read_file(args: &serde_json::Value) -> Result<ToolOutcome, ToolError> {
    let path = args.get("path").and_then(|v| v.as_str()).ok_or_else(|| ToolError::BadArgs("missing 'path'".into()))?;
    let max = args.get("max_chars").and_then(|v| v.as_u64()).unwrap_or(20_000) as usize;
    // Missing/unreadable file is a tool-level error (fed back to the model),
    // not an argument error.
    let file = std::path::Path::new(path);
    // A piece of the file by line numbers (from 1), so no shell is needed to look further down.
    let offset = args.get("offset").and_then(|v| v.as_u64()).filter(|n| *n > 0);
    let limit = args.get("limit").and_then(|v| v.as_u64()).filter(|n| *n > 0);
    if crate::attachments::is_document(path) {
        return Ok(match read_document(file) {
            Ok(text) if offset.is_some() || limit.is_some() => lines_of(text.as_bytes(), offset, limit, max),
            Ok(text) => match text.char_indices().nth(max) {
                Some((cut, _)) => ToolOutcome::ok(format!(
                    "{}
… (truncated; read on with offset and limit)",
                    &text[..cut]
                )),
                None => ToolOutcome::ok(text),
            },
            Err(e) => ToolOutcome::err(tr!("tools.read-failed", e)),
        });
    }
    // A picture goes to the model like a screenshot (scaled; seen with the next message).
    if file_head(file).as_deref().and_then(crate::attachments::image_mime).is_some() {
        return Ok(read_image(file).unwrap_or_else(|e| ToolOutcome::err(tr!("tools.read-failed", e))));
    }
    if offset.is_some() || limit.is_some() {
        return Ok(match std::fs::File::open(file) {
            Ok(f) => lines_of(std::io::BufReader::new(f), offset, limit, max),
            Err(e) => ToolOutcome::err(tr!("tools.read-failed", e)),
        });
    }
    match read_text_prefix(file, max) {
        Ok((text, false)) => Ok(ToolOutcome::ok(text)),
        Ok((text, true)) => Ok(ToolOutcome::ok(format!(
            "{text}
… (truncated; read on with offset and limit)"
        ))),
        Err(e) => Ok(ToolOutcome::err(tr!("tools.read-failed", e))),
    }
}

/// `limit` lines starting at line `offset`, at most `max_chars` characters. Lines before them are
/// passed over without being kept, so a long file costs only the piece asked for.
fn lines_of(mut text: impl std::io::BufRead, offset: Option<u64>, limit: Option<u64>, max_chars: usize) -> ToolOutcome {
    use std::io::BufRead;
    let first = offset.unwrap_or(1);
    let (mut out, mut chars, mut number, mut line) = (String::new(), 0, 0u64, Vec::new());
    loop {
        line.clear();
        let cap = max_chars.saturating_mul(4).saturating_add(4) as u64;
        // One endless line must not fill the memory: the rest of it is skipped.
        let read = match std::io::Read::take(&mut text, cap).read_until(b'\n', &mut line) {
            Ok(n) => n,
            Err(e) => return ToolOutcome::err(tr!("tools.read-failed", e)),
        };
        if read == 0 {
            break;
        }
        let whole = line.ends_with(b"\n") || (read as u64) < cap;
        if !whole {
            if let Err(e) = text.skip_until(b'\n') {
                return ToolOutcome::err(tr!("tools.read-failed", e));
            }
        }
        number += 1;
        if number < first {
            continue;
        }
        if limit.is_some_and(|l| number - first >= l) {
            break;
        }
        let shown = match std::str::from_utf8(&line) {
            Ok(s) => s,
            Err(e) if !whole && e.error_len().is_none() => {
                std::str::from_utf8(&line[..e.valid_up_to()]).unwrap_or_default()
            }
            Err(_) => return ToolOutcome::err(tr!("tools.read-failed", e = "not a UTF-8 text file")),
        };
        for c in shown.chars() {
            if chars == max_chars {
                return ToolOutcome::ok(format!("{out}\n… (truncated; read on with offset and limit)"));
            }
            out.push(c);
            chars += 1;
        }
    }
    if number < first {
        return ToolOutcome::err(tr!("tools.past-end", lines = number));
    }
    ToolOutcome::ok(out)
}

/// A picture file for the model: decoded, scaled to `desktop::SHOT_SIDE`, sent as JPEG.
fn read_image(path: &std::path::Path) -> Result<ToolOutcome, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > crate::attachments::MAX_FILE_BYTES as u64 {
        return Err(tr!("tools.too-large", mb = crate::attachments::MAX_FILE_BYTES / 1024 / 1024));
    }
    let picture = image::open(path).map_err(|e| e.to_string())?.to_rgba8();
    let (width, height) = picture.dimensions();
    let url = crate::desktop::picture_url(&picture, crate::desktop::SHOT_SIDE)?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(ToolOutcome::ok(tr!("tools.read-image", name, width, height)).with_image(url))
}

/// Text of a PDF/Office document, extracted like a composer attachment.
fn read_document(path: &std::path::Path) -> Result<String, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > crate::attachments::MAX_FILE_BYTES as u64 {
        return Err(tr!("tools.too-large", mb = crate::attachments::MAX_FILE_BYTES / 1024 / 1024));
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    crate::attachments::prepare(&name, &bytes).map(|p| p.text.trim().to_string())
}

/// The first bytes of a file (enough to recognise an image), `None` when unreadable.
fn file_head(path: &std::path::Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut head = Vec::new();
    std::fs::File::open(path).ok()?.take(16).read_to_end(&mut head).ok()?;
    Some(head)
}

/// The first `max_chars` characters of a UTF-8 file and whether more follow.
/// Reads at most `4 * max_chars + 4` bytes — enough for `max_chars + 1` characters —
/// so a huge file is never loaded whole.
fn read_text_prefix(path: &std::path::Path, max_chars: usize) -> std::io::Result<(String, bool)> {
    use std::io::Read;
    let limit = max_chars.saturating_mul(4).saturating_add(4) as u64;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?.take(limit).read_to_end(&mut bytes)?;
    let text = match std::str::from_utf8(&bytes) {
        Ok(t) => t,
        // Cut inside the last character by the byte limit: drop that partial character.
        Err(e) if e.error_len().is_none() => std::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap_or_default(),
        Err(_) => return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "not a UTF-8 text file")),
    };
    match text.char_indices().nth(max_chars) {
        Some((cut, _)) => Ok((text[..cut].to_string(), true)),
        None => Ok((text.to_string(), false)),
    }
}

fn str_arg<'a>(args: &'a serde_json::Value, key: &str) -> Result<&'a str, ToolError> {
    args.get(key).and_then(|v| v.as_str()).ok_or_else(|| ToolError::BadArgs(format!("missing '{key}'")))
}

/// Folders never worth searching (dependencies, build output, VCS data).
pub(crate) const SKIP_DIRS: [&str; 6] = [".git", "node_modules", "target", "dist", ".angular", "__pycache__"];
const MAX_MATCHES: usize = 200;
const MAX_SEARCH_FILE_BYTES: u64 = 2 * 1024 * 1024;

fn search_files(args: &serde_json::Value) -> Result<ToolOutcome, ToolError> {
    search_files_within(args, &|_| true)
}

/// `search_files` passing over what `keep` rejects (the executor: links leading out of its folder).
pub(crate) fn search_files_within(
    args: &serde_json::Value,
    keep: &dyn Fn(&std::path::Path) -> bool,
) -> Result<ToolOutcome, ToolError> {
    let root = std::path::PathBuf::from(str_arg(args, "path")?);
    let pattern = str_arg(args, "pattern")?;
    let re = regex::RegexBuilder::new(pattern)
        .case_insensitive(true)
        .build()
        .or_else(|_| regex::RegexBuilder::new(&regex::escape(pattern)).case_insensitive(true).build())
        .map_err(|e| ToolError::BadArgs(e.to_string()))?;
    let glob = args.get("glob").and_then(|v| v.as_str()).map(glob_regex);
    if !root.exists() {
        return Ok(ToolOutcome::err(tr!("tools.no-path", path = root.display())));
    }
    let mut hits = Vec::new();
    let mut stack = vec![root];
    while let Some(path) = stack.pop() {
        if hits.len() >= MAX_MATCHES {
            break;
        }
        if !keep(&path) {
            continue;
        }
        if path.is_dir() {
            let Ok(rd) = std::fs::read_dir(&path) else { continue };
            let mut children: Vec<_> = rd
                .flatten()
                .filter(|e| !SKIP_DIRS.contains(&e.file_name().to_string_lossy().as_ref()))
                .map(|e| e.path())
                .collect();
            children.sort();
            children.reverse(); // the stack pops in name order
            stack.extend(children);
            continue;
        }
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if glob.as_ref().is_some_and(|g| !g.is_match(&name)) {
            continue;
        }
        if std::fs::metadata(&path).map(|m| m.len() > MAX_SEARCH_FILE_BYTES).unwrap_or(true) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else { continue };
        if bytes.contains(&0) {
            continue; // binary
        }
        let text = String::from_utf8_lossy(&bytes);
        for (i, line) in text.lines().enumerate() {
            if re.is_match(line) {
                let line: String = line.trim().chars().take(300).collect();
                hits.push(format!("{}:{}: {line}", path.display(), i + 1));
                if hits.len() >= MAX_MATCHES {
                    break;
                }
            }
        }
    }
    Ok(ToolOutcome::ok(match hits.len() {
        0 => tr!("tools.no-matches"),
        n if n >= MAX_MATCHES => format!("{}\n… ({})", hits.join("\n"), tr!("tools.first-matches", max = MAX_MATCHES)),
        _ => hits.join("\n"),
    }))
}

/// `*.rs`, `test_?.py` → a whole-name regex (case-insensitive, like Windows).
fn glob_regex(glob: &str) -> regex::Regex {
    let mut re = String::from("(?i)^");
    for c in glob.chars() {
        match c {
            '*' => re.push_str(".*"),
            '?' => re.push('.'),
            c => re.push_str(&regex::escape(&c.to_string())),
        }
    }
    re.push('$');
    regex::Regex::new(&re).unwrap_or_else(|_| regex::Regex::new("^$").expect("static regex"))
}

fn write_file(args: &serde_json::Value) -> Result<ToolOutcome, ToolError> {
    let path = std::path::Path::new(str_arg(args, "path")?);
    let content = str_arg(args, "content")?;
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        if let Err(e) = std::fs::create_dir_all(parent) {
            return Ok(ToolOutcome::err(tr!("tools.no-folder", e)));
        }
    }
    Ok(match std::fs::write(path, content) {
        Ok(()) => ToolOutcome::ok(tr!("tools.written", path = path.display(), bytes = content.len())),
        Err(e) => ToolOutcome::err(tr!("tools.write-failed", e)),
    })
}

fn edit_file(args: &serde_json::Value) -> Result<ToolOutcome, ToolError> {
    let path = std::path::Path::new(str_arg(args, "path")?);
    let old = str_arg(args, "old_text")?;
    let new = str_arg(args, "new_text")?;
    if old.is_empty() {
        return Err(ToolError::BadArgs("'old_text' must not be empty".into()));
    }
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => return Ok(ToolOutcome::err(tr!("tools.read-failed", e))),
    };
    Ok(match text.matches(old).count() {
        0 => ToolOutcome::err(tr!("tools.edit-not-found")),
        1 => match std::fs::write(path, text.replacen(old, new, 1)) {
            Ok(()) => ToolOutcome::ok(tr!("tools.edited", path = path.display())),
            Err(e) => ToolOutcome::err(tr!("tools.write-failed", e)),
        },
        n => ToolOutcome::err(tr!("tools.edit-ambiguous", n)),
    })
}

/// How long a shell command may run.
pub const COMMAND_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);
const MAX_COMMAND_OUTPUT_CHARS: usize = 20_000;

#[cfg(test)]
pub async fn run_command_with_timeout(
    args: &serde_json::Value,
    timeout: std::time::Duration,
) -> Result<ToolOutcome, ToolError> {
    run_command(args, timeout, &crate::cancel::CancelToken::new()).await
}

/// Runs a shell command until it ends, `timeout` passes or `cancel` is tripped
/// (the last two stop the whole process tree).
pub async fn run_command(
    args: &serde_json::Value,
    timeout: std::time::Duration,
    cancel: &crate::cancel::CancelToken,
) -> Result<ToolOutcome, ToolError> {
    let command = str_arg(args, "command")?;
    let mut cmd = tokio::process::Command::from(crate::shell::command(command));
    if let Some(cwd) = args.get("cwd").and_then(|v| v.as_str()).filter(|c| !c.is_empty()) {
        cmd.current_dir(cwd);
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        // No `kill_on_drop`: on timeout the future (and the child) is dropped first,
        // which would kill only `cmd.exe` and orphan the real program before
        // `kill_process_tree` could find it through its parent.
        .stderr(std::process::Stdio::piped());
    let child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Ok(ToolOutcome::err(tr!("tools.command-failed", e))),
    };
    let pid = child.id();
    // `cmd /C` runs the real program as its child: stopping means killing the whole tree.
    let stop = |message: String| {
        if let Some(pid) = pid {
            kill_process_tree(pid);
        }
        Ok(ToolOutcome::err(message))
    };
    let output = tokio::select! {
        biased;
        _ = cancel.cancelled() => return stop(tr!("tools.command-stopped")),
        waited = tokio::time::timeout(timeout, child.wait_with_output()) => match waited {
            Err(_) => {
                return stop(tr!("tools.command-timeout", seconds = timeout.as_secs_f32()))
            }
            Ok(Err(e)) => return Ok(ToolOutcome::err(tr!("tools.command-failed", e))),
            Ok(Ok(o)) => o,
        },
    };
    let code = output.status.code().map_or(tr!("tools.no-exit-code"), |c| c.to_string());
    let mut text = tr!("tools.exit-code", code);
    for (label, bytes) in [("stdout", &output.stdout), ("stderr", &output.stderr)] {
        let s = crate::shell::decode(bytes);
        let s = s.trim_end();
        if !s.is_empty() {
            let shown = crate::shell::clip_middle(s, MAX_COMMAND_OUTPUT_CHARS, |n| tr!("tools.cut-middle", n));
            text.push_str(&format!("\n--- {label} ---\n{shown}"));
        }
    }
    Ok(if output.status.success() { ToolOutcome::ok(text) } else { ToolOutcome::err(text) })
}

/// Stops a process and everything it started. On Windows `cmd /C` / `npx` run the
/// real program as a child, and killing only the parent would orphan it.
pub fn kill_process_tree(pid: u32) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("kill").args(["-9", &pid.to_string()]).status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_command_says_programs_get_no_answers_and_what_to_do_then() {
        let described = |lang: &str| {
            crate::i18n::with_language(lang, || {
                let specs = tool_specs();
                let run = specs.iter().find(|s| s.function.name == "run_command").unwrap();
                run.function.description.clone().unwrap()
            })
        };
        let pl = described("pl");
        assert!(pl.contains("bez wejścia") && pl.contains("--yes") && pl.contains("zapytaj użytkownika"), "{pl}");
        let en = described("en");
        assert!(en.contains("no input") && en.contains("--yes") && en.contains("ask the user"), "{en}");
    }
    use std::io::Write;
    use tempfile::TempDir;

    #[test]
    fn specs_advertise_exactly_the_executable_tools() {
        let specs = tool_specs();
        let names: Vec<_> = specs.iter().map(|s| s.function.name.clone()).collect();
        for name in ["get_local_time", "list_directory", "read_file"] {
            assert!(names.contains(&name.to_string()), "missing {name}");
        }
        for name in ["search_files", "write_file", "edit_file", "run_command"] {
            assert!(names.contains(&name.to_string()), "missing {name}");
        }
        assert_eq!(specs.len(), 11, "7 local + 4 git");
    }

    /// Strict servers (LM Studio) reject the whole request with 400 otherwise.
    #[test]
    fn every_tool_declares_an_object_schema() {
        for spec in tool_specs() {
            assert_eq!(spec.function.parameters["type"], "object", "{}", spec.function.name);
        }
    }

    #[test]
    fn unknown_tool_is_rejected() {
        let r = execute("self_destruct", &serde_json::json!({}));
        assert!(matches!(r, Err(ToolError::Unknown(_))));
    }

    #[test]
    fn local_time_carries_the_system_utc_offset() {
        let out = execute("get_local_time", &serde_json::json!({})).unwrap();
        assert!(out.ok);
        let offset = chrono::Local::now().format("%:z").to_string();
        assert!(out.message.starts_with("20"), "{}", out.message);
        assert!(out.message.contains(&offset), "{} should contain {offset}", out.message);
        assert!(!out.message.contains('Z'), "local time, not UTC: {}", out.message);
    }

    #[test]
    fn local_time_format_known_values() {
        use chrono::{FixedOffset, TimeZone};
        let warsaw_winter = FixedOffset::east_opt(3600).unwrap();
        let t = warsaw_winter.timestamp_opt(1_700_000_000, 0).unwrap();
        assert_eq!(format_local_time(&t), "2023-11-14T23:13:20+01:00 (wtorek)");
        assert_eq!(format_local_date(&t), "2023-11-14 (wtorek)");
        let en = crate::i18n::with_language("en", || (format_local_time(&t), format_local_date(&t)));
        assert_eq!(en, ("2023-11-14T23:13:20+01:00 (Tuesday)".into(), "2023-11-14 (Tuesday)".into()));
    }

    #[test]
    fn list_directory_marks_dirs() {
        let tmp = TempDir::new().unwrap();
        let d = tmp.path();
        std::fs::create_dir(d.join("sub")).unwrap();
        std::fs::File::create(d.join("a.txt")).unwrap();

        let out = execute("list_directory", &serde_json::json!({ "path": d.to_string_lossy() })).unwrap();
        assert!(out.ok);
        assert!(out.message.contains("sub/"), "dirs must end with '/'");
        assert!(out.message.contains("a.txt"));
    }

    #[test]
    fn read_file_missing_is_not_ok() {
        let out = execute("read_file", &serde_json::json!({ "path": "/no/such/file/xyz" })).unwrap();
        assert!(!out.ok);
    }

    #[test]
    fn read_file_truncates_large() {
        let tmp = TempDir::new().unwrap();
        let p = tmp.path().join("big.txt");
        let mut f = std::fs::File::create(&p).unwrap();
        f.write_all(&vec![b'x'; 50_000]).unwrap();

        let out = execute("read_file", &serde_json::json!({ "path": p.to_string_lossy(), "max_chars": 100 })).unwrap();
        assert!(out.ok);
        assert!(
            out.message.ends_with("… (truncated; read on with offset and limit)"),
            "must note truncation: {}",
            out.message.chars().rev().take(30).collect::<String>()
        );
        assert!(out.message.len() <= 200, "returned too much: {} chars", out.message.len());
    }

    /// `max_chars` counts characters: cutting inside a multi-byte one used to panic
    /// (and `panic = "abort"` takes the whole app down).
    #[test]
    fn read_file_truncates_polish_text_on_a_character_boundary() {
        let tmp = TempDir::new().unwrap();
        let p = tmp.path().join("pl.txt");
        std::fs::write(&p, "zażółć gęślą jaźń ".repeat(100)).unwrap();

        let out = execute("read_file", &serde_json::json!({ "path": p.to_string_lossy(), "max_chars": 3 })).unwrap();
        assert!(out.ok);
        assert_eq!(
            out.message,
            "zaż
… (truncated; read on with offset and limit)"
        );
    }

    #[test]
    fn read_file_starts_at_a_line_and_stops_after_a_number_of_lines() {
        let tmp = TempDir::new().unwrap();
        let p = tmp.path().join("l.txt");
        std::fs::write(&p, "jeden\ndwa\ntrzy ąę\ncztery\n").unwrap();
        let read = |args: serde_json::Value| execute("read_file", &args).unwrap();
        assert_eq!(read(serde_json::json!({ "path": p, "offset": 2, "limit": 2 })).message, "dwa\ntrzy ąę\n");
        assert_eq!(read(serde_json::json!({ "path": p, "offset": 4 })).message, "cztery\n");
        assert_eq!(read(serde_json::json!({ "path": p, "limit": 1 })).message, "jeden\n");
        let cut = read(serde_json::json!({ "path": p, "offset": 3, "max_chars": 6 })).message;
        assert_eq!(cut, "trzy ą\n… (truncated; read on with offset and limit)");
        let past = read(serde_json::json!({ "path": p, "offset": 9 }));
        assert!(!past.ok && past.message.contains('4'), "{}", past.message);
        std::fs::write(&p, format!("{}\nkoniec", "x".repeat(10_000))).unwrap();
        assert_eq!(read(serde_json::json!({ "path": p, "offset": 2, "max_chars": 10 })).message, "koniec");
    }

    #[test]
    fn read_file_without_truncation_returns_everything() {
        let tmp = TempDir::new().unwrap();
        let p = tmp.path().join("short.txt");
        std::fs::write(&p, "ąę").unwrap();
        let out = execute("read_file", &serde_json::json!({ "path": p.to_string_lossy(), "max_chars": 2 })).unwrap();
        assert_eq!(out.message, "ąę");
    }

    #[test]
    fn read_file_extracts_the_text_of_pdf_and_office_documents() {
        use crate::attachments::tests::{pdf_with, zip_of};
        let tmp = TempDir::new().unwrap();
        let pdf = tmp.path().join("Raport.PDF");
        std::fs::write(&pdf, pdf_with("Raport kwartalny 2026")).unwrap();
        let out = execute("read_file", &serde_json::json!({ "path": pdf.to_string_lossy() })).unwrap();
        assert!(out.ok, "{}", out.message);
        assert!(out.message.contains("Raport kwartalny 2026"), "{}", out.message);

        let short =
            execute("read_file", &serde_json::json!({ "path": pdf.to_string_lossy(), "max_chars": 6 })).unwrap();
        assert!(
            short.message.starts_with("Raport")
                && short.message.ends_with("… (truncated; read on with offset and limit)"),
            "{}",
            short.message
        );

        let docx = tmp.path().join("umowa.docx");
        let xml =
            r#"<w:document xmlns:w="w"><w:body><w:p><w:r><w:t>Umowa najmu</w:t></w:r></w:p></w:body></w:document>"#;
        std::fs::write(&docx, zip_of(&[("word/document.xml", xml)])).unwrap();
        let out = execute("read_file", &serde_json::json!({ "path": docx.to_string_lossy() })).unwrap();
        assert_eq!(out.message.trim_end(), "Umowa najmu");
    }

    #[test]
    fn read_file_shows_an_image_to_the_model_and_refuses_a_broken_pdf_with_a_reason() {
        let tmp = TempDir::new().unwrap();
        let png = tmp.path().join("logo.png");
        image::RgbaImage::from_pixel(3000, 1500, image::Rgba([200, 30, 30, 255])).save(&png).unwrap();
        let out = execute("read_file", &serde_json::json!({ "path": png.to_string_lossy() })).unwrap();
        assert!(out.ok, "{}", out.message);
        assert!(out.message.contains("logo.png") && out.message.contains("3000×1500"), "{}", out.message);
        assert!(
            out.image.as_deref().is_some_and(|u| u.starts_with("data:image/jpeg;base64,")),
            "the picture goes along"
        );
        let fake = tmp.path().join("nie-obraz.png");
        std::fs::write(&fake, [0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0]).unwrap();
        let out = execute("read_file", &serde_json::json!({ "path": fake.to_string_lossy() })).unwrap();
        assert!(!out.ok && out.image.is_none(), "a broken picture is an error: {}", out.message);
        let bad = tmp.path().join("zepsuty.pdf");
        std::fs::write(&bad, b"%PDF-1.4 garbage").unwrap();
        let out = execute("read_file", &serde_json::json!({ "path": bad.to_string_lossy() })).unwrap();
        assert!(!out.ok && out.message.starts_with("odczyt nieudany: "), "{}", out.message);
        let en = crate::i18n::with_language("en", || {
            execute("read_file", &serde_json::json!({ "path": bad.to_string_lossy() })).unwrap()
        });
        assert!(en.message.starts_with("read failed: "), "{}", en.message);
    }

    #[test]
    fn tool_descriptions_follow_the_interface_language() {
        let describe = |name: &str| {
            let mut all = tool_specs();
            all.extend(crate::web::tool_specs());
            all.into_iter().find(|s| s.function.name == name).and_then(|s| s.function.description).unwrap()
        };
        assert!(describe("read_file").starts_with("Czyta plik"), "{}", describe("read_file"));
        assert!(describe("git_log").contains("commity"));
        assert!(describe("web_search").starts_with("Szuka w internecie"));
        let en = crate::i18n::with_language("en", || (describe("read_file"), describe("web_search")));
        assert!(en.0.starts_with("Reads a file") && en.1.starts_with("Searches the internet"), "{en:?}");
    }

    fn ok(name: &str, args: serde_json::Value) -> ToolOutcome {
        execute(name, &args).unwrap()
    }

    #[test]
    fn git_tools_are_offered_and_dispatched_with_the_local_tools() {
        let names: Vec<String> = tool_specs().into_iter().map(|t| t.function.name).collect();
        for n in ["git_status", "git_diff", "git_log", "git_commit"] {
            assert!(names.contains(&n.to_string()), "{n}");
        }
        let r = execute("git_status", &serde_json::json!({"path": "Z:/nie/ma/takiego"})).unwrap();
        assert!(!r.ok && r.message.starts_with("Folder nie istnieje"), "{}", r.message);
    }

    #[test]
    fn search_files_finds_lines_and_skips_noise() {
        let tmp = TempDir::new().unwrap();
        let d = tmp.path();
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::create_dir_all(d.join("node_modules/x")).unwrap();
        std::fs::write(d.join("src/main.rs"), "fn main() {}\n// TODO: zrobić\nlet x = 1;").unwrap();
        std::fs::write(d.join("node_modules/x/a.js"), "TODO tu nie szukamy").unwrap();
        std::fs::write(d.join("bin.dat"), [0u8, 159, 146, 150, b'T', b'O', b'D', b'O']).unwrap();

        let out = ok("search_files", serde_json::json!({ "path": d, "pattern": "todo" }));
        assert!(out.ok);
        let main = d.join("src").join("main.rs");
        assert_eq!(out.message, format!("{}:2: // TODO: zrobić", main.display()));

        let none = ok("search_files", serde_json::json!({ "path": d, "pattern": "brak_takiego" }));
        assert_eq!(none.message, "Brak dopasowań.");
        let glob = ok("search_files", serde_json::json!({ "path": d, "pattern": "let", "glob": "*.md" }));
        assert_eq!(glob.message, "Brak dopasowań.", "glob limits the files");
    }

    #[test]
    fn write_file_creates_folders_and_overwrites() {
        let tmp = TempDir::new().unwrap();
        let p = tmp.path().join("nowy").join("plik.txt");
        let out = ok("write_file", serde_json::json!({ "path": p, "content": "zażółć" }));
        assert!(out.ok, "{}", out.message);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "zażółć");
        ok("write_file", serde_json::json!({ "path": p, "content": "nowe" }));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "nowe");
        assert!(matches!(execute("write_file", &serde_json::json!({ "path": p })), Err(ToolError::BadArgs(_))));
    }

    #[test]
    fn edit_file_replaces_exactly_one_occurrence() {
        let tmp = TempDir::new().unwrap();
        let p = tmp.path().join("a.txt");
        std::fs::write(&p, "alfa beta alfa\ngamma").unwrap();

        let twice = ok("edit_file", serde_json::json!({ "path": p, "old_text": "alfa", "new_text": "X" }));
        assert!(!twice.ok);
        assert!(twice.message.contains("2"), "{}", twice.message);
        let missing = ok("edit_file", serde_json::json!({ "path": p, "old_text": "delta", "new_text": "X" }));
        assert!(!missing.ok);

        let done = ok("edit_file", serde_json::json!({ "path": p, "old_text": "gamma", "new_text": "GAMMA" }));
        assert!(done.ok, "{}", done.message);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "alfa beta alfa\nGAMMA");
    }

    #[tokio::test]
    async fn run_command_returns_exit_code_and_output() {
        let tmp = TempDir::new().unwrap();
        let out = execute_async(
            "run_command",
            &serde_json::json!({ "command": "echo witaj", "cwd": tmp.path() }),
            &crate::cancel::CancelToken::new(),
        )
        .await
        .unwrap();
        assert!(out.ok, "{}", out.message);
        assert!(out.message.starts_with("kod wyjścia: 0"), "{}", out.message);
        assert!(out.message.contains("witaj"), "{}", out.message);

        let fail = execute_async(
            "run_command",
            &serde_json::json!({ "command": "exit 3" }),
            &crate::cancel::CancelToken::new(),
        )
        .await
        .unwrap();
        assert!(!fail.ok);
        assert!(fail.message.starts_with("kod wyjścia: 3"), "{}", fail.message);
    }

    /// `"` in the command reaches the program as written (`cmd /C` got it escaped before).
    #[tokio::test]
    async fn run_command_passes_quotes_as_written() {
        let tmp = TempDir::new().unwrap();
        std::fs::create_dir(tmp.path().join("z odstepem")).unwrap();
        std::fs::write(tmp.path().join("z odstepem").join("plik.txt"), "tresc pliku").unwrap();
        let read = if cfg!(windows) { "type" } else { "cat" };
        let sep = if cfg!(windows) { '\u{5c}' } else { '/' };
        let quoted = format!("\"z odstepem{sep}plik.txt\"");
        for command in [format!("{read} {quoted}"), format!("{read} {quoted} && echo \"koniec\"")] {
            let out = execute_async(
                "run_command",
                &serde_json::json!({ "command": command, "cwd": tmp.path() }),
                &crate::cancel::CancelToken::new(),
            )
            .await
            .unwrap();
            assert!(out.ok && out.message.contains("tresc pliku"), "{command}: {}", out.message);
        }
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn run_command_shows_polish_letters_of_console_programs() {
        let out =
            run_command_with_timeout(&serde_json::json!({ "command": "echo zażółć gęślą jaźń" }), COMMAND_TIMEOUT)
                .await
                .unwrap();
        // A system without Polish letters in its code page cannot print them at all.
        if crate::shell::tests::oem_is_polish() {
            assert!(out.message.contains("zażółć gęślą jaźń"), "{}", out.message);
        }
    }

    /// The end of a long output holds the errors and the summary: it must stay.
    #[tokio::test]
    async fn run_command_keeps_the_end_of_a_long_output() {
        let command = if cfg!(windows) {
            "for /L %i in (1,1,6000) do @echo wiersz %i"
        } else {
            "for i in $(seq 1 6000); do echo wiersz $i; done"
        };
        let out = run_command_with_timeout(&serde_json::json!({ "command": command }), COMMAND_TIMEOUT).await.unwrap();
        assert!(out.message.contains("wiersz 1\r") || out.message.contains("wiersz 1\n"), "the start stays");
        assert!(out.message.trim_end().ends_with("wiersz 6000"), "the end stays");
        assert!(out.message.contains("pominięto"), "a note says what was left out");
        assert!(out.message.chars().count() < MAX_COMMAND_OUTPUT_CHARS + 200);
    }

    #[tokio::test]
    async fn run_command_times_out() {
        let slow = if cfg!(windows) { "ping -n 6 127.0.0.1 > nul" } else { "sleep 5" };
        let t = std::time::Instant::now();
        let out =
            run_command_with_timeout(&serde_json::json!({ "command": slow }), std::time::Duration::from_millis(300))
                .await
                .unwrap();
        assert!(!out.ok);
        assert!(out.message.contains("przekroczyło"), "{}", out.message);
        assert!(t.elapsed() < std::time::Duration::from_secs(3));
    }

    /// "Zatrzymaj" must not wait for the 120 s limit.
    #[tokio::test]
    async fn run_command_stops_when_the_reply_is_cancelled() {
        let slow = if cfg!(windows) { "ping -n 6 127.0.0.1 > nul" } else { "sleep 5" };
        let cancel = crate::cancel::CancelToken::new();
        let trip = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            trip.cancel();
        });
        let t = std::time::Instant::now();
        let out = run_command(&serde_json::json!({ "command": slow }), COMMAND_TIMEOUT, &cancel).await.unwrap();
        assert!(!out.ok);
        assert!(out.message.contains("Zatrzymano"), "{}", out.message);
        assert!(t.elapsed() < std::time::Duration::from_secs(3));
    }

    #[test]
    fn list_directory_requires_path() {
        let r = execute("list_directory", &serde_json::json!({}));
        assert!(matches!(r, Err(ToolError::BadArgs(_))));
    }
}
