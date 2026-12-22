//! The agent tool loop: `chat_agent`, subtasks, approvals, steering.

use super::*;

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
    // Registered before the question is prepared (see `chat_stream`).
    let token = app.state::<AppState>().cancels.begin(&req.session_id);
    let (settings, history) = record_user_turn(&app, &req, HistoryMode::Agent, &token).await?;
    let session_id = req.session_id.clone();
    match agent_answer(&app, &req, &settings, history, None, token).await {
        Ok(run) => {
            if !run.cancelled {
                maybe_name_session(&app, &settings, &session_id, &req.model);
            }
            emit_done(&app, session_id, Reply { content: run.text, ..Default::default() }, run.cancelled);
        }
        Err(message) => emit_error(&app, session_id, message),
    }
    Ok(())
}

/// The question stored and answered without announcing the end (a scheduled task does it itself).
pub(super) async fn answer_as_agent(
    app: &AppHandle,
    req: &ChatRequest,
    link: Option<SubtaskLink>,
) -> Result<AgentRun, String> {
    let token = app.state::<AppState>().cancels.begin(&req.session_id);
    let (settings, history) = record_user_turn(app, req, HistoryMode::Agent, &token).await?;
    agent_answer(app, req, &settings, history, link, token).await
}

/// Answers the stored question as the agent; a run that broke is an error (its steps are stored).
async fn agent_answer(
    app: &AppHandle,
    req: &ChatRequest,
    settings: &AppSettings,
    history: Vec<ChatMessage>,
    subtask: Option<SubtaskLink>,
    token: crate::cancel::Running,
) -> Result<AgentRun, String> {
    let session_id = req.session_id.clone();
    let Some(history) =
        compact_if_needed(app, settings, &req.model, &session_id, HistoryMode::Agent, history, &token).await
    else {
        token.finish();
        return Ok(AgentRun { cancelled: true, ..Default::default() });
    };
    let fitted = token.unless_stopped(fit_to_context(app, settings, &req.model, &req.session_id, history)).await;
    let Some(history) = fitted else {
        token.finish();
        return Ok(AgentRun { cancelled: true, ..Default::default() });
    };
    let job = AgentJob {
        session_id: session_id.clone(),
        model: req.model.clone(),
        max_steps: step_limit(settings.max_agent_steps),
        // Subtasks only in agent mode (they read files of the project).
        delegate: settings.agent_enabled,
        subtask,
    };
    let run = run_session_agent(app.clone(), settings.clone(), history, token.clone(), job).await;
    // Unregistered also when the run failed before it started (an early error above).
    token.finish();
    let run = run?;
    match run.error {
        Some(message) => Err(message),
        None => Ok(run),
    }
}

/// A session B working for the `delegate_task` call `call_id` of session A (`parent_id`).
#[derive(Clone)]
pub(super) struct SubtaskLink {
    pub(super) parent_id: String,
    pub(super) call_id: String,
    pub(super) title: String,
}

impl SubtaskLink {
    pub(super) fn emit(&self, app: &AppHandle, child_id: &str, status: &str, step: u32, tool: Option<&str>) {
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
pub(super) struct AgentJob {
    pub(super) session_id: String,
    pub(super) model: String,
    pub(super) max_steps: u32,
    /// Offer `delegate_task` (never inside a subtask: depth 1).
    pub(super) delegate: bool,
    pub(super) subtask: Option<SubtaskLink>,
}

/// Runs the agent for `job.session_id` (tools, approvals, steering, events) and stores the
/// transcript; the caller announces the end (`chat/done`). Shared by a chat and its subtasks.
/// Boxed with a named type: a subtask runs this again from inside a tool call (async recursion).
pub(super) fn run_session_agent(
    app: AppHandle,
    settings: AppSettings,
    history: Vec<ChatMessage>,
    token: CancelToken,
    job: AgentJob,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<AgentRun, String>> + Send>> {
    Box::pin(async move { agent_job(&app, &settings, &history, &token, job).await })
}

/// Sends a tool card and keeps it for a pane that comes back to the session mid-run.
pub(super) fn emit_tool(app: &AppHandle, card: crate::ipc::AgentToolPayload) {
    app.state::<AppState>().live.record(&card);
    let _ = app.emit(events::AGENT_TOOL, card);
}

/// `search_documents` over the session's long attachments and knowledge bases.
fn documents_search(app: &AppHandle, session_id: &str) -> crate::mcp_client::DocumentSearch {
    let (app, session_id) = (app.clone(), session_id.to_string());
    std::sync::Arc::new(move |query: &str| {
        app.state::<AppState>().db.search_documents(&session_id, query).map_err(|e| e.0)
    })
}

/// What the `mcp_admin` tools need: the saved servers, saving them, connecting to them.
pub(super) fn mcp_admin(app: &AppHandle) -> crate::mcp_client::McpAdmin {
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

pub(super) async fn agent_job(
    app: &AppHandle,
    settings: &AppSettings,
    history: &[ChatMessage],
    token: &CancelToken,
    job: AgentJob,
) -> Result<AgentRun, String> {
    let AgentJob { session_id, model, max_steps, delegate, subtask } = job;

    // MCP servers start on first use and stay up between messages.
    // With only internet access on (agent mode off) there are no local or MCP tools.
    // "Mniej narzędzi": the core tools only, so the servers are not even started.
    let lean = app.state::<AppState>().db.session_lean_tools(&session_id);
    // A chat may switch servers off (`sessions.mcp_off`): they are not started and not offered, so
    // the tool list stays what the chat chose.
    let off = app.state::<AppState>().db.session_mcp_off(&session_id);
    // The same for groups of built-in tools (`sessions.tools_off`).
    let tools_off = app.state::<AppState>().db.session_tools_off(&session_id);
    let delegate = delegate && !lean && !tools_off.iter().any(|g| g == "delegate");
    let servers = if settings.agent_enabled && !lean {
        crate::mcp::split_by_choice(&settings.mcp_servers, &off).0
    } else {
        Vec::new()
    };
    let Some((routes, problems)) = token.unless_stopped(app.state::<AppState>().mcp.tools(&servers)).await else {
        return Ok(AgentRun { cancelled: true, ..Default::default() });
    };
    for message in problems {
        log::warn!("MCP: {message}");
        let _ = app.emit(
            events::AGENT_NOTICE,
            AgentNoticePayload { session_id: session_id.clone(), message: format!("MCP — {message}") },
        );
    }
    let dirs = app.state::<AppState>().db.folders(&session_id);
    // Files this reply changes are backed up first ("Cofnij zmiany plików" under the reply).
    let checkpoint_id = uuid::Uuid::new_v4().to_string();
    let backup: crate::mcp_client::Backup = {
        let (app, session_id, checkpoint_id) = (app.clone(), session_id.clone(), checkpoint_id.clone());
        std::sync::Arc::new(move |path: &std::path::Path, moment: crate::mcp_client::FileMoment| {
            let db = &app.state::<AppState>().db;
            match moment {
                crate::mcp_client::FileMoment::Before => db.backup_file(&session_id, &checkpoint_id, path),
                crate::mcp_client::FileMoment::After => db.record_after(&checkpoint_id, path),
            }
        })
    };
    // Computer control: off by default, agent mode only, never in a subtask. The controlled window
    // lives as long as this reply; the approval gate reads it to name the program.
    let desktop = (settings.computer_use && settings.agent_enabled && subtask.is_none())
        .then(|| crate::desktop::DesktopTools::system(&settings.computer_blocked_apps));
    // Tools on demand are for a local model short of room for the full descriptions.
    let on_demand_context =
        if settings.mcp_on_demand && !routes.is_empty() && crate::mcp_demand::local_server(&settings.api_base) {
            crate::commands::settings::context_with(app, settings, &model).await
        } else {
            None
        };
    let local = AgentTools::new(routes)
        .with_cancel(token.clone())
        .with_project(dirs.clone())
        .with_backup(backup)
        .with_web(settings.web_search.then(|| settings.searxng_url.clone()))
        .with_local(settings.agent_enabled)
        .with_read_only(app.state::<AppState>().db.session_read_only(&session_id))
        .with_lean(lean)
        .with_off(tools_off)
        .with_on_demand(on_demand_context, crate::mcp_demand::asked_before(history))
        .with_memory(settings.memory_enabled.then(|| app.state::<AppState>().memory.clone()))
        .with_processes(Some((app.state::<AppState>().processes.clone(), session_id.clone())))
        // The agent manages MCP servers itself (not from inside a subtask).
        .with_mcp_admin((settings.agent_enabled && subtask.is_none()).then(|| mcp_admin(app)))
        .with_desktop(desktop.clone())
        .with_documents(
            app.state::<AppState>().db.has_documents(&session_id).then(|| documents_search(app, &session_id)),
        )
        // The project's check after the agent's edits (folders panel → "Sprawdzanie po zmianach").
        .with_check(dirs.first().and_then(|dir| {
            let (command, enabled) = app.state::<AppState>().db.project_check(dir)?;
            crate::check::Check::new(&command, dir).filter(|_| enabled && settings.agent_enabled)
        }));
    let reading = local.reading();
    let delegate_fn: Option<crate::delegate::DelegateFn> = delegate.then(|| {
        let (app, parent_id, parent_token, model) = (app.clone(), session_id.clone(), token.clone(), model.clone());
        let parent_settings = settings.clone();
        let f: crate::delegate::DelegateFn = std::sync::Arc::new(move |call: ToolCall, args: serde_json::Value| {
            let (app, parent_id, parent_token, model) =
                (app.clone(), parent_id.clone(), parent_token.clone(), model.clone());
            let parent = Parent { id: parent_id, token: parent_token, settings: parent_settings.clone() };
            Box::pin(async move { run_subtask(app, parent, model, call, args).await })
        });
        f
    });
    let tools = crate::delegate::Delegating::new(local, delegate_fn);

    let steps = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let turn = |messages: Vec<ChatMessage>, specs: Vec<ToolSpec>| {
        let (app, token, settings, session_id) = (app.clone(), token.clone(), settings.clone(), session_id.clone());
        let step = steps.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        let request = ChatCompletionRequest {
            tools: (!specs.is_empty()).then_some(specs),
            // Memory notes alone (agent and internet off): a text-only server still answers.
            optional_tools: !settings.agent_enabled && !settings.web_search,
            ..ChatCompletionRequest::build(Purpose::Answer, &settings, &model, messages)
        };
        async move { run_stream(&app, &session_id, &settings, request, &token, RequestKind("agent", Some(step))).await }
    };
    // Text from the internet or an untrusted MCP server was let in during this reply.
    let outside = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let approve = |step: u32, call: ToolCall| {
        let (app, token, session_id, subtask) = (app.clone(), token.clone(), session_id.clone(), subtask.clone());
        let (outside, reading) = (outside.clone(), reading.clone());
        let mut allowed_dirs = settings.allowed_dirs.clone();
        allowed_dirs.extend(dirs.iter().cloned());
        let rules = settings.tool_rules.clone();
        let project_dirs = dirs.clone();
        // Decide on the arguments as they will run.
        let call = super::gate::prepared_call(call, desktop.as_ref(), &dirs);
        async move {
            let st = app.state::<AppState>();
            // Read per call: the chat's mode and the saved servers may change during the reply.
            let servers = st.settings.get().mcp_servers;
            let reading = crate::sync::LockExt::lock_ok(&*reading).clone();
            let input = super::gate::GateInput {
                session_id: &session_id,
                read_only: st.db.session_read_only(&session_id),
                reading: &reading,
                autonomous: st.db.session_autonomous(&session_id),
                in_project: st.db.session_in_project(&session_id),
                project_dirs: &project_dirs,
                read_outside: outside.load(std::sync::atomic::Ordering::Relaxed),
                allowed_dirs: &allowed_dirs,
                rules: &rules,
                servers: &servers,
                approvals: &st.approvals,
            };
            let reads_outside = super::gate::reads_outside(&call.name, &servers);
            let let_in = || {
                outside.store(
                    reads_outside || outside.load(std::sync::atomic::Ordering::Relaxed),
                    std::sync::atomic::Ordering::Relaxed,
                )
            };
            let reason = match super::gate::before_asking(&call, &input) {
                super::gate::Gate::Allow => {
                    let_in();
                    return Approval::Allow;
                }
                super::gate::Gate::Blocked(why) => return Approval::Blocked(why),
                super::gate::Gate::Ask(reason) => reason,
            };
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
            let (approval, rule) = super::gate::after_answer(decision, &call, &st.approvals, &session_id);
            if let Some(rule) = rule {
                // Saved for every session (Ustawienia → Uprawnienia).
                let _ = st.settings.update(|s| {
                    if !s.tool_rules.contains(&rule) {
                        s.tool_rules.push(rule.clone());
                    }
                });
            }
            if approval == Approval::Allow {
                let_in();
            }
            approval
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
            AgentEvent::Recorded { from, entries } => {
                // Written down at once: a reply cut by closing the app comes back at the next start.
                let db = &app.state::<AppState>().db;
                for (i, entry) in entries.iter().enumerate() {
                    let row = super::persist_row(entry);
                    if let Err(e) = db.journal_put(&session_id, &checkpoint_id, &model, from + i, row.as_ref()) {
                        log::warn!("agent journal of {session_id}: {}", e.0);
                    }
                }
                return;
            }
        };
        emit_tool(app, payload);
    };
    let steer = || app.state::<AppState>().steering.take(&session_id);
    let Some(context) = token.unless_stopped(crate::commands::settings::context_with(app, settings, &model)).await
    else {
        return Ok(AgentRun { cancelled: true, ..Default::default() });
    };
    let limits = crate::agent::Limits {
        steps: max_steps,
        context: context.map(|c| crate::context::run_budget(c, settings.max_tokens)),
        keep_reasoning: crate::model_family::family(&model).is_some_and(|f| f.keeps_reasoning()),
    };

    app.state::<AppState>().steering.begin(&session_id);
    app.state::<AppState>().live.begin(&session_id);
    let run = run_agent(history, &tools, limits, turn, approve, steer, on_event).await;
    // Not taken in time: the UI still holds those messages and sends them next.
    app.state::<AppState>().steering.end(&session_id);
    app.state::<AppState>().live.end(&session_id);

    super::gate::store_run(&app.state::<AppState>().db, &session_id, &model, &run, &checkpoint_id)?;
    Ok(run)
}

/// `delegate_task` of session A: creates session B for the task, runs its agent (A waits; Stop in A
/// stops B too) and returns B's answer as the tool result. B's work stays in B.
/// The reply that started a subtask: its session, its Stop and the settings it runs with.
pub(super) struct Parent {
    id: String,
    token: CancelToken,
    settings: AppSettings,
}

pub(super) async fn run_subtask(
    app: AppHandle,
    parent: Parent,
    model: String,
    call: ToolCall,
    args: serde_json::Value,
) -> crate::tools::ToolOutcome {
    let Parent { id: parent_id, token: parent_token, settings: parent_settings } = parent;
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
        let settings = crate::commands::settings::keep_connection(settings, &parent_settings);
        let fitted = token.unless_stopped(fit_to_context(&app, &settings, &model, &child.id, history)).await;
        let Some(history) = fitted else {
            return Ok(crate::agent::AgentRun { cancelled: true, ..Default::default() });
        };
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
    token.cancel(); // ends the watcher
    let _ = watcher.await;
    token.finish();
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
pub(super) fn maybe_name_session(app: &AppHandle, settings: &AppSettings, session_id: &str, model: &str) {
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
    let request = ChatCompletionRequest::build(
        Purpose::Title,
        settings,
        model,
        crate::title::title_prompt(&question_text, &answer.content),
    );
    let (app, settings, session_id) = (app.clone(), settings.clone(), session_id.to_string());
    tauri::async_runtime::spawn(async move {
        let st = app.state::<AppState>();
        let client = st.client.clone();
        let log_id =
            st.requests.start(&session_id, "title", None, &settings.api_base, &request, crate::inspect::now_ms());
        let reply = match client.start_chat_stream(&settings, request).await {
            Ok(res) => {
                let status = Some(res.status().as_u16());
                let read =
                    consume_stream_since(res.bytes_stream(), &CancelToken::new(), std::time::Instant::now(), |_| {})
                        .await;
                // Also a body that was not a stream: the entry never stays "waiting".
                st.requests.finish(log_id, crate::inspect::Outcome::from_result(&read, status));
                read
            }
            Err(e) => {
                st.requests.finish(log_id, crate::inspect::Outcome::failed(&e));
                Err(e.to_string())
            }
        };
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
pub(super) fn tool_payload(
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
