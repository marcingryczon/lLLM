//! `lLLM --execute`: one task without a window (lOrchestra's executor). The brief comes on stdin,
//! the work happens in the current folder with the same agent loop as the window, the answer goes
//! to stdout and the steps to stderr. Exit code 0 = the model finished, 1 = it did not.
//!
//! Nobody is there to approve a tool, so only [`ALLOWED`] tools exist, their paths must stay inside
//! the current folder, and everything else is refused with a message. No commands, MCP servers (so
//! no lTask), internet, memory or computer control; nothing is written to the database. Refusals are
//! also added to the file named by [`WARNINGS`], when whoever started the task set it.

use crate::agent::{run_agent, step_limit, Approval, ToolExecutor, MAX_AGENT_STEPS_LIMIT, UNLIMITED_STEPS};
use crate::approval;
use crate::client::{ChatCompletionRequest, ChatMessage, ClientError, OpenAiClient, Purpose, ToolSpec};
use crate::config::{AppSettings, ConfigStore};
use crate::mcp_client::AgentTools;
use crate::stream::{consume_stream_since, StreamOutcome, ToolCall};
use crate::sync::LockExt;
use crate::tools::{ToolError, ToolOutcome};
use serde_json::Value;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

/// The argument that starts this mode (the first one of the program).
pub const FLAG: &str = "--execute";

/// lOrchestra's variable: a file whose text it shows to whoever reviews the result.
const WARNINGS: &str = "LORCHESTRA_WARNINGS";

const USAGE: &str = "lLLM --execute [--model ID] [--api-base URL] [--context TOKENS]  < brief.md";

/// Tools that only think, or take a `path` that is checked against the folder.
const ALLOWED: [&str; 7] =
    ["get_local_time", "update_plan", "read_file", "list_directory", "search_files", "write_file", "edit_file"];
const WRITES: [&str; 2] = ["write_file", "edit_file"];

#[derive(Debug, Default, PartialEq)]
struct Options {
    model: Option<String>,
    api_base: Option<String>,
    context: Option<u32>,
}

fn parse(args: &[String]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = args.iter();
    while let Some(name) = args.next() {
        let value = args.next().filter(|v| !v.trim().is_empty()).ok_or(USAGE)?;
        match name.as_str() {
            "--model" => options.model = Some(value.clone()),
            "--api-base" => options.api_base = Some(value.clone()),
            "--context" => options.context = Some(value.parse().map_err(|_| USAGE)?),
            _ => return Err(USAGE.into()),
        }
    }
    Ok(options)
}

fn apply(options: Options, mut settings: AppSettings) -> AppSettings {
    if let Some(base) = options.api_base {
        // The saved key belongs to the saved server and never goes to another one.
        if crate::client::normalize_api_base(&base) != crate::client::normalize_api_base(&settings.api_base) {
            settings.api_key.clear();
        }
        settings.api_base = base;
    }
    settings.model = options.model.unwrap_or(settings.model);
    settings.context_length = options.context.unwrap_or(settings.context_length);
    settings
}

/// The whole program in this mode; returns the exit code.
pub fn main(args: &[String]) -> i32 {
    // A closed pipe must not turn a finished task into a panic.
    let fail = |message: &str, code: i32| {
        let _ = writeln!(std::io::stderr(), "lLLM: {message}");
        code
    };
    let options = match parse(args) {
        Ok(options) => options,
        Err(usage) => return fail(&usage, 2),
    };
    let saved = ConfigStore::new(crate::config::data_dir().join("config.json")).get();
    crate::i18n::set_language(&saved.language);
    let mut brief = String::new();
    if let Err(e) = std::io::stdin().read_to_string(&mut brief) {
        return fail(&tr!("executor.no-brief", e), 2);
    }
    let folder = match std::env::current_dir().and_then(std::fs::canonicalize) {
        Ok(folder) => folder,
        Err(e) => return fail(&e.to_string(), 2),
    };
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(e) => return fail(&e.to_string(), 1),
    };
    let log = |line: String| {
        let _ = writeln!(std::io::stderr(), "{line}");
    };
    let warnings = std::env::var_os(WARNINGS).filter(|v| !v.is_empty()).map(PathBuf::from);
    match runtime.block_on(execute(&apply(options, saved), &folder, &brief, warnings.as_deref(), &log)) {
        Ok(answer) => {
            let _ = writeln!(std::io::stdout(), "{answer}");
            0
        }
        Err(message) => fail(&message, 1),
    }
}

/// Folders too wide to hand to an agent that asks nobody: a disk or the user's home.
fn too_wide(folder: &Path) -> bool {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    folder.parent().is_none() || home.and_then(|h| std::fs::canonicalize(h).ok()).is_some_and(|h| h.starts_with(folder))
}

/// Runs the brief in `folder` (canonical). `Ok` = the answer of a model that finished its work.
async fn execute(
    settings: &AppSettings,
    folder: &Path,
    brief: &str,
    warnings: Option<&Path>,
    log: &dyn Fn(String),
) -> Result<String, String> {
    if brief.trim().is_empty() {
        return Err(tr!("executor.no-brief", e = "stdin"));
    }
    if too_wide(folder) {
        return Err(tr!("executor.too-wide", dir = folder.display()));
    }
    if settings.api_base.trim().is_empty() || settings.model.trim().is_empty() {
        return Err(tr!("executor.no-model"));
    }
    let model = settings.model.trim();
    let client = OpenAiClient::new();
    let found = client.model_context(settings, model).await.ok().flatten();
    let steps = match step_limit(settings.max_agent_steps) {
        UNLIMITED_STEPS => MAX_AGENT_STEPS_LIMIT,
        steps => steps,
    };
    let limits = crate::agent::Limits {
        steps,
        context: crate::context::window(settings.context_length, found)
            .map(|c| crate::context::run_budget(c, settings.max_tokens)),
        keep_reasoning: crate::model_family::family(model).is_some_and(|f| f.keeps_reasoning()),
    };

    let today = crate::tools::format_local_date(&chrono::Local::now());
    let os = crate::commands::chat::prompt::host_os();
    let note = [
        tr!("env.app", os = os.0, paths = os.2),
        tr!("env.model-date", model, today),
        tr!("executor.system", dir = folder.display()),
    ]
    .join("\n");
    let project = crate::project::system_prompt(&settings.system_prompt, &[folder.display().to_string()]);
    let system =
        ChatMessage { role: "system".into(), content: Some(format!("{note}\n\n{project}")), ..Default::default() };
    let history = [system, ChatMessage::user(brief.trim())];

    let tools = Confined::new(folder, &settings.tool_rules, warnings);
    // The last reply was cut off by `max_tokens`: the task is not finished.
    let cut = Mutex::new(false);
    let turn = |messages: Vec<ChatMessage>, specs: Vec<ToolSpec>| {
        let (client, cut) = (&client, &cut);
        let request = ChatCompletionRequest {
            tools: Some(specs),
            ..ChatCompletionRequest::build(Purpose::Answer, settings, model, messages)
        };
        async move {
            let outcome = send(client, settings, request.with_checks(settings)).await;
            *cut.lock_ok() = matches!(
                &outcome,
                Ok(StreamOutcome::Completed(r)) if r.finish_reason.as_deref() == Some("length")
            );
            outcome
        }
    };
    let approve = |_step: u32, call: ToolCall| {
        let verdict = if ALLOWED.contains(&call.name.as_str()) {
            Approval::Allow
        } else {
            Approval::Blocked(tools.refuse(&call.name, tr!("executor.not-allowed", name = call.name)))
        };
        async move { verdict }
    };
    let on_event = |event: crate::agent::AgentEvent| {
        if let crate::agent::AgentEvent::ToolFinished { step, call, outcome, .. } = event {
            let args: Value = serde_json::from_str(&call.arguments).unwrap_or_default();
            let path = args["path"].as_str().unwrap_or_default();
            let result = if outcome.ok { "ok".to_string() } else { format!("error: {}", outcome.message) };
            log(format!("{step}. {} {path} — {result}", call.name));
        }
    };
    let run = run_agent(&history, &tools, limits, turn, approve, Vec::new, on_event).await;

    let refused = tools.refused.lock_ok().clone();
    for line in &refused {
        log(tr!("executor.refused", line));
    }
    if let Some(error) = run.error {
        return Err(error);
    }
    if run.gave_up || *cut.lock_ok() {
        return Err(format!("{}\n{}", tr!("executor.unfinished"), run.text));
    }
    // Refused something and changed nothing: the task most likely needed what is not allowed.
    if !refused.is_empty() && !*tools.wrote.lock_ok() {
        return Err(format!("{}\n{}", tr!("executor.nothing-done"), run.text));
    }
    Ok(run.text)
}

/// One request to the model, again without token counts for a server that refuses them.
async fn send(
    client: &OpenAiClient,
    settings: &AppSettings,
    request: ChatCompletionRequest,
) -> Result<StreamOutcome, String> {
    let request = client.without_declined(&settings.api_base, request);
    let mut response = client.start_chat_stream(settings, request.clone()).await;
    if let Err(ClientError::Api { status, body }) = &response {
        if let Some(part) = crate::client::declined_part(*status, body, &request) {
            client.remember_declined(&settings.api_base, &request.model, part);
            response = client.start_chat_stream(settings, request.clone().without(part)).await;
        }
    }
    let response = response.map_err(|e| match &e {
        ClientError::Api { status, body } => {
            crate::client::refusal_hint(*status, body, &request).unwrap_or_else(|| e.to_string())
        }
        _ => e.to_string(),
    })?;
    let cancel = crate::cancel::CancelToken::new();
    consume_stream_since(response.bytes_stream(), &cancel, std::time::Instant::now(), |_| {}).await
}

/// The window's file tools, narrowed to [`ALLOWED`] and to one folder.
struct Confined<'a> {
    inner: AgentTools,
    /// Canonical.
    folder: PathBuf,
    rules: &'a [approval::ToolRule],
    /// The [`WARNINGS`] file.
    warnings: Option<&'a Path>,
    refused: Mutex<Vec<String>>,
    wrote: Mutex<bool>,
}

impl<'a> Confined<'a> {
    fn new(folder: &Path, rules: &'a [approval::ToolRule], warnings: Option<&'a Path>) -> Self {
        Self {
            inner: AgentTools::new(Vec::new()).with_project(vec![folder.display().to_string()]),
            folder: folder.to_path_buf(),
            rules,
            warnings,
            refused: Default::default(),
            wrote: Default::default(),
        }
    }

    fn refuse(&self, name: &str, why: String) -> String {
        let line = format!("{name}: {why}");
        let mut refused = self.refused.lock_ok();
        if !refused.contains(&line) {
            // Written at once: a run stopped from outside keeps what was refused until then.
            if let Some(file) = self.warnings {
                let added = std::fs::OpenOptions::new().create(true).append(true).open(file);
                if let Err(e) = added.and_then(|mut f| writeln!(f, "{line}")) {
                    log::warn!("{}: {e}", file.display());
                }
            }
            refused.push(line);
        }
        why
    }

    /// The arguments with the path as it will be used, or why the call may not run.
    fn permit(&self, name: &str, args: &Value) -> Result<Value, String> {
        if !ALLOWED.contains(&name) {
            return Err(tr!("executor.not-allowed", name));
        }
        if matches!(name, "get_local_time" | "update_plan") {
            return Ok(args.clone());
        }
        let raw = args["path"].as_str().map(str::trim).unwrap_or_default();
        let path = confine(&self.folder, raw, WRITES.contains(&name))?;
        let mut args = args.clone();
        args["path"] = Value::String(path.display().to_string());
        let call = ToolCall { id: String::new(), name: name.into(), arguments: args.to_string() };
        match approval::rule_verdict(&call, self.rules) {
            Some(Err(blocked)) => Err(blocked),
            _ => Ok(args),
        }
    }
}

impl ToolExecutor for Confined<'_> {
    fn specs(&self) -> Vec<ToolSpec> {
        let mut specs = self.inner.specs();
        specs.retain(|s| ALLOWED.contains(&s.function.name.as_str()));
        specs
    }

    async fn exec(&self, name: &str, args: &Value) -> Result<ToolOutcome, ToolError> {
        let args = match self.permit(name, args) {
            Ok(args) => args,
            Err(why) => return Ok(ToolOutcome::err(self.refuse(name, why))),
        };
        let outcome = if name == "search_files" {
            // A link inside the folder may lead out of it.
            crate::tools::search_files_within(&args, &|path| {
                std::fs::canonicalize(path).is_ok_and(|real| real.starts_with(&self.folder))
            })
        } else {
            self.inner.exec(name, &args).await
        };
        if WRITES.contains(&name) && outcome.as_ref().is_ok_and(|o| o.ok) {
            *self.wrote.lock_ok() = true;
        }
        outcome
    }
}

/// `raw` (relative to `folder`, or absolute) with links and `..` resolved as the system would,
/// if it stays inside `folder`. Parts that do not exist yet are kept as written. For a change,
/// `.git` is off limits: its settings and hooks run programs.
fn confine(folder: &Path, raw: &str, change: bool) -> Result<PathBuf, String> {
    let outside = || tr!("executor.outside", path = raw, dir = folder.display());
    let mut real = PathBuf::new();
    for part in folder.join(raw).components() {
        match part {
            Component::Prefix(_) | Component::RootDir => real.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                real.pop();
            }
            Component::Normal(name) => {
                // `name:stream` is another door to the same file on Windows.
                if cfg!(windows) && name.to_string_lossy().contains(':') {
                    return Err(outside());
                }
                real.push(name);
                match std::fs::symlink_metadata(&real) {
                    // A link to nowhere cannot be checked, and writing would follow it.
                    Ok(_) => real = std::fs::canonicalize(&real).map_err(|_| outside())?,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(_) => return Err(outside()),
                }
            }
        }
    }
    // Windows: a path typed with a drive letter gets the same verbatim form as `folder`.
    if let Ok(canonical) = std::fs::canonicalize(&real) {
        real = canonical;
    }
    let inside = real.strip_prefix(folder).map_err(|_| outside())?;
    let git = |c: Component| c.as_os_str().to_string_lossy().trim_end_matches(['.', ' ']).eq_ignore_ascii_case(".git");
    if change && inside.components().any(git) {
        return Err(tr!("executor.git-folder", path = raw));
    }
    Ok(real)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn folder() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::TempDir::new().unwrap();
        let work = tmp.path().join("work");
        std::fs::create_dir(&work).unwrap();
        std::fs::write(tmp.path().join("secret.txt"), "TAJNE").unwrap();
        let work = std::fs::canonicalize(work).unwrap();
        (tmp, work)
    }

    #[test]
    fn paths_stay_in_the_folder() {
        let (tmp, work) = folder();
        assert_eq!(confine(&work, "a/b.txt", true).unwrap(), work.join("a/b.txt"));
        assert_eq!(confine(&work, "", false).unwrap(), work);
        for out in ["../secret.txt", "a/../../secret.txt", tmp.path().join("secret.txt").to_str().unwrap()] {
            assert!(confine(&work, out, false).is_err(), "{out}");
        }
        for git in [".git/config", "sub/.GIT/hooks/pre-commit", ".git"] {
            assert!(confine(&work, git, true).is_err(), "{git}");
        }
        assert!(confine(&work, ".git/config", false).is_ok());
        assert!(confine(&work, ".gitignore", true).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn links_out_of_the_folder_are_not_followed() {
        use std::os::unix::fs::symlink;
        let (tmp, work) = folder();
        symlink(tmp.path(), work.join("up")).unwrap();
        symlink(tmp.path().join("not-yet"), work.join("dangling")).unwrap();
        for out in ["up/secret.txt", "up/new.txt", "dangling", "dangling/x"] {
            assert!(confine(&work, out, true).is_err(), "{out}");
        }
        let hits = crate::tools::search_files_within(&json!({"path": work, "pattern": "TAJNE"}), &|p| {
            std::fs::canonicalize(p).is_ok_and(|real| real.starts_with(&work))
        })
        .unwrap();
        assert!(!hits.message.contains("secret.txt"), "{}", hits.message);
    }

    #[test]
    fn the_saved_key_stays_with_its_server() {
        let saved = AppSettings { api_base: "http://a/v1".into(), api_key: "klucz".into(), ..Default::default() };
        let with = |base: &str| apply(parse(&["--api-base".into(), base.into()]).unwrap(), saved.clone()).api_key;
        assert_eq!(with("http://a/v1/"), "klucz");
        assert_eq!(with("http://b/v1"), "");
        assert!(parse(&["--model".into()]).is_err());
        assert!(parse(&["--shell".into(), "x".into()]).is_err());
    }

    fn sse(delta: Value, finish: &str) -> ResponseTemplate {
        let chunk = json!({"choices": [{"delta": delta, "finish_reason": finish}]});
        ResponseTemplate::new(200)
            .insert_header("content-type", "text/event-stream")
            .set_body_string(format!("data: {chunk}\n\ndata: [DONE]\n\n"))
    }

    fn calls(list: &[(&str, Value)]) -> ResponseTemplate {
        let calls: Vec<Value> = list
            .iter()
            .enumerate()
            .map(|(i, (name, args))| {
                json!({"index": i, "id": format!("c{i}"), "type": "function",
                       "function": {"name": name, "arguments": args.to_string()}})
            })
            .collect();
        sse(json!({"tool_calls": calls}), "tool_calls")
    }

    async fn run(replies: [ResponseTemplate; 2], work: &Path) -> (Result<String, String>, Vec<Value>) {
        // Beside the folder, as lOrchestra puts it.
        let warnings = work.with_file_name("warnings.txt");
        let server = MockServer::start().await;
        let [first, second] = replies;
        let chat = || Mock::given(method("POST")).and(path("/v1/chat/completions"));
        chat().respond_with(first).up_to_n_times(1).mount(&server).await;
        chat().respond_with(second).mount(&server).await;
        let settings =
            AppSettings { api_base: format!("{}/v1", server.uri()), model: "m".into(), ..Default::default() };
        let result = execute(&settings, work, "Zrób plik.", Some(&warnings), &|_| {}).await;
        let sent = server.received_requests().await.unwrap();
        let sent = sent.iter().filter(|r| r.url.path().ends_with("completions"));
        (result, sent.map(|r| serde_json::from_slice(&r.body).unwrap()).collect())
    }

    #[tokio::test]
    async fn a_task_writes_in_the_folder_and_only_the_narrow_tools_are_offered() {
        let (tmp, work) = folder();
        let work_calls = calls(&[
            ("write_file", json!({"path": "nowy.txt", "content": "ok"})),
            ("write_file", json!({"path": "../secret.txt", "content": "x"})),
            ("run_command", json!({"command": "rm -rf ."})),
            ("mcp__ltask__get_task", json!({})),
        ]);
        let (result, sent) = run([work_calls, sse(json!({"content": "Gotowe."}), "stop")], &work).await;
        assert_eq!(result.unwrap(), "Gotowe.");
        assert_eq!(std::fs::read_to_string(work.join("nowy.txt")).unwrap(), "ok");
        assert_eq!(std::fs::read_to_string(tmp.path().join("secret.txt")).unwrap(), "TAJNE");
        let mut offered: Vec<&str> =
            sent[0]["tools"].as_array().unwrap().iter().map(|t| t["function"]["name"].as_str().unwrap()).collect();
        offered.sort_unstable();
        let mut allowed = ALLOWED.to_vec();
        allowed.sort_unstable();
        assert_eq!(offered, allowed);
        let warnings = std::fs::read_to_string(tmp.path().join("warnings.txt")).unwrap();
        let named: Vec<&str> = warnings.lines().filter_map(|l| l.split_once(':')).map(|(name, _)| name).collect();
        assert_eq!(named, ["write_file", "run_command", "mcp__ltask__get_task"]);
    }

    #[tokio::test]
    async fn refused_and_nothing_changed_is_a_failure() {
        let (_tmp, work) = folder();
        let shell = calls(&[("run_command", json!({"command": "npm test"}))]);
        let (result, _) = run([shell, sse(json!({"content": "Nie mogę."}), "stop")], &work).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn a_cut_answer_is_a_failure() {
        let (_tmp, work) = folder();
        let cut = sse(json!({"content": "Zaczynam"}), "length");
        let (result, _) = run([cut.clone(), cut], &work).await;
        assert!(result.is_err());
    }
}
