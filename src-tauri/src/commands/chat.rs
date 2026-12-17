//! Chat commands: plain streaming (`chat_stream`) and the agent tool loop (`chat_agent`).
//! Results reach the UI as events (`ipc::events`), not as command return values.

use crate::agent::{run_agent, step_limit, AgentEvent, AgentRun, Approval, UNLIMITED_STEPS};
use crate::approval::{self, Decision};
use crate::attachments::{prepare_input, text_block, AttachmentCheck, AttachmentInput, Kind, Prepared};
use crate::cancel::CancelToken;
use crate::client::{max_tokens_limit, usage_option, ChatCompletionRequest, ChatMessage, ToolSpec};
use crate::config::AppSettings;
use crate::db::Message;
use crate::ipc::{
    events, AgentNoticePayload, AgentToolPayload, ChatRequest, StreamChunkPayload, StreamDonePayload,
    StreamErrorPayload, StreamReasoningPayload, ToolDecision,
};
use crate::mcp_client::AgentTools;
use crate::stream::{consume_stream_since, Batch, Reply, ReplyStats, StreamBatcher, StreamOutcome, ToolCall};
use crate::AppState;
use tauri::{AppHandle, Emitter, Manager, State};

/// Which stored rows the model gets to see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryMode {
    /// User/assistant text only.
    Plain,
    /// Also tool results and the assistant's `tool_calls`.
    Agent,
}

/// Stored attachments of a session by message id (`Db::attachment_contents`).
pub type Files = std::collections::HashMap<i64, Vec<Prepared>>;

/// Converts stored messages into the conversation sent to the model.
/// Attached documents are appended to their message as `<file>` blocks, images go as vision parts.
pub fn history_for(messages: &[Message], mode: HistoryMode, files: &Files) -> Vec<ChatMessage> {
    messages
        .iter()
        .filter(|m| match mode {
            HistoryMode::Plain => matches!(m.role.as_str(), "user" | "assistant"),
            HistoryMode::Agent => matches!(m.role.as_str(), "user" | "assistant" | "tool"),
        })
        .map(|m| {
            let mut msg = match mode {
                HistoryMode::Plain => {
                    ChatMessage { role: m.role.clone(), content: Some(m.content.clone()), ..Default::default() }
                }
                HistoryMode::Agent => ChatMessage {
                    role: m.role.clone(),
                    content: Some(m.content.clone()),
                    name: m.tool_name.clone(),
                    tool_calls: m.tool_calls.as_deref().and_then(|s| serde_json::from_str(s).ok()),
                    tool_call_id: m.tool_call_id.clone(),
                    ..Default::default()
                },
            };
            if let Some(attached) = files.get(&m.id).filter(|_| m.role == "user") {
                let mut text = m.content.clone();
                for f in attached {
                    match f.kind {
                        Kind::Image => msg.images.push(f.data_url()),
                        Kind::Text => {
                            if !text.is_empty() {
                                text.push_str("\n\n");
                            }
                            text.push_str(&text_block(&f.name, &f.text, f.truncated));
                        }
                    }
                }
                msg.content = Some(text);
            }
            msg
        })
        .collect()
}

/// Messages the model still gets after compaction (those after the summary) and the
/// summary note for the system prompt (empty without a summary).
pub fn apply_summary(stored: Vec<Message>, summary: Option<&crate::db::SessionSummary>) -> (Vec<Message>, String) {
    match summary {
        Some(s) => (stored.into_iter().filter(|m| m.id > s.upto).collect(), crate::compact::summary_note(&s.text)),
        None => (stored, String::new()),
    }
}

fn with_note(prompt: String, note: &str) -> String {
    if note.is_empty() {
        prompt
    } else {
        format!("{prompt}\n\n{note}")
    }
}

/// Sent (never stored) after a reply cut off by `max_tokens`.
pub fn continue_prompt() -> String {
    tr!("chat.continue-prompt")
}

/// The conversation for "Kontynuuj": everything up to the cut-off reply (which must be the
/// session's last message and have text), then a request to go on from where it stopped.
pub fn continuation_history(messages: &[Message], message_id: i64, files: &Files) -> Result<Vec<ChatMessage>, String> {
    let last = messages.last().ok_or(tr!("chat.session-empty"))?;
    if last.id != message_id || last.role != "assistant" {
        return Err(tr!("chat.continue-last-only"));
    }
    if last.content.trim().is_empty() {
        return Err(tr!("chat.continue-empty"));
    }
    let mut history = history_for(messages, HistoryMode::Agent, files);
    history.push(ChatMessage::user(&continue_prompt()));
    Ok(history)
}

/// Puts the user's system prompt (if any) in front of the conversation.
pub fn with_system_prompt(system_prompt: &str, history: Vec<ChatMessage>) -> Vec<ChatMessage> {
    let prompt = system_prompt.trim();
    if prompt.is_empty() {
        return history;
    }
    let mut out = Vec::with_capacity(history.len() + 1);
    out.push(ChatMessage {
        role: "system".into(),
        content: Some(prompt.to_string()),
        name: None,
        tool_calls: None,
        tool_call_id: None,
        images: Vec::new(),
    });
    out.extend(history);
    out
}

/// One row to persist after an agent run.
#[derive(Debug, Clone, PartialEq)]
pub struct PersistRow {
    pub role: String,
    pub content: String,
    pub tool_calls: Option<String>,
    pub tool_call_id: Option<String>,
    pub tool_name: Option<String>,
    pub is_error: bool,
    pub reasoning: String,
    pub reasoning_ms: Option<i64>,
    pub cancelled: bool,
    pub stats: ReplyStats,
}

/// Every message of the run in order: assistant turns (with their `tool_calls`,
/// so stored history stays valid for the next request), tool results, the answer.
/// A turn stopped (or broken by an error) before anything arrived is dropped; a partial one is
/// flagged.
pub fn transcript_rows(run: &AgentRun) -> Vec<PersistRow> {
    let last = run.transcript.len().saturating_sub(1);
    let partial = |role: &str| run.cancelled || (run.error.is_some() && role == "assistant");
    run.transcript
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            let m = &e.message;
            m.role != "assistant"
                || m.content.as_deref().is_some_and(|c| !c.is_empty())
                || m.tool_calls.is_some()
                || !e.reasoning.is_empty()
        })
        .map(|(i, e)| PersistRow {
            role: e.message.role.clone(),
            content: e.message.content.clone().unwrap_or_default(),
            tool_calls: e.message.tool_calls.as_ref().map(|v| serde_json::to_string(v).unwrap_or_default()),
            tool_call_id: e.message.tool_call_id.clone(),
            tool_name: e.message.name.clone(),
            is_error: e.outcome.as_ref().is_some_and(|o| !o.ok),
            reasoning: e.reasoning.clone(),
            reasoning_ms: e.reasoning_ms,
            cancelled: i == last && partial(&e.message.role),
            stats: e.stats,
        })
        .collect()
}

/// Leaves out the oldest turns when the conversation would not fit in the model's context
/// (only when the context length is known) and tells the user in the chat.
async fn fit_to_context(
    app: &AppHandle,
    settings: &AppSettings,
    model: &str,
    session_id: &str,
    history: Vec<ChatMessage>,
) -> Vec<ChatMessage> {
    let Some(context) = crate::commands::settings::context_for(app, model).await else {
        return history;
    };
    let budget = crate::context::history_budget(context, settings.max_tokens);
    let (history, dropped) = crate::context::fit_history(history, budget);
    if dropped > 0 {
        let _ = app.emit(
            events::AGENT_NOTICE,
            AgentNoticePayload {
                session_id: session_id.to_string(),
                message: tr!("chat.context-dropped", context, dropped),
            },
        );
    }
    history
}

/// The agent's system prompt: with internet access on, the model is told it can search
/// (and what day it is — its training data ends earlier).
pub fn agent_prompt(prompt: String, web: bool, today: &str) -> String {
    if !web {
        return prompt;
    }
    let note = crate::web::system_note(today);
    if prompt.trim().is_empty() {
        note
    } else {
        format!("{}\n\n{note}", prompt.trim_end())
    }
}

/// What the model is told about where it runs (never stored; rebuilt for every request).
#[derive(Clone, Copy)]
pub struct Environment<'a> {
    pub model: &'a str,
    /// Today as `tools::format_local_date` writes it (no clock: the prompt must stay the same all day).
    pub today: &'a str,
    /// Agent mode: file and shell tools (and MCP).
    pub agent: bool,
    /// Internet access (`web_search`, `fetch_url`).
    pub web: bool,
    /// The `remember` tool (memory on and the reply runs with tools).
    pub remember: bool,
    /// `memory::system_note` of the saved entries (empty = nothing remembered or memory off).
    pub memory: &'a str,
    /// Names of the configured MCP servers, comma-separated ("" = none): agent mode tells the
    /// model about them and about managing them (`mcp_admin`).
    pub mcp: &'a str,
    pub project_dir: Option<&'a str>,
    /// Read-only session (chip "Tylko odczyt"): only tools that look.
    pub read_only: bool,
    /// Computer control (`settings.computer_use`, agent mode, not in subtasks).
    pub computer: bool,
    /// Autonomous session: tools run without asking, the agent finishes the task by itself.
    pub autonomous: bool,
    /// A subtask's session (`delegate.rs`): no `delegate_task`, no computer control.
    pub subtask: bool,
}

/// The system the app runs on: (name, shell of `run_command`/`start_process`, path style) —
/// the model must not assume Windows.
pub fn host_os() -> (&'static str, &'static str, &'static str) {
    if cfg!(windows) {
        ("Windows", "cmd.exe (cmd /C)", r"C:\Users\name\file.txt")
    } else if cfg!(target_os = "macos") {
        ("macOS", "sh -c (zsh/bash syntax, no cmd.exe)", "/Users/name/file.txt")
    } else {
        ("Linux", "sh -c (bash syntax, no cmd.exe)", "/home/name/file.txt")
    }
}

/// The app, the model, the time and the tools — so the model can answer "where am I?" questions
/// and knows what it may do.
pub fn environment_note(env: &Environment) -> String {
    let mut lines = vec![
        tr!("env.app", os = host_os().0, paths = host_os().2),
        tr!("env.model-date", model = env.model, today = env.today),
        tr!("env.history"),
        tr!("env.preview"),
    ];
    let tools = match (env.agent, env.web) {
        (true, _) if env.read_only => format!("{} {}", tr!("env.agent-read-only"), crate::readonly::system_note()),
        (true, _) => tr!("env.agent", shell = host_os().1),
        (false, true) => tr!("env.agent-off"),
        (false, false) if env.remember => {
            tr!("env.agent-web-off")
        }
        (false, false) => tr!("env.no-tools"),
    };
    lines.push(tools);
    let acting = env.agent && !env.read_only;
    if acting {
        lines.push(tr!("env.checkpoints"));
        let servers = if env.mcp.is_empty() { tr!("env.mcp-none") } else { env.mcp.to_string() };
        lines.push(tr!("env.mcp", servers));
    }
    if env.agent && !env.subtask {
        lines.push(tr!("env.delegate"));
    }
    if acting && env.computer {
        lines.push(tr!("env.computer"));
    } else if acting && !env.subtask {
        lines.push(tr!("env.computer-off"));
    }
    // Who decides: the user for each action, or nobody (autonomous session).
    if acting && env.autonomous {
        lines.push(tr!("env.autonomous"));
    } else if acting {
        lines.push(tr!("env.approvals"));
    }
    if env.web {
        lines.push(tr!("env.web"));
    } else if env.agent {
        lines.push(tr!("env.web-off"));
    }
    if env.remember {
        lines.push(tr!("env.memory"));
    }
    if let Some(dir) = env.project_dir.filter(|d| !d.trim().is_empty()) {
        lines.push(tr!("env.project", dir));
    }
    lines.join("\n")
}

/// The whole system prompt: environment, then the user's own prompt (and project instructions),
/// then the internet note when that switch is on.
pub fn full_system_prompt(prompt: String, env: &Environment) -> String {
    let note = environment_note(env);
    let with_user = if prompt.trim().is_empty() { note } else { format!("{note}\n\n{}", prompt.trim()) };
    let today = env.today;
    let prompt = agent_prompt(with_user, env.web, today);
    if env.memory.trim().is_empty() {
        prompt
    } else {
        format!(
            "{prompt}

{}",
            env.memory.trim()
        )
    }
}

/// The enabled files of the project's `.agents` folder ("" without a project).
fn kit_note(st: &AppState, env: &Environment) -> String {
    let Some(dir) = env.project_dir else { return String::new() };
    crate::kit::system_note(std::path::Path::new(dir), &st.db.kit_off(dir), env.agent, env.subtask)
}

/// Saved memory for the system prompt (empty when memory is off).
fn memory_note(st: &AppState, settings: &AppSettings) -> String {
    if settings.memory_enabled {
        crate::memory::system_note(&st.memory.list(), crate::memory::PROMPT_LIMIT)
    } else {
        String::new()
    }
}

/// Stores the user's turn and returns the session's history for the model.
fn record_user_turn(
    app: &AppHandle,
    req: &ChatRequest,
    mode: HistoryMode,
) -> Result<(AppSettings, Vec<ChatMessage>), String> {
    let st = app.state::<AppState>();
    let regenerate = req.regenerate == Some(true);
    // Read every file first: a bad one fails the send before anything is stored.
    let mut files = req.attachments.iter().flatten().map(prepare_input).collect::<Result<Vec<_>, _>>()?;
    if !regenerate {
        // "@path" in a project session attaches that file.
        let names: Vec<String> = files.iter().map(|f| f.name.clone()).collect();
        let project = st.db.project_dir(&req.session_id);
        files.extend(mention_attachments(project.as_deref(), &req.message, &names)?);
    }
    if !regenerate {
        let user =
            st.db.add_message(&req.session_id, "user", &req.message, None, None, None, false).map_err(|e| e.0)?;
        if !files.is_empty() {
            st.db.add_attachments(user.id, &files).map_err(|e| e.0)?;
        }
    }
    if regenerate {
        let stored = st.db.messages_of(&req.session_id).map_err(|e| e.0)?;
        if stored.last().map(|m| m.role.as_str()) != Some("user") {
            return Err(tr!("chat.nothing-to-retry"));
        }
    }
    if req.remembers_model() {
        // The session remembers its model (opening it later switches to that model).
        let _ = st.db.set_session_model(&req.session_id, req.model.trim());
    }
    session_history(app, &req.session_id, &req.model, mode)
}

/// Files written as `@path` in a message of a project session, read as attachments (skipping
/// names already attached by hand). Only files inside the project folder count.
fn mention_attachments(
    project_dir: Option<&str>,
    text: &str,
    attached: &[String],
) -> Result<Vec<crate::attachments::Prepared>, String> {
    let Some(dir) = project_dir else { return Ok(Vec::new()) };
    crate::project::mentioned_files(std::path::Path::new(dir), text)
        .into_iter()
        .filter(|(rel, _)| !attached.contains(rel))
        .map(|(rel, full)| {
            let bytes = std::fs::read(&full).map_err(|e| tr!("chat.mention-unreadable", rel, e))?;
            crate::attachments::prepare(&rel, &bytes).map_err(|e| format!("@{rel}: {e}"))
        })
        .collect()
}

/// The user's part of the system prompt: the session's assistant's prompt, else the one from the
/// settings (also when the assistant was deleted since).
pub fn base_prompt<'a>(settings: &'a AppSettings, assistant: Option<&str>) -> &'a str {
    assistant.and_then(|id| settings.assistant(id)).map_or(settings.system_prompt.as_str(), |a| a.prompt.as_str())
}

/// The settings for one session: its own agent mode (chip "Agent" in the composer) wins over the default.
fn with_session_mode(mut settings: AppSettings, session_agent: Option<bool>) -> AppSettings {
    if let Some(on) = session_agent {
        settings.agent_enabled = on;
    }
    settings
}

/// The session's conversation for the model: system prompt (with the summary of a
/// compacted older part), then the stored messages after that summary.
fn session_history(
    app: &AppHandle,
    session_id: &str,
    model: &str,
    mode: HistoryMode,
) -> Result<(AppSettings, Vec<ChatMessage>), String> {
    let st = app.state::<AppState>();
    let stored = st.db.messages_of(session_id).map_err(|e| e.0)?;
    let summary = st.db.summary_of(session_id).map_err(|e| e.0)?;
    let (stored, summary_note) = apply_summary(stored, summary.as_ref());
    let attached = st.db.attachment_contents(session_id).map_err(|e| e.0)?;
    let settings = with_session_mode(st.settings.get(), st.db.session_agent(session_id));
    let project_dir = st.db.project_dir(session_id);
    let assistant = st.db.session_assistant(session_id);
    let prompt = crate::project::system_prompt(base_prompt(&settings, assistant.as_deref()), project_dir.as_deref());
    let tools = matches!(mode, HistoryMode::Agent);
    let today = crate::tools::format_local_date(&chrono::Local::now());
    let memory = memory_note(&st, &settings);
    let mcp = settings.mcp_servers.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ");
    let env = Environment {
        model,
        today: &today,
        agent: tools && settings.agent_enabled,
        web: tools && settings.web_search,
        remember: tools && settings.memory_enabled,
        memory: &memory,
        mcp: &mcp,
        project_dir: project_dir.as_deref(),
        read_only: tools && st.db.session_read_only(session_id),
        computer: tools && settings.computer_use && !st.db.is_subtask(session_id),
        autonomous: tools && st.db.session_autonomous(session_id),
        subtask: st.db.is_subtask(session_id),
    };
    let prompt = with_note(prompt, &kit_note(&st, &env));
    let prompt = with_note(full_system_prompt(prompt, &env), &summary_note);
    let history = with_system_prompt(&prompt, history_for(&stored, mode, &attached));
    Ok((settings, history))
}

/// Summarizes the session's older messages (whole turns; the newest ones that fit in
/// `keep_tokens` stay) and saves the summary. `Ok(None)` = nothing old enough to summarize.
async fn compact(
    app: &AppHandle,
    settings: &AppSettings,
    model: &str,
    session_id: &str,
    mode: HistoryMode,
    keep_tokens: usize,
    cancel: &CancelToken,
) -> Result<Option<crate::db::SessionSummary>, String> {
    let st = app.state::<AppState>();
    let stored = st.db.messages_of(session_id).map_err(|e| e.0)?;
    let previous = st.db.summary_of(session_id).map_err(|e| e.0)?;
    let (stored, _) = apply_summary(stored, previous.as_ref());
    let files = st.db.attachment_contents(session_id).map_err(|e| e.0)?;
    let visible: Vec<&Message> = stored
        .iter()
        .filter(|m| matches!(m.role.as_str(), "user" | "assistant") || (mode == HistoryMode::Agent && m.role == "tool"))
        .collect();
    let items: Vec<crate::compact::Item> = visible
        .iter()
        .map(|m| crate::compact::Item {
            id: m.id,
            role: &m.role,
            tokens: history_for(std::slice::from_ref(*m), mode, &files)
                .iter()
                .map(crate::context::estimate_tokens)
                .sum(),
        })
        .collect();
    let Some(upto) = crate::compact::cut_point(&items, keep_tokens) else { return Ok(None) };
    let old: Vec<Message> = stored.into_iter().filter(|m| m.id <= upto).collect();
    let part = history_for(&old, mode, &files);
    let request = ChatCompletionRequest {
        model: model.to_string(),
        messages: crate::compact::summary_prompt(previous.as_ref().map(|p| p.text.as_str()), &part),
        stream: true,
        temperature: 0.2,
        top_p: settings.top_p,
        max_tokens: Some(crate::compact::SUMMARY_MAX_TOKENS),
        ..Default::default()
    };
    let client = st.client.clone();
    let log_id = st.requests.start(session_id, "summary", None, &settings.api_base, &request, crate::inspect::now_ms());
    let res = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            st.requests.finish(log_id, crate::inspect::Outcome { error: Some(tr!("chat.stopped")), ..Default::default() });
            return Err(tr!("chat.stopped"));
        }
        res = client.start_chat_stream(settings, request) => res.map_err(|e| {
            st.requests.finish(log_id, crate::inspect::Outcome::failed(&e));
            e.to_string()
        })?,
    };
    let streamed = consume_stream_since(res.bytes_stream(), cancel, std::time::Instant::now(), |_| {}).await;
    st.requests.finish(
        log_id,
        match &streamed {
            Ok(outcome) => crate::inspect::Outcome::from_stream(outcome),
            Err(e) => crate::inspect::Outcome { error: Some(e.clone()), ..Default::default() },
        },
    );
    let reply = match streamed? {
        StreamOutcome::Completed(r) => r,
        StreamOutcome::Cancelled(_) => return Err(tr!("chat.stopped")),
        StreamOutcome::Broken(_, why) => return Err(why),
    };
    let text = reply.content.trim();
    if text.is_empty() {
        return Err(tr!("chat.empty-summary"));
    }
    log::info!("compacting {session_id}: summarized messages up to #{upto}");
    st.db.set_summary(session_id, text, upto).map(Some).map_err(|e| e.0)
}

fn notice(app: &AppHandle, session_id: &str, message: String) {
    let _ = app.emit(events::AGENT_NOTICE, AgentNoticePayload { session_id: session_id.to_string(), message });
}

/// Before a request: near the context limit, the older part is summarized and the history
/// rebuilt. A failed summary leaves the history as it was (`fit_to_context` then drops the
/// oldest turns). `None` = the user stopped the reply meanwhile.
async fn compact_if_needed(
    app: &AppHandle,
    settings: &AppSettings,
    model: &str,
    session_id: &str,
    mode: HistoryMode,
    history: Vec<ChatMessage>,
    cancel: &CancelToken,
) -> Option<Vec<ChatMessage>> {
    if !settings.auto_compact {
        return Some(history);
    }
    let Some(context) = crate::commands::settings::context_for(app, model).await else {
        return Some(history);
    };
    let budget = crate::context::history_budget(context, settings.max_tokens);
    let total: usize = history.iter().map(crate::context::estimate_tokens).sum();
    if !crate::compact::needs_compaction(total, budget) {
        return Some(history);
    }
    notice(app, session_id, tr!("chat.compacting"));
    let keep = budget * crate::compact::KEEP_PERCENT / 100;
    match compact(app, settings, model, session_id, mode, keep, cancel).await {
        Ok(Some(_)) => match session_history(app, session_id, model, mode) {
            Ok((_, rebuilt)) => Some(rebuilt),
            Err(e) => {
                log::error!("compacting {session_id}: {e}");
                Some(history)
            }
        },
        Ok(None) => Some(history),
        Err(_) if cancel.is_cancelled() => None,
        Err(e) => {
            log::warn!("compacting {session_id}: {e}");
            notice(app, session_id, tr!("chat.compact-failed", e));
            Some(history)
        }
    }
}

/// "Kompaktuj" in the chat: summarizes the older part now. `None` = the conversation is too
/// short (only the last turns, which always stay word for word).
#[tauri::command]
pub async fn compact_session(
    app: AppHandle,
    session_id: String,
    model: String,
) -> Result<Option<crate::db::SessionSummary>, String> {
    let settings = app.state::<AppState>().settings.get();
    let context = match crate::commands::settings::context_for(&app, &model).await {
        Some(c) => c,
        None if settings.context_length > 0 => settings.context_length,
        None => 32_768,
    };
    let keep = crate::context::history_budget(context, settings.max_tokens) * crate::compact::KEEP_PERCENT / 100;
    let token = app.state::<AppState>().cancels.begin(&session_id);
    let result = compact(&app, &settings, &model, &session_id, HistoryMode::Agent, keep, &token).await;
    app.state::<AppState>().cancels.finish(&session_id, &token);
    result
}

/// The summary of a compacted session (the chat shows where it starts).
#[tauri::command]
pub fn session_summary(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Option<crate::db::SessionSummary>, String> {
    state.db.summary_of(&session_id).map_err(|e| e.0)
}

fn emit_error(app: &AppHandle, session_id: String, message: String) {
    log::error!("czat {session_id}: {message}");
    let _ = app.emit(events::CHAT_ERROR, StreamErrorPayload { session_id, message });
}

fn emit_done(app: &AppHandle, session_id: String, reply: Reply, cancelled: bool) {
    emit_done_with(app, session_id, reply, cancelled, true);
}

/// `chat/done` without the "reply ready" notification (a subtask: its parent's answer notifies).
fn emit_done_quiet(app: &AppHandle, session_id: String, reply: Reply, cancelled: bool) {
    emit_done_with(app, session_id, reply, cancelled, false);
}

fn emit_done_with(app: &AppHandle, session_id: String, reply: Reply, cancelled: bool, notify: bool) {
    if notify && !cancelled {
        let title = crate::notify::session_title(app, &session_id);
        crate::notify::send(app, crate::notify::reply_ready(&title, &reply.content));
    }
    let reasoning = (!reply.reasoning.is_empty()).then_some(reply.reasoning.clone());
    let stats = Some(reply.stats()).filter(|s| !s.is_empty());
    let _ = app.emit(
        events::CHAT_DONE,
        StreamDonePayload {
            session_id,
            full_text: reply.content,
            cancelled,
            reasoning,
            reasoning_ms: reply.reasoning_ms,
            stats,
        },
    );
}

/// Which request this is, for the request inspector: `chat` or `agent` with its step.
#[derive(Clone, Copy)]
struct RequestKind(&'static str, Option<u32>);

async fn run_stream(
    app: &AppHandle,
    session_id: &str,
    settings: &AppSettings,
    request: ChatCompletionRequest,
    cancel: &CancelToken,
    kind: RequestKind,
) -> Result<StreamOutcome, String> {
    let st = app.state::<AppState>();
    let log_id = st.requests.start(session_id, kind.0, kind.1, &settings.api_base, &request, crate::inspect::now_ms());
    let outcome = stream_reply(app, session_id, settings, request, cancel).await;
    st.requests.finish(
        log_id,
        match &outcome {
            Ok(outcome) => crate::inspect::Outcome::from_stream(outcome),
            Err(failed) => (**failed).clone(),
        },
    );
    outcome.map_err(|failed| failed.error.unwrap_or_default())
}

/// A failed request as the inspector shows it; `error` is the text for the user.
type StreamError = Box<crate::inspect::Outcome>;

async fn stream_reply(
    app: &AppHandle,
    session_id: &str,
    settings: &AppSettings,
    request: ChatCompletionRequest,
    cancel: &CancelToken,
) -> Result<StreamOutcome, StreamError> {
    let client = app.state::<AppState>().client.clone();
    let started = std::time::Instant::now();
    // With a long context the first byte can take minutes - make that cancellable too.
    let res = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Ok(StreamOutcome::Cancelled(Reply::default())),
        res = client.start_chat_stream(settings, request) => {
            res.map_err(|e| Box::new(crate::inspect::Outcome::failed(&e)))?
        }
    };
    let send = |(reasoning, content): Batch| {
        if !reasoning.is_empty() {
            let _ = app.emit(
                events::CHAT_REASONING,
                StreamReasoningPayload { session_id: session_id.to_string(), delta: reasoning },
            );
        }
        if !content.is_empty() {
            let _ =
                app.emit(events::CHAT_DELTA, StreamChunkPayload { session_id: session_id.to_string(), delta: content });
        }
    };
    let mut batcher = StreamBatcher::new(started);
    let outcome = consume_stream_since(res.bytes_stream(), cancel, started, |piece| {
        if let Some(batch) = batcher.push(piece, std::time::Instant::now()) {
            send(batch);
        }
    })
    .await;
    // The rest goes out before the caller emits `chat/done` or tool events.
    if let Some(batch) = batcher.finish() {
        send(batch);
    }
    outcome.map_err(|e| Box::new(crate::inspect::Outcome { error: Some(e), ..Default::default() }))
}

/// Stores an assistant reply (and its reasoning, if any); returns the row id.
fn store_reply(db: &crate::db::Db, session_id: &str, reply: &Reply, model: &str) -> Result<i64, String> {
    let stored = db.add_message(session_id, "assistant", &reply.content, None, None, None, false).map_err(|e| e.0)?;
    db.set_model(stored.id, model).map_err(|e| e.0)?;
    if !reply.reasoning.is_empty() {
        db.set_reasoning(stored.id, &reply.reasoning, reply.reasoning_ms).map_err(|e| e.0)?;
    }
    let stats = reply.stats();
    if !stats.is_empty() {
        db.set_stats(stored.id, &stats).map_err(|e| e.0)?;
    }
    Ok(stored.id)
}

/// Keeps the part of a reply that arrived before it was stopped or broke (flagged `cancelled`).
fn store_partial(db: &crate::db::Db, session_id: &str, partial: &Reply, model: &str) -> Result<(), String> {
    if partial.content.is_empty() && partial.reasoning.is_empty() {
        return Ok(());
    }
    let id = store_reply(db, session_id, partial, model)?;
    db.mark_cancelled(id).map_err(|e| e.0)
}

/// Plain streaming chat: emits `chat/delta`, `chat/done`, `chat/error`.
/// A stopped reply is kept (flagged `cancelled`) when any text arrived.
#[tauri::command]
pub async fn chat_stream(app: AppHandle, req: ChatRequest) -> Result<(), String> {
    let (settings, history) = record_user_turn(&app, &req, HistoryMode::Plain)?;
    let token = app.state::<AppState>().cancels.begin(&req.session_id);
    let Some(history) =
        compact_if_needed(&app, &settings, &req.model, &req.session_id, HistoryMode::Plain, history, &token).await
    else {
        app.state::<AppState>().cancels.finish(&req.session_id, &token);
        emit_done(&app, req.session_id, Reply::default(), true);
        return Ok(());
    };
    let history = fit_to_context(&app, &settings, &req.model, &req.session_id, history).await;
    let model = req.model.clone();
    let request = ChatCompletionRequest {
        model: req.model,
        messages: history,
        stream: true,
        temperature: settings.temperature,
        top_p: settings.top_p,
        max_tokens: max_tokens_limit(settings.max_tokens),
        tools: None,
        tool_choice: None,
        stream_options: usage_option(),
        ..Default::default()
    }
    .with_sampling(&settings);
    let session_id = req.session_id;

    let outcome = run_stream(&app, &session_id, &settings, request, &token, RequestKind("chat", None)).await;
    app.state::<AppState>().cancels.finish(&session_id, &token);

    let st = app.state::<AppState>();
    match outcome {
        Ok(StreamOutcome::Completed(reply)) if reply.content.trim().is_empty() && reply.reasoning.is_empty() => {
            emit_error(&app, session_id, tr!("chat.empty-reply"));
        }
        Ok(StreamOutcome::Completed(reply)) => {
            store_reply(&st.db, &session_id, &reply, &model)
                .map_err(|e| format!("failed to persist assistant message: {e}"))?;
            maybe_name_session(&app, &settings, &session_id, &model);
            emit_done(&app, session_id, reply, false);
        }
        Ok(StreamOutcome::Cancelled(partial)) => {
            store_partial(&st.db, &session_id, &partial, &model)?;
            emit_done(&app, session_id, partial, true);
        }
        Ok(StreamOutcome::Broken(partial, message)) => {
            store_partial(&st.db, &session_id, &partial, &model)?;
            emit_error(&app, session_id, message);
        }
        Err(message) => emit_error(&app, session_id, message),
    }
    Ok(())
}

/// "Kontynuuj": streams the rest of a reply cut off by `max_tokens` and appends it to the
/// same stored message (the UI reloads the history on `chat/done`).
#[tauri::command]
pub async fn continue_reply(app: AppHandle, session_id: String, message_id: i64, model: String) -> Result<(), String> {
    let st = app.state::<AppState>();
    let stored = st.db.messages_of(&session_id).map_err(|e| e.0)?;
    let files = st.db.attachment_contents(&session_id).map_err(|e| e.0)?;
    let settings = st.settings.get();
    let project_dir = st.db.project_dir(&session_id);
    let assistant = st.db.session_assistant(&session_id);
    let prompt = crate::project::system_prompt(base_prompt(&settings, assistant.as_deref()), project_dir.as_deref());
    let today = crate::tools::format_local_date(&chrono::Local::now());
    // "Kontynuuj" is a plain completion of the cut reply (no tools).
    let memory = memory_note(&st, &settings);
    let env = Environment {
        model: &model,
        today: &today,
        agent: false,
        web: false,
        remember: false,
        memory: &memory,
        mcp: "",
        project_dir: project_dir.as_deref(),
        read_only: false,
        computer: false,
        autonomous: false,
        subtask: false,
    };
    let summary = st.db.summary_of(&session_id).map_err(|e| e.0)?;
    let (stored, summary_note) = apply_summary(stored, summary.as_ref());
    let prompt = with_note(prompt, &kit_note(&st, &env));
    let prompt = with_note(full_system_prompt(prompt, &env), &summary_note);
    let history = with_system_prompt(&prompt, continuation_history(&stored, message_id, &files)?);
    let history = fit_to_context(&app, &settings, &model, &session_id, history).await;
    let request = ChatCompletionRequest {
        model,
        messages: history,
        stream: true,
        temperature: settings.temperature,
        top_p: settings.top_p,
        max_tokens: max_tokens_limit(settings.max_tokens),
        stream_options: usage_option(),
        ..Default::default()
    }
    .with_sampling(&settings);
    let token = st.cancels.begin(&session_id);
    let outcome = run_stream(&app, &session_id, &settings, request, &token, RequestKind("chat", None)).await;
    st.cancels.finish(&session_id, &token);
    match outcome {
        Ok(StreamOutcome::Completed(reply)) | Ok(StreamOutcome::Cancelled(reply)) => {
            let cancelled = token.is_cancelled();
            if !reply.content.is_empty() {
                st.db.append_content(&session_id, message_id, &reply.content).map_err(|e| e.0)?;
            }
            // The latest stats describe the message now (incl. whether it was cut off again).
            st.db.set_stats(message_id, &reply.stats()).map_err(|e| e.0)?;
            emit_done(&app, session_id, reply, cancelled);
        }
        Ok(StreamOutcome::Broken(partial, message)) => {
            st.db.append_content(&session_id, message_id, &partial.content).map_err(|e| e.0)?;
            emit_error(&app, session_id, message);
        }
        Err(message) => emit_error(&app, session_id, message),
    }
    Ok(())
}

/// A message typed while the agent works on `session_id`: it joins the run at its next step.
/// `false` = no agent run is taking messages (the UI then sends it as a normal message later).
#[tauri::command]
pub fn steer_chat(app: AppHandle, session_id: String, message: String) -> bool {
    app.state::<AppState>().steering.push(&session_id, &message)
}

/// Agent mode: every model call is streamed (`chat/delta`, `chat/reasoning`),
/// tool calls are reported as `agent/tool`, the run ends with `chat/done`.
/// The whole exchange is stored, so the history stays valid for the next request.
/// Messages sent meanwhile (`steer_chat`) join the run between steps (`agent/steered`).
#[tauri::command]
pub async fn chat_agent(app: AppHandle, req: ChatRequest) -> Result<(), String> {
    let (settings, history) = record_user_turn(&app, &req, HistoryMode::Agent)?;
    let session_id = req.session_id.clone();
    let token = app.state::<AppState>().cancels.begin(&session_id);
    let Some(history) =
        compact_if_needed(&app, &settings, &req.model, &session_id, HistoryMode::Agent, history, &token).await
    else {
        app.state::<AppState>().cancels.finish(&session_id, &token);
        emit_done(&app, session_id, Reply::default(), true);
        return Ok(());
    };
    let history = fit_to_context(&app, &settings, &req.model, &req.session_id, history).await;
    let job = AgentJob {
        session_id: session_id.clone(),
        model: req.model.clone(),
        max_steps: step_limit(settings.max_agent_steps),
        // Subtasks only in agent mode (they read files of the project).
        delegate: settings.agent_enabled,
        subtask: None,
    };
    let run = match run_session_agent(app.clone(), settings.clone(), history, token.clone(), job).await {
        Ok(run) => run,
        Err(message) => {
            emit_error(&app, session_id, message);
            return Ok(());
        }
    };
    if let Some(message) = run.error {
        emit_error(&app, session_id, message);
        return Ok(());
    }
    if !run.cancelled {
        maybe_name_session(&app, &settings, &session_id, &req.model);
    }
    let reply = Reply { content: run.text, ..Default::default() };
    emit_done(&app, session_id, reply, run.cancelled);
    Ok(())
}

/// A session B working for the `delegate_task` call `call_id` of session A (`parent_id`).
#[derive(Clone)]
struct SubtaskLink {
    parent_id: String,
    call_id: String,
    title: String,
}

impl SubtaskLink {
    fn emit(&self, app: &AppHandle, child_id: &str, status: &str, step: u32, tool: Option<&str>) {
        let payload = crate::ipc::SubtaskPayload {
            session_id: self.parent_id.clone(),
            call_id: self.call_id.clone(),
            child_id: child_id.to_string(),
            title: self.title.clone(),
            status: status.into(),
            step,
            tool: tool.map(str::to_string),
        };
        let _ = app.emit(events::AGENT_SUBTASK, payload);
    }
}

/// One agent run in a session whose user turn and history are ready.
struct AgentJob {
    session_id: String,
    model: String,
    max_steps: u32,
    /// Offer `delegate_task` (never inside a subtask: depth 1).
    delegate: bool,
    subtask: Option<SubtaskLink>,
}

/// Runs the agent for `job.session_id` (tools, approvals, steering, events) and stores the
/// transcript; the caller announces the end (`chat/done`). Shared by a chat and its subtasks.
/// Boxed with a named type: a subtask runs this again from inside a tool call (async recursion).
fn run_session_agent(
    app: AppHandle,
    settings: AppSettings,
    history: Vec<ChatMessage>,
    token: CancelToken,
    job: AgentJob,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<AgentRun, String>> + Send>> {
    Box::pin(async move { agent_job(&app, &settings, &history, &token, job).await })
}

/// Sends a tool card and keeps it for a pane that comes back to the session mid-run.
fn emit_tool(app: &AppHandle, card: crate::ipc::AgentToolPayload) {
    app.state::<AppState>().live.record(&card);
    let _ = app.emit(events::AGENT_TOOL, card);
}

/// What the `mcp_admin` tools need: the saved servers, saving them, connecting to them.
fn mcp_admin(app: &AppHandle) -> crate::mcp_client::McpAdmin {
    let (load, save, connect) = (app.clone(), app.clone(), app.clone());
    crate::mcp_client::McpAdmin {
        load: std::sync::Arc::new(move || load.state::<AppState>().settings.get().mcp_servers),
        save: std::sync::Arc::new(move |list: &[crate::config::McpServer]| {
            save.state::<AppState>().settings.update(|s| s.mcp_servers = list.to_vec()).map(|_| ())
        }),
        connect: std::sync::Arc::new(move |list| {
            let app = connect.clone();
            Box::pin(async move { app.state::<AppState>().mcp.tools(&list).await })
        }),
    }
}

async fn agent_job(
    app: &AppHandle,
    settings: &AppSettings,
    history: &[ChatMessage],
    token: &CancelToken,
    job: AgentJob,
) -> Result<AgentRun, String> {
    let AgentJob { session_id, model, max_steps, delegate, subtask } = job;

    // MCP servers start on first use and stay up between messages.
    // With only internet access on (agent mode off) there are no local or MCP tools.
    let servers = if settings.agent_enabled { settings.mcp_servers.clone() } else { Vec::new() };
    let (routes, problems) = app.state::<AppState>().mcp.tools(&servers).await;
    for message in problems {
        log::warn!("MCP: {message}");
        let _ = app.emit(
            events::AGENT_NOTICE,
            AgentNoticePayload { session_id: session_id.clone(), message: format!("MCP — {message}") },
        );
    }
    let project_dir = app.state::<AppState>().db.project_dir(&session_id);
    // Files this reply changes are backed up first ("Cofnij zmiany plików" under the reply).
    let checkpoint_id = uuid::Uuid::new_v4().to_string();
    let backup: crate::mcp_client::Backup = {
        let (app, session_id, checkpoint_id) = (app.clone(), session_id.clone(), checkpoint_id.clone());
        std::sync::Arc::new(move |path: &std::path::Path| {
            app.state::<AppState>().db.backup_file(&session_id, &checkpoint_id, path)
        })
    };
    // Computer control: off by default, agent mode only, never in a subtask. The controlled window
    // lives as long as this reply; the approval gate reads it to name the program.
    let desktop = (settings.computer_use && settings.agent_enabled && subtask.is_none())
        .then(|| crate::desktop::DesktopTools::system(&settings.computer_blocked_apps));
    let local = AgentTools::new(routes)
        .with_cancel(token.clone())
        .with_project(project_dir.clone())
        .with_backup(backup)
        .with_web(settings.web_search.then(|| settings.searxng_url.clone()))
        .with_local(settings.agent_enabled)
        .with_read_only(app.state::<AppState>().db.session_read_only(&session_id))
        .with_memory(settings.memory_enabled.then(|| app.state::<AppState>().memory.clone()))
        .with_processes(Some((app.state::<AppState>().processes.clone(), session_id.clone())))
        // The agent manages MCP servers itself (not from inside a subtask).
        .with_mcp_admin((settings.agent_enabled && subtask.is_none()).then(|| mcp_admin(app)))
        .with_desktop(desktop.clone());
    let delegate_fn: Option<crate::delegate::DelegateFn> = delegate.then(|| {
        let (app, parent_id, parent_token, model) = (app.clone(), session_id.clone(), token.clone(), model.clone());
        let f: crate::delegate::DelegateFn = std::sync::Arc::new(move |call: ToolCall, args: serde_json::Value| {
            let (app, parent_id, parent_token, model) =
                (app.clone(), parent_id.clone(), parent_token.clone(), model.clone());
            Box::pin(async move { run_subtask(app, parent_id, parent_token, model, call, args).await })
        });
        f
    });
    let tools = crate::delegate::Delegating::new(local, delegate_fn);

    let steps = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let turn = |messages: Vec<ChatMessage>, specs: Vec<ToolSpec>| {
        let (app, token, settings, session_id) = (app.clone(), token.clone(), settings.clone(), session_id.clone());
        let step = steps.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        let request = ChatCompletionRequest {
            model: model.clone(),
            messages,
            stream: true,
            temperature: settings.temperature,
            top_p: settings.top_p,
            max_tokens: max_tokens_limit(settings.max_tokens),
            tools: (!specs.is_empty()).then_some(specs),
            tool_choice: None,
            stream_options: usage_option(),
            ..Default::default()
        }
        .with_sampling(&settings);
        async move { run_stream(&app, &session_id, &settings, request, &token, RequestKind("agent", Some(step))).await }
    };
    let approve = |step: u32, call: ToolCall| {
        let (app, token, session_id, subtask) = (app.clone(), token.clone(), session_id.clone(), subtask.clone());
        let mut allowed_dirs = settings.allowed_dirs.clone();
        allowed_dirs.extend(project_dir.clone());
        let rules = settings.tool_rules.clone();
        // Decide on the arguments as they will run (relative paths inside the project); a desktop
        // call also names its program (`_app`), which the card shows and a session grant covers.
        let call = match serde_json::from_str::<serde_json::Value>(&call.arguments) {
            Ok(args) => {
                let args = match &desktop {
                    Some(d) if crate::desktop::is_desktop_tool(&call.name) => d.annotate(&call.name, &args),
                    _ => crate::project::resolve_args(&call.name, &args, project_dir.as_deref()),
                };
                ToolCall { arguments: args.to_string(), ..call }
            }
            Err(_) => call,
        };
        async move {
            // Read-only session: a write call is refused before anyone is asked.
            if app.state::<AppState>().db.session_read_only(&session_id) && !crate::readonly::allows(&call.name) {
                return Approval::Blocked(crate::readonly::refusal(&call.name));
            }
            // Autonomous session (risky): nothing asks, only "deny" rules still block.
            let on = app.state::<AppState>().db.session_autonomous(&session_id);
            let reason = match approval::autonomous(approval::decide_with_rules(&call, &allowed_dirs, &rules), on) {
                Decision::Auto => return Approval::Allow,
                Decision::Deny(reason) => return Approval::Blocked(reason),
                Decision::Ask(reason) => reason,
            };
            let st = app.state::<AppState>();
            // Servers as saved now: the agent may have added or changed one in this reply.
            let servers = st.settings.get().mcp_servers;
            if crate::mcp_admin::is_trusted_call(&call.name, &servers) {
                return Approval::Allow;
            }
            let reason = if crate::mcp_admin::is_admin_tool(&call.name) {
                let args = serde_json::from_str(&call.arguments).unwrap_or_default();
                crate::mcp_admin::approval_reason(&call.name, &args, &servers)
            } else {
                reason
            };
            if st.approvals.allows(&session_id, &call) {
                return Approval::Allow;
            }
            let answer = st.approvals.wait_for(&session_id, &call.id);
            let notice = crate::notify::approval_needed(&crate::notify::session_title(&app, &session_id), &reason);
            let mut pending = tool_payload(max_steps, &session_id, step, &call, "pending", Some(reason), None, None);
            pending.preview = approval::change_preview(&call);
            emit_tool(&app, pending);
            if let Some(link) = &subtask {
                link.emit(&app, &session_id, "pending", step, Some(&call.name));
            }
            crate::notify::send(&app, notice);
            let decision = tokio::select! {
                biased;
                _ = token.cancelled() => None,
                d = answer => d.ok(),
            };
            st.approvals.forget(&session_id, &call.id);
            match decision {
                None => Approval::Cancelled,
                Some(ToolDecision::Deny) => Approval::Deny,
                Some(ToolDecision::Allow) => Approval::Allow,
                Some(ToolDecision::AllowSession) => {
                    st.approvals.grant(&session_id, &approval::grant_scope(&call));
                    Approval::Allow
                }
                Some(ToolDecision::AllowSessionTool) => {
                    st.approvals.grant(&session_id, &approval::tool_grant(&call));
                    Approval::Allow
                }
                Some(ToolDecision::AllowAlways) if !approval::saves_rule(&call) => {
                    st.approvals.grant(&session_id, &approval::grant_scope(&call));
                    Approval::Allow
                }
                Some(ToolDecision::AllowAlways) => {
                    // Saved for every session (Ustawienia → Uprawnienia).
                    let rule = approval::rule_for(&call);
                    let _ = st.settings.update(|s| {
                        if !s.tool_rules.contains(&rule) {
                            s.tool_rules.push(rule.clone());
                        }
                    });
                    Approval::Allow
                }
            }
        }
    };
    let on_event = |event: AgentEvent| {
        if let (Some(link), AgentEvent::ToolStarted { step, call } | AgentEvent::ToolFinished { step, call, .. }) =
            (&subtask, &event)
        {
            link.emit(app, &session_id, "running", *step, Some(&call.name));
        }
        let payload = match event {
            AgentEvent::ToolStarted { step, call } => {
                tool_payload(max_steps, &session_id, step, &call, "running", None, None, None)
            }
            AgentEvent::ToolFinished { step, call, outcome, duration_ms } => {
                log::info!("tool {} · {} · {duration_ms} ms", call.name, if outcome.ok { "ok" } else { "error" });
                tool_payload(
                    max_steps,
                    &session_id,
                    step,
                    &call,
                    if outcome.ok { "done" } else { "error" },
                    None,
                    Some(outcome.message),
                    Some(duration_ms),
                )
            }
            AgentEvent::Trimmed => return notice(app, &session_id, tr!("agent.trimmed")),
            AgentEvent::Steered { count } => {
                let payload = crate::ipc::AgentSteeredPayload { session_id: session_id.clone(), count: count as u32 };
                let _ = app.emit(events::AGENT_STEERED, payload);
                return;
            }
        };
        emit_tool(app, payload);
    };
    let steer = || app.state::<AppState>().steering.take(&session_id);
    let context = crate::commands::settings::context_for(app, &model).await;
    let limits = crate::agent::Limits {
        steps: max_steps,
        context: context.map(|c| crate::context::run_budget(c, settings.max_tokens)),
    };

    app.state::<AppState>().steering.begin(&session_id);
    app.state::<AppState>().live.begin(&session_id);
    let run = run_agent(history, &tools, limits, turn, approve, steer, on_event).await;
    // Not taken in time: the UI still holds those messages and sends them next.
    app.state::<AppState>().steering.end(&session_id);
    app.state::<AppState>().live.end(&session_id);
    app.state::<AppState>().cancels.finish(&session_id, token);

    // Also after a failed request: what the tools did, and the way to undo it, must not be lost.
    let db = &app.state::<AppState>().db;
    let mut last_assistant = None;
    for row in transcript_rows(&run) {
        let stored = db
            .add_message(
                &session_id,
                &row.role,
                &row.content,
                row.tool_calls.as_deref(),
                row.tool_call_id.as_deref(),
                row.tool_name.as_deref(),
                row.is_error,
            )
            .map_err(|e| e.0)?;
        if row.role == "assistant" {
            db.set_model(stored.id, &model).map_err(|e| e.0)?;
            last_assistant = Some(stored.id);
        }
        if !row.reasoning.is_empty() {
            db.set_reasoning(stored.id, &row.reasoning, row.reasoning_ms).map_err(|e| e.0)?;
        }
        if row.cancelled {
            db.mark_cancelled(stored.id).map_err(|e| e.0)?;
        }
        if !row.stats.is_empty() {
            db.set_stats(stored.id, &row.stats).map_err(|e| e.0)?;
        }
    }
    if let (Some(id), true) = (last_assistant, db.checkpoint_exists(&checkpoint_id)) {
        db.set_message_checkpoint(id, &checkpoint_id).map_err(|e| e.0)?;
    }

    Ok(run)
}

/// `delegate_task` of session A: creates session B for the task, runs its agent (A waits; Stop in A
/// stops B too) and returns B's answer as the tool result. B's work stays in B.
async fn run_subtask(
    app: AppHandle,
    parent_id: String,
    parent_token: CancelToken,
    model: String,
    call: ToolCall,
    args: serde_json::Value,
) -> crate::tools::ToolOutcome {
    use crate::tools::ToolOutcome;
    let task = match crate::delegate::parse(&args) {
        Ok(task) => task,
        Err(e) => return ToolOutcome::err(e),
    };
    let st = app.state::<AppState>();
    // A read-only chat only hands out read-only work.
    let read_only = !task.write || st.db.session_read_only(&parent_id);
    let title = crate::delegate::session_title(&task);
    let child = match st.db.create_subtask(&parent_id, &call.id, &title, read_only, &model) {
        Ok(child) => child,
        Err(e) => return ToolOutcome::err(tr!("subtask.not-created", e = e.0)),
    };
    if let Err(e) = st.db.add_message(&child.id, "user", &task.task, None, None, None, false) {
        return ToolOutcome::err(tr!("subtask.task-not-saved", e = e.0));
    }
    let link = SubtaskLink { parent_id, call_id: call.id.clone(), title };
    link.emit(&app, &child.id, "running", 0, None);

    let token = st.cancels.begin(&child.id);
    // Stop in A stops B; Stop in B (its own token) ends only B.
    let watcher = {
        let (parent_token, token) = (parent_token.clone(), token.clone());
        tauri::async_runtime::spawn(async move {
            tokio::select! {
                _ = parent_token.cancelled() => token.cancel(),
                _ = token.cancelled() => {}
            }
        })
    };
    let outcome = async {
        let (settings, history) = session_history(&app, &child.id, &model, HistoryMode::Agent)?;
        let history = fit_to_context(&app, &settings, &model, &child.id, history).await;
        let job = AgentJob {
            session_id: child.id.clone(),
            model: model.clone(),
            max_steps: step_limit(settings.max_agent_steps).min(crate::delegate::MAX_STEPS),
            delegate: false,
            subtask: Some(link.clone()),
        };
        run_session_agent(app.clone(), settings, history, token.clone(), job).await
    }
    .await;
    st.cancels.finish(&child.id, &token);
    token.cancel(); // ends the watcher
    let _ = watcher.await;
    match outcome.and_then(|run| run.error.clone().map_or(Ok(run), Err)) {
        Ok(run) => {
            link.emit(&app, &child.id, if run.cancelled { "cancelled" } else { "done" }, 0, None);
            let result = crate::delegate::result(&task, &run.text, run.cancelled);
            emit_done_quiet(&app, child.id, Reply { content: run.text, ..Default::default() }, run.cancelled);
            result
        }
        Err(message) => {
            link.emit(&app, &child.id, "error", 0, None);
            emit_error(&app, child.id, message.clone());
            ToolOutcome::err(tr!("subtask.failed", title = task.title, message))
        }
    }
}

/// After the session's first exchange, asks the model (in the background) for a short
/// title and announces it as `session/title`. Failures only go to the log.
fn maybe_name_session(app: &AppHandle, settings: &AppSettings, session_id: &str, model: &str) {
    if !settings.auto_title {
        return;
    }
    let st = app.state::<AppState>();
    let Ok(messages) = st.db.messages_of(session_id) else { return };
    let mut users = messages.iter().filter(|m| m.role == "user");
    let (Some(question), None) = (users.next(), users.next()) else { return };
    let Some(answer) = messages.iter().rev().find(|m| m.role == "assistant" && !m.content.trim().is_empty()) else {
        return;
    };
    let mut question_text = question.content.clone();
    for a in &question.attachments {
        question_text.push_str(&format!("\n[{}]", tr!("title.file", name = a.name)));
    }
    let request = ChatCompletionRequest {
        model: model.to_string(),
        messages: crate::title::title_prompt(&question_text, &answer.content),
        stream: true,
        temperature: 0.3,
        top_p: settings.top_p,
        max_tokens: Some(crate::title::TITLE_MAX_TOKENS),
        ..Default::default()
    };
    let (app, settings, session_id) = (app.clone(), settings.clone(), session_id.to_string());
    tauri::async_runtime::spawn(async move {
        let st = app.state::<AppState>();
        let client = st.client.clone();
        let log_id =
            st.requests.start(&session_id, "title", None, &settings.api_base, &request, crate::inspect::now_ms());
        let reply = match client.start_chat_stream(&settings, request).await {
            Ok(res) => {
                consume_stream_since(res.bytes_stream(), &CancelToken::new(), std::time::Instant::now(), |_| {}).await
            }
            Err(e) => {
                st.requests.finish(log_id, crate::inspect::Outcome::failed(&e));
                Err(e.to_string())
            }
        };
        if let Ok(outcome) = &reply {
            st.requests.finish(log_id, crate::inspect::Outcome::from_stream(outcome));
        }
        let raw = match reply {
            Ok(StreamOutcome::Completed(r)) => r.content,
            Ok(StreamOutcome::Cancelled(_)) => return,
            Ok(StreamOutcome::Broken(_, e)) | Err(e) => {
                log::warn!("session title: {e}");
                return;
            }
        };
        let Some(title) = crate::title::clean_title(&raw) else { return };
        if app.state::<AppState>().db.rename_session(&session_id, &title).is_ok() {
            let _ = app.emit(events::SESSION_TITLE, crate::ipc::SessionTitlePayload { session_id, title });
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn tool_payload(
    max_steps: u32,
    session_id: &str,
    step: u32,
    call: &ToolCall,
    status: &str,
    reason: Option<String>,
    output: Option<String>,
    duration_ms: Option<i64>,
) -> AgentToolPayload {
    AgentToolPayload {
        session_id: session_id.to_string(),
        call_id: call.id.clone(),
        name: call.name.clone(),
        arguments: call.arguments.clone(),
        status: status.into(),
        reason,
        output,
        duration_ms,
        step,
        // 0 = no limit ("krok n" instead of "krok n/max" in the UI).
        max_steps: if max_steps == UNLIMITED_STEPS { 0 } else { max_steps },
        preview: None,
    }
}

/// The user's answer to a tool call shown as "Czeka na zgodę".
/// Returns `false` when the call is no longer waiting.
#[tauri::command]
pub fn resolve_tool_call(
    state: State<'_, AppState>,
    session_id: String,
    call_id: String,
    decision: ToolDecision,
) -> bool {
    state.approvals.resolve(&session_id, &call_id, decision)
}

/// Stops the reply running for `session_id` ("Zatrzymaj" / Esc).
/// Returns `false` when nothing was running.
#[tauri::command]
pub fn cancel_chat(state: State<'_, AppState>, session_id: String) -> bool {
    state.cancels.cancel(&session_id)
}

/// "Pokaż zmiany": what an agent reply changed in each file (backup against the disk now).
#[tauri::command]
pub async fn checkpoint_changes(
    app: AppHandle,
    session_id: String,
    checkpoint_id: String,
) -> Result<Vec<crate::diff::FileChange>, String> {
    super::in_background(move || app.state::<AppState>().db.checkpoint_changes(&session_id, &checkpoint_id)).await?
}

/// "Cofnij" on one hunk in "Pokaż zmiany"; returns the file's changes now.
#[tauri::command]
pub async fn revert_hunk(
    app: AppHandle,
    session_id: String,
    checkpoint_id: String,
    path: String,
    header: String,
) -> Result<crate::diff::FileChange, String> {
    super::in_background(move || app.state::<AppState>().db.revert_hunk(&session_id, &checkpoint_id, &path, &header))
        .await?
}

/// "Cofnij plik" in "Pokaż zmiany": one file as it was before the reply.
#[tauri::command]
pub async fn revert_file(
    app: AppHandle,
    session_id: String,
    checkpoint_id: String,
    path: String,
) -> Result<crate::diff::FileChange, String> {
    super::in_background(move || app.state::<AppState>().db.revert_file(&session_id, &checkpoint_id, &path)).await?
}

/// "Cofnij zmiany plików": puts back every file an agent reply changed; returns the paths.
#[tauri::command]
pub async fn restore_checkpoint(
    app: AppHandle,
    session_id: String,
    checkpoint_id: String,
) -> Result<Vec<String>, String> {
    let paths =
        super::in_background(move || app.state::<AppState>().db.restore_checkpoint(&session_id, &checkpoint_id))
            .await??;
    log::info!("agent changes reverted: {} files", paths.len());
    Ok(paths)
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
        // "Ponów": the current reply stays available as a version ("‹ 1/2 ›").
        None => state.db.keep_reply_as_version(&session_id, message_id).map_err(|e| e.0)?,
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
pub async fn inspect_attachment(input: AttachmentInput) -> Result<AttachmentCheck, String> {
    tauri::async_runtime::spawn_blocking(move || prepare_input(&input).map(|p| p.check()))
        .await
        .map_err(|e| e.to_string())?
}

/// A stored image attachment as a `data:` URL (thumbnail in the history).
#[tauri::command]
pub async fn attachment_image(app: AppHandle, id: i64) -> Result<Option<String>, String> {
    super::in_background(move || app.state::<AppState>().db.attachment_image(id).map_err(|e| e.0)).await?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::TranscriptEntry;
    use crate::tools::ToolOutcome;

    #[test]
    fn the_model_knows_where_it_runs() {
        let env = Environment {
            model: "Qwen4-35B",
            today: "2026-12-05 (sobota)",
            agent: false,
            web: false,
            remember: false,
            memory: "",
            mcp: "",
            project_dir: None,
            read_only: false,
            computer: false,
            autonomous: false,
            subtask: false,
        };
        let note = environment_note(&env);
        assert!(note.contains("lLLM Desktop") && note.contains(host_os().0), "{note}");
        assert!(note.contains("Qwen4-35B") && note.contains("2026-12-05 (sobota)"), "{note}");
        assert!(note.contains("bez narzędzi"), "plain chat: {note}");
        assert!(!note.contains("folder projektu"), "{note}");
        let en = crate::i18n::with_language("en", || environment_note(&env));
        assert!(en.starts_with("You are running in lLLM Desktop") && en.contains("without tools"), "{en}");

        let note =
            environment_note(&Environment { agent: true, web: true, project_dir: Some(r"D:\Projekty\lLLM"), ..env });
        assert!(note.contains("read_file") && note.contains("run_command"), "agent tools named: {note}");
        assert!(note.contains("git_status") && note.contains("git_commit"), "git tools named: {note}");
        assert!(note.contains("start_process") && note.contains("process_output"), "background processes: {note}");
        assert!(note.contains("update_plan"), "plan tool: {note}");
        assert!(note.contains("mcp_add_server") && note.contains("mcp_list_servers"), "managing MCP: {note}");
        let with_servers = environment_note(&Environment { agent: true, mcp: "blender, fs", ..env });
        assert!(with_servers.contains("blender, fs"), "{with_servers}");
        assert!(!environment_note(&env).contains("mcp_add_server"), "plain chat has no MCP tools");
        assert!(note.contains("internet"), "{note}");
        assert!(note.contains(r"D:\Projekty\lLLM"), "{note}");

        assert!(!note.contains("focus_window"), "computer control is off: {note}");
        assert!(note.contains("„Komputer”"), "the model can ask for computer control: {note}");
        assert!(note.contains("delegate_task"), "subtasks: {note}");
        assert!(note.contains("Cofnij zmiany plików"), "changes can be undone: {note}");
        assert!(!note.contains("autonomicznie"), "{note}");
        assert!(note.contains("czekają na zgodę"), "approvals: {note}");
        let auto = environment_note(&Environment { agent: true, autonomous: true, ..env });
        assert!(auto.contains("autonomicznie"), "{auto}");
        assert!(!auto.contains("czekają na zgodę"), "autonomous: nothing waits: {auto}");
        let offline = environment_note(&Environment { agent: true, ..env });
        assert!(offline.contains("„Internet”"), "the model can ask for internet access: {offline}");
        let child = environment_note(&Environment { agent: true, subtask: true, ..env });
        assert!(!child.contains("delegate_task") && !child.contains("„Komputer”"), "{child}");
        for plain in [environment_note(&env), note.clone()] {
            assert!(plain.contains("mermaid") && plain.contains("html"), "artifact preview: {plain}");
        }
        let computer = environment_note(&Environment { agent: true, computer: true, ..env });
        assert!(computer.contains("focus_window") && computer.contains("screenshot"), "{computer}");
        assert!(!computer.contains("„Komputer”"), "{computer}");
        let ro_computer = environment_note(&Environment { agent: true, computer: true, read_only: true, ..env });
        assert!(!ro_computer.contains("focus_window"), "read-only has no computer control: {ro_computer}");

        let ro = environment_note(&Environment { agent: true, read_only: true, ..env });
        assert!(ro.contains(&crate::readonly::system_note()), "{ro}");
        assert!(ro.contains("read_file") && ro.contains("git_diff"), "{ro}");
        assert!(!ro.contains("mcp_add_server"), "read-only cannot change servers: {ro}");
        assert!(
            !ro.contains("write_file") && !ro.contains("run_command") && !ro.contains("git_commit"),
            "no write tools named: {ro}"
        );
    }

    #[test]
    fn the_system_prompt_stays_the_same_all_day_so_the_server_can_reuse_its_cache() {
        // Servers (llama.cpp, TabbyAPI, LM Studio) reuse the work done on an unchanged prefix of the
        // conversation; a clock in the system prompt changed it on every message.
        use chrono::TimeZone;
        let tz = chrono::FixedOffset::east_opt(3600).unwrap();
        let morning = crate::tools::format_local_date(&tz.with_ymd_and_hms(2026, 12, 5, 8, 1, 2).unwrap());
        let evening = crate::tools::format_local_date(&tz.with_ymd_and_hms(2026, 12, 5, 23, 59, 59).unwrap());
        assert_eq!(morning, "2026-12-05 (sobota)");
        let env = |today| Environment {
            model: "m",
            today,
            agent: true,
            web: true,
            remember: true,
            memory: "",
            mcp: "",
            project_dir: None,
            read_only: false,
            computer: false,
            autonomous: false,
            subtask: false,
        };
        let a = full_system_prompt("Bądź zwięzły.".into(), &env(&morning));
        assert_eq!(a, full_system_prompt("Bądź zwięzły.".into(), &env(&evening)));
        assert!(a.contains("2026-12-05 (sobota)") && !a.contains("08:01"), "{a}");
        assert!(a.contains("get_local_time"), "the model knows where to get the exact time: {a}");
    }

    #[test]
    fn a_sessions_assistant_replaces_the_system_prompt_from_the_settings() {
        let mut s = AppSettings { system_prompt: "Odpowiadaj po polsku.".into(), ..AppSettings::default() };
        s.assistants.push(crate::config::Assistant {
            id: "rec".into(),
            name: "Recenzent".into(),
            prompt: "Recenzuj kod.".into(),
            ..Default::default()
        });
        assert_eq!(base_prompt(&s, Some("rec")), "Recenzuj kod.");
        assert_eq!(base_prompt(&s, None), "Odpowiadaj po polsku.");
        assert_eq!(
            base_prompt(&s, Some("usunięty")),
            "Odpowiadaj po polsku.",
            "a deleted assistant falls back to the settings"
        );
    }

    #[test]
    fn remembered_notes_reach_every_conversation() {
        let env = Environment {
            model: "m",
            today: "t",
            agent: false,
            web: false,
            remember: false,
            memory: "",
            mcp: "",
            project_dir: None,
            read_only: false,
            computer: false,
            autonomous: false,
            subtask: false,
        };
        assert!(!environment_note(&env).contains("remember"), "plain chat without memory tool");
        let with = Environment { remember: true, memory: "## Pamięć\n\n### Kot\nFilemon", ..env };
        let note = environment_note(&with);
        assert!(note.contains("remember"), "the model knows it can save: {note}");
        assert!(!note.contains("bez narzędzi"), "{note}");
        assert!(!note.contains("   "), "no stray run of spaces from a broken line continuation: {note}");
        let p = full_system_prompt("Bądź zwięzły.".into(), &with);
        assert!(p.contains("Bądź zwięzły.") && p.ends_with("### Kot\nFilemon"), "memory after the user's prompt: {p}");
    }

    #[test]
    fn the_environment_note_comes_before_the_users_system_prompt() {
        let env = Environment {
            model: "m",
            today: "t",
            agent: false,
            web: false,
            remember: false,
            memory: "",
            mcp: "",
            project_dir: None,
            read_only: false,
            computer: false,
            autonomous: false,
            subtask: false,
        };
        let p = full_system_prompt("Bądź zwięzły.".into(), &env);
        assert!(p.starts_with(&environment_note(&env)), "{p}");
        assert!(p.ends_with("\n\nBądź zwięzły."), "{p}");
        let web = Environment { agent: false, web: true, ..env };
        assert!(full_system_prompt(String::new(), &web).contains("web_search"), "the web note stays");
    }

    #[test]
    fn with_internet_the_system_prompt_tells_the_model_it_can_search() {
        let p = agent_prompt("Bądź zwięzły.".into(), true, "2026-12-04");
        assert!(p.starts_with("Bądź zwięzły.\n\n"));
        assert!(p.contains("web_search") && p.contains("2026-12-04"));
        assert_eq!(agent_prompt("Bądź zwięzły.".into(), false, "2026-12-04"), "Bądź zwięzły.");
        assert_eq!(agent_prompt(String::new(), true, "d"), crate::web::system_note("d"));
    }

    fn stored(role: &str, content: &str) -> Message {
        Message {
            id: 0,
            role: role.into(),
            content: content.into(),
            tool_calls: None,
            tool_call_id: None,
            tool_name: None,
            is_error: 0,
            timestamp: 0,
            cancelled: false,
            reasoning: None,
            reasoning_ms: None,
            model: None,
            attachments: Vec::new(),
            stats: None,
            checkpoint: None,
        }
    }

    fn sample() -> Vec<Message> {
        let mut asst = stored("assistant", "");
        asst.tool_calls = Some(r#"[{"id":"c1","type":"function"}]"#.into());
        let mut tool = stored("tool", "wynik");
        tool.tool_call_id = Some("c1".into());
        tool.tool_name = Some("read_file".into());
        vec![stored("system", "ignored"), stored("user", "hej"), asst, tool]
    }

    #[test]
    fn files_mentioned_with_at_in_a_project_become_attachments_once() {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::create_dir_all(tmp.path().join("src")).unwrap();
        std::fs::write(tmp.path().join("src/agent.rs"), "fn run() {}").unwrap();
        let dir = tmp.path().to_string_lossy().to_string();
        let files = mention_attachments(Some(&dir), "Sprawdź @src/agent.rs i @brak.rs", &[]).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "src/agent.rs");
        let again = mention_attachments(Some(&dir), "@src/agent.rs", &["src/agent.rs".to_string()]).unwrap();
        assert!(again.is_empty(), "already attached by hand");
        assert!(mention_attachments(None, "@src/agent.rs", &[]).unwrap().is_empty(), "no project, no files");
    }

    #[test]
    fn a_session_agent_mode_overrides_the_default_from_the_settings() {
        let mut s = AppSettings::default();
        s.agent_enabled = true;
        assert!(!with_session_mode(s.clone(), Some(false)).agent_enabled);
        assert!(with_session_mode(s.clone(), None).agent_enabled, "no choice in the session = the default");
        s.agent_enabled = false;
        assert!(with_session_mode(s, Some(true)).agent_enabled);
    }

    #[test]
    fn a_summary_replaces_the_messages_it_covers() {
        let msgs: Vec<Message> = ["user", "assistant", "user", "assistant"]
            .iter()
            .enumerate()
            .map(|(i, r)| Message { id: i as i64 + 1, ..stored(r, &format!("m{}", i + 1)) })
            .collect();
        let (rest, note) = apply_summary(msgs.clone(), None);
        assert_eq!((rest.len(), note.as_str()), (4, ""));

        let summary = crate::db::SessionSummary { upto: 2, text: "Ustalono X.".into(), created_at: 0 };
        let (rest, note) = apply_summary(msgs, Some(&summary));
        let ids: Vec<i64> = rest.iter().map(|m| m.id).collect();
        assert_eq!(ids, [3, 4]);
        assert!(note.contains("Ustalono X."));
    }

    #[test]
    fn plain_history_keeps_only_text_turns_without_tool_fields() {
        let h = history_for(&sample(), HistoryMode::Plain, &Files::new());
        let roles: Vec<_> = h.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(roles, ["user", "assistant"]);
        assert!(h.iter().all(|m| m.tool_calls.is_none() && m.name.is_none()));
    }

    #[test]
    fn agent_history_includes_tool_results_and_parsed_tool_calls() {
        let h = history_for(&sample(), HistoryMode::Agent, &Files::new());
        let roles: Vec<_> = h.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(roles, ["user", "assistant", "tool"]);
        assert_eq!(h[1].tool_calls.as_ref().unwrap()[0]["id"], "c1");
        assert_eq!(h[2].tool_call_id.as_deref(), Some("c1"));
        assert_eq!(h[2].name.as_deref(), Some("read_file"));
    }

    #[test]
    fn attached_files_reach_the_model_with_their_message() {
        use crate::attachments::{prepare, tests::PNG_1PX};
        let mut user = stored("user", "Porównaj");
        user.id = 7;
        let files = Files::from([(
            7,
            vec![prepare("foto.png", PNG_1PX).unwrap(), prepare("plan.md", "# Plan".as_bytes()).unwrap()],
        )]);
        for mode in [HistoryMode::Plain, HistoryMode::Agent] {
            let h = history_for(std::slice::from_ref(&user), mode, &files);
            assert_eq!(h[0].content.as_deref(), Some("Porównaj\n\n<file name=\"plan.md\">\n# Plan\n</file>"));
            assert_eq!(h[0].images.len(), 1);
            assert!(h[0].images[0].starts_with("data:image/png;base64,"));
        }
    }

    #[test]
    fn continuing_a_cut_off_reply_asks_for_the_rest_of_the_last_answer() {
        let mut answer = stored("assistant", "Pierwsza połowa odpo");
        answer.id = 2;
        let mut user = stored("user", "pytanie");
        user.id = 1;
        let h = continuation_history(&[user.clone(), answer.clone()], 2, &Files::new()).unwrap();
        let roles: Vec<_> = h.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(roles, ["user", "assistant", "user"]);
        assert_eq!(h[1].content.as_deref(), Some("Pierwsza połowa odpo"));
        assert_eq!(h[2].content, Some(continue_prompt()));

        assert!(
            continuation_history(&[user.clone(), answer.clone()], 1, &Files::new()).is_err(),
            "only an assistant reply"
        );
        let mut later = stored("user", "kolejne");
        later.id = 3;
        assert!(
            continuation_history(&[user.clone(), answer.clone(), later], 2, &Files::new()).is_err(),
            "only the last message"
        );
        let mut empty = stored("assistant", "");
        empty.id = 2;
        assert!(continuation_history(&[user, empty], 2, &Files::new()).is_err(), "nothing to continue");
    }

    #[test]
    fn agent_history_drops_unparseable_tool_calls() {
        let mut m = stored("assistant", "x");
        m.tool_calls = Some("not json".into());
        assert!(history_for(&[m], HistoryMode::Agent, &Files::new())[0].tool_calls.is_none());
    }

    #[test]
    fn system_prompt_is_prepended_only_when_set() {
        let history = vec![ChatMessage::user("hej")];
        let with = with_system_prompt("  Bądź zwięzły. ", history.clone());
        assert_eq!(with.len(), 2);
        assert_eq!(with[0].role, "system");
        assert_eq!(with[0].content.as_deref(), Some("Bądź zwięzły."));
        assert_eq!(with[1].role, "user");
        assert_eq!(with_system_prompt("   ", history).len(), 1);
    }

    #[test]
    fn max_tokens_zero_means_no_limit() {
        assert_eq!(max_tokens_limit(0), None);
        assert_eq!(max_tokens_limit(512), Some(512));
    }

    fn entry(message: ChatMessage, outcome: Option<ToolOutcome>, reasoning: &str) -> TranscriptEntry {
        TranscriptEntry {
            message,
            outcome,
            reasoning: reasoning.into(),
            reasoning_ms: None,
            stats: ReplyStats::default(),
        }
    }

    fn assistant(content: Option<&str>, tool_calls: Option<serde_json::Value>) -> ChatMessage {
        ChatMessage {
            role: "assistant".into(),
            content: content.map(str::to_string),
            name: None,
            tool_calls,
            tool_call_id: None,
            images: Vec::new(),
        }
    }

    fn tool(id: &str, out: &str) -> ChatMessage {
        ChatMessage {
            role: "tool".into(),
            content: Some(out.into()),
            name: Some("read_file".into()),
            tool_calls: None,
            tool_call_id: Some(id.into()),
            images: Vec::new(),
        }
    }

    #[test]
    fn transcript_rows_keep_the_whole_exchange_in_order() {
        let run = AgentRun {
            transcript: vec![
                entry(assistant(None, Some(serde_json::json!([{"id": "a"}, {"id": "b"}]))), None, "myślę"),
                entry(tool("a", "ok"), Some(ToolOutcome::ok("ok")), ""),
                entry(tool("b", "nie ma pliku"), Some(ToolOutcome::err("nie ma pliku")), ""),
                entry(assistant(Some("Gotowe"), None), None, ""),
            ],
            text: "Gotowe".into(),
            cancelled: false,
            error: None,
        };
        let rows = transcript_rows(&run);
        let roles: Vec<_> = rows.iter().map(|r| r.role.as_str()).collect();
        assert_eq!(roles, ["assistant", "tool", "tool", "assistant"]);
        assert_eq!(rows[0].tool_calls.as_deref(), Some(r#"[{"id":"a"},{"id":"b"}]"#));
        assert_eq!(rows[0].reasoning, "myślę");
        assert_eq!(rows[1].tool_call_id.as_deref(), Some("a"));
        assert_eq!(rows[1].tool_name.as_deref(), Some("read_file"));
        assert!(!rows[1].is_error);
        assert!(rows[2].is_error);
        assert_eq!(rows[3].content, "Gotowe");
        assert!(rows.iter().all(|r| !r.cancelled));
    }

    #[test]
    fn stopped_runs_drop_an_empty_turn_and_flag_a_partial_one() {
        let empty = AgentRun {
            transcript: vec![entry(assistant(Some(""), None), None, "")],
            text: String::new(),
            cancelled: true,
            error: None,
        };
        assert!(transcript_rows(&empty).is_empty());

        let partial = AgentRun {
            transcript: vec![entry(assistant(Some("Zaczynam"), None), None, "")],
            text: "Zaczynam".into(),
            cancelled: true,
            error: None,
        };
        let rows = transcript_rows(&partial);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].cancelled);
    }

    #[test]
    fn a_run_ended_by_an_error_keeps_its_work_and_flags_only_broken_text() {
        let asked = || entry(assistant(None, Some(serde_json::json!([{"id": "a"}]))), None, "");
        let mut run = AgentRun {
            transcript: vec![asked(), entry(tool("a", "ok"), Some(ToolOutcome::ok("ok")), "")],
            text: String::new(),
            cancelled: false,
            error: Some("serwer padł".into()),
        };
        let rows = transcript_rows(&run);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| !r.cancelled), "a finished tool call is not a broken reply");

        run.transcript.push(entry(assistant(Some("Teraz zmie"), None), None, ""));
        assert!(transcript_rows(&run)[2].cancelled);
    }
}
