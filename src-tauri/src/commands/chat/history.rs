//! The conversation as the model gets it: stored messages → request history, and back to rows.

use super::*;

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
/// Questions in a row (a reply interrupted before its first word) go as one message: the chat
/// templates of some models accept only alternating turns.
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
                            text.push_str(&match f.excerpted {
                                true => long_block(&f.name, f.text.chars().count()),
                                false => text_block(&f.name, &f.text, f.truncated),
                            });
                        }
                    }
                }
                msg.content = Some(text);
            }
            if let Some(context) = &m.context {
                msg.content = Some(format!("{}\n\n{context}", msg.content.unwrap_or_default()));
            }
            msg
        })
        .fold(Vec::new(), |mut out: Vec<ChatMessage>, msg| {
            match out.last_mut().filter(|last| last.role == "user" && msg.role == "user") {
                Some(last) => {
                    let texts = [last.content.take(), msg.content].into_iter().flatten().filter(|t| !t.is_empty());
                    last.content = Some(texts.collect::<Vec<_>>().join("\n\n"));
                    last.images.extend(msg.images);
                }
                None => out.push(msg),
            }
            out
        })
}

/// Messages the model still gets after compaction (those after the summary) and the
/// summary note for the system prompt (empty without a summary).
pub fn apply_summary(stored: Vec<Message>, summary: Option<&crate::db::SessionSummary>) -> (Vec<Message>, String) {
    match summary {
        Some(s) => (stored.into_iter().filter(|m| m.id > s.upto).collect(), crate::compact::summary_note(&s.text)),
        None => (stored, String::new()),
    }
}

pub(super) fn with_note(prompt: String, note: &str) -> String {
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
        reasoning: None,
    });
    out.extend(history);
    out
}

pub use crate::journal::PersistRow;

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
        .filter_map(|(i, e)| {
            let mut row = persist_row(e)?;
            row.cancelled = i == last && partial(&e.message.role);
            Some(row)
        })
        .collect()
}

/// One step of a run as it is stored; `None` = an assistant turn with nothing in it.
pub fn persist_row(e: &crate::agent::TranscriptEntry) -> Option<PersistRow> {
    let m = &e.message;
    let empty = m.role == "assistant"
        && !m.content.as_deref().is_some_and(|c| !c.is_empty())
        && m.tool_calls.is_none()
        && e.reasoning.is_empty();
    (!empty).then(|| PersistRow {
        role: m.role.clone(),
        content: m.content.clone().unwrap_or_default(),
        tool_calls: m.tool_calls.as_ref().map(|v| serde_json::to_string(v).unwrap_or_default()),
        tool_call_id: m.tool_call_id.clone(),
        tool_name: m.name.clone(),
        is_error: e.outcome.as_ref().is_some_and(|o| !o.ok),
        reasoning: e.reasoning.clone(),
        reasoning_ms: e.reasoning_ms,
        cancelled: false,
        stats: e.stats,
    })
}

/// Leaves out the oldest turns when the conversation would not fit in the model's context
/// (only when the context length is known) and tells the user in the chat.
pub(super) async fn fit_to_context(
    app: &AppHandle,
    settings: &AppSettings,
    model: &str,
    session_id: &str,
    history: Vec<ChatMessage>,
) -> Vec<ChatMessage> {
    let Some(context) = crate::commands::settings::context_with(app, settings, model).await else {
        return history;
    };
    let budget = crate::context::history_budget(context, settings.max_tokens);
    let fit = crate::context::plan(history, budget);
    let notice = |message: String| {
        let _ = app.emit(events::AGENT_NOTICE, AgentNoticePayload { session_id: session_id.to_string(), message });
    };
    if fit.over > 0 {
        // The question alone does not fit: say what it costs and what can be done. It is still
        // sent (the estimate is rough and the server may manage), but never without a word.
        let p = fit.parts;
        notice(tr!(
            "chat.context-over",
            context,
            over = fit.over,
            system = p.system,
            images = p.images,
            history = p.history,
            reserve = context as usize - budget
        ));
    } else if fit.dropped > 0 {
        notice(tr!("chat.context-dropped", context, dropped = fit.dropped));
    }
    fit.history
}

/// Stores the user's turn and returns the session's history for the model. Stop while the
/// model's context is asked for still stores the question (it stays in the chat); the caller
/// then sees the token stopped and sends nothing.
/// The settings a chat's requests use: the active ones on the connection of the chat's profile.
pub(crate) fn chat_settings(st: &AppState, session_id: &str) -> AppSettings {
    st.settings.get().on_profile(st.db.session_profile(session_id).as_deref())
}

pub(super) async fn record_user_turn(
    app: &AppHandle,
    req: &ChatRequest,
    mode: HistoryMode,
    cancel: &crate::cancel::CancelToken,
) -> Result<(AppSettings, Vec<ChatMessage>), String> {
    let st = app.state::<AppState>();
    // The first question on a saved connection ties the chat to that profile: later questions go
    // to its server even when another profile is active.
    if let Some(profile) = st.settings.get().active_profile() {
        let _ = st.db.claim_profile(&req.session_id, &profile.id);
    }
    let settings = chat_settings(&st, &req.session_id);
    let context =
        cancel.unless_stopped(crate::commands::settings::context_with(app, &settings, &req.model)).await.flatten();
    for name in crate::commands::knowledge::refresh_stale(app, &req.session_id) {
        super::compaction::notice(app, &req.session_id, tr!("knowledge.still-reading", name));
    }
    // Reading files and indexing a long one take a while.
    let (app, req) = (app.clone(), req.clone());
    crate::commands::in_background(move || store_user_turn(&app, &req, mode, context)).await?
}

fn store_user_turn(
    app: &AppHandle,
    req: &ChatRequest,
    mode: HistoryMode,
    context: Option<u32>,
) -> Result<(AppSettings, Vec<ChatMessage>), String> {
    let st = app.state::<AppState>();
    let regenerate = req.regenerate == Some(true);
    // Read every file first: a bad one fails the send before anything is stored.
    let mut files = req.attachments.iter().flatten().map(prepare_input).collect::<Result<Vec<_>, _>>()?;
    if !regenerate {
        // "@path" in a project session attaches that file.
        let names: Vec<String> = files.iter().map(|f| f.name.clone()).collect();
        let dirs = st.db.folders(&req.session_id);
        files.extend(mention_attachments(&dirs, &req.message, &names)?);
    }
    if !regenerate {
        if !files.is_empty() {
            crate::knowledge::mark_long(&mut files, st.db.inlined_chars(&req.session_id), context);
        }
        // The question and its files in one step: never a question that lost its files.
        st.db.add_question(&req.session_id, &req.message, &files).map_err(|e| e.0)?;
    }
    let stored = st.db.messages_of(&req.session_id).map_err(|e| e.0)?;
    let question = stored.last().filter(|m| m.role == "user").ok_or(tr!("chat.nothing-to-retry"))?;
    // Parts of long documents and knowledge bases; chosen again for an edited or repeated question.
    if let Err(e) = st.db.add_context(&req.session_id, question.id, &question.content, context) {
        log::warn!("document search failed: {e}");
    }
    if req.remembers_model() {
        // The session remembers its model (opening it later switches to that model).
        let _ = st.db.set_session_model(&req.session_id, req.model.trim());
    }
    session_history(app, &req.session_id, &req.model, mode)
}

/// Files written as `@path` in a message of a project session, read as attachments (skipping
/// names already attached by hand). Only files inside the session's folders count.
pub(super) fn mention_attachments(
    dirs: &[String],
    text: &str,
    attached: &[String],
) -> Result<Vec<crate::attachments::Prepared>, String> {
    crate::project::mentioned_files(dirs, text)
        .into_iter()
        .filter(|(rel, _)| !attached.contains(rel))
        .map(|(rel, full)| {
            let bytes = std::fs::read(&full).map_err(|e| tr!("chat.mention-unreadable", rel, e))?;
            crate::attachments::prepare(&rel, &bytes).map_err(|e| format!("@{rel}: {e}"))
        })
        .collect()
}

/// The session's conversation for the model: system prompt (with the summary of a
/// compacted older part), then the stored messages after that summary.
pub(super) fn session_history(
    app: &AppHandle,
    session_id: &str,
    model: &str,
    mode: HistoryMode,
) -> Result<(AppSettings, Vec<ChatMessage>), String> {
    let st = app.state::<AppState>();
    let stored = st.db.messages_of(session_id).map_err(|e| e.0)?;
    let summary = st.db.summary_of(session_id).map_err(|e| e.0)?;
    let (stored, summary_note) = apply_summary(stored, summary.as_ref());
    let attached = st.db.attachment_contents(session_id, summary.as_ref().map_or(0, |s| s.upto)).map_err(|e| e.0)?;
    let assistant = st.db.session_assistant(session_id);
    let settings =
        with_session_mode(chat_settings(&st, session_id), st.db.session_agent(session_id), assistant.as_deref());
    let dirs = st.db.folders(session_id);
    let prompt = crate::project::system_prompt(base_prompt(&settings, assistant.as_deref()), &dirs);
    let refused = st.client.declined(&settings.api_base, model, crate::client::Optional::Tools)
        || settings.checked(model, crate::probe::Part::Tools) == Some(false);
    let tools = sends_tools(&settings, matches!(mode, HistoryMode::Agent), refused);
    let today = crate::tools::format_local_date(&chrono::Local::now());
    let off = st.db.session_tools_off(session_id);
    let on = |group: &str| !off.iter().any(|g| g == group);
    let memory = if on("memory") { memory_note(&st, &settings) } else { String::new() };
    let (mcp_on, mcp_off) = crate::mcp::split_by_choice(&settings.mcp_servers, &st.db.session_mcp_off(session_id));
    let mut mcp = mcp_on.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ");
    if !mcp_off.is_empty() {
        let chosen = if mcp.is_empty() { tr!("env.mcp-none") } else { mcp };
        mcp = format!("{chosen}. {}", tr!("env.mcp-off", servers = mcp_off.join(", ")));
    }
    let env = Environment {
        model,
        today: &today,
        agent: tools && settings.agent_enabled,
        web: tools && settings.web_search,
        remember: tools && settings.memory_enabled && on("memory"),
        memory: &memory,
        mcp: &mcp,
        project_dir: dirs.first().map(String::as_str),
        read_only: tools && st.db.session_read_only(session_id),
        computer: tools && settings.computer_use && on("computer") && !st.db.is_subtask(session_id),
        autonomous: tools && st.db.session_autonomous(session_id),
        in_project: tools && st.db.session_in_project(session_id),
        subtask: st.db.is_subtask(session_id),
        lean: st.db.session_lean_tools(session_id),
        off: &off,
    };
    let prompt = with_note(prompt, &kit_note(&st, &env));
    let prompt = with_note(full_system_prompt(prompt, &env), &summary_note);
    let history = with_system_prompt(&prompt, history_for(&stored, mode, &attached));
    Ok((settings, history))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::TranscriptEntry;
    use crate::tools::ToolOutcome;

    /// A document too long to send whole is only announced; its matching parts come with each message.
    #[test]
    fn long_documents_go_as_fragments_stored_with_the_message() {
        let mut long = crate::attachments::prepare("umowa.txt", "treść całej umowy".as_bytes()).unwrap();
        long.excerpted = true;
        let files: Files = [(1, vec![long])].into();
        let m = Message { id: 1, context: Some("<fragment>§ 7</fragment>".into()), ..stored("user", "Co w § 7?") };
        let history = history_for(&[m], HistoryMode::Plain, &files);
        let text = history[0].content.as_deref().unwrap();
        assert!(text.starts_with("Co w § 7?") && text.ends_with("<fragment>§ 7</fragment>"), "{text}");
        assert!(text.contains("<file name=\"umowa.txt\">") && !text.contains("treść całej umowy"), "{text}");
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
            context: None,
            context_files: Vec::new(),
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
        let files = mention_attachments(std::slice::from_ref(&dir), "Sprawdź @src/agent.rs i @brak.rs", &[]).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "src/agent.rs");
        let again =
            mention_attachments(std::slice::from_ref(&dir), "@src/agent.rs", &["src/agent.rs".to_string()]).unwrap();
        assert!(again.is_empty(), "already attached by hand");
        assert!(mention_attachments(&[], "@src/agent.rs", &[]).unwrap().is_empty(), "no project, no files");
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

    /// A reply interrupted before its first word leaves two questions in a row, and the chat
    /// templates of some models refuse that.
    #[test]
    fn questions_in_a_row_go_as_one_message() {
        let image = crate::attachments::prepare("a.png", crate::attachments::tests::PNG_1PX).unwrap();
        let files: Files = [(2, vec![image])].into();
        let msgs = [
            Message { id: 1, ..stored("user", "Opisz projekt") },
            Message { id: 2, ..stored("user", "Albo nie, opisz zdjęcie") },
            Message { id: 3, ..stored("assistant", "Na zdjęciu…") },
            Message { id: 4, ..stored("user", "Dzięki") },
        ];
        for mode in [HistoryMode::Plain, HistoryMode::Agent] {
            let h = history_for(&msgs, mode, &files);
            assert_eq!(h.iter().map(|m| m.role.as_str()).collect::<Vec<_>>(), ["user", "assistant", "user"]);
            assert_eq!(h[0].content.as_deref(), Some("Opisz projekt\n\nAlbo nie, opisz zdjęcie"));
            assert_eq!(h[0].images.len(), 1);
        }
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

    fn entry(message: ChatMessage, outcome: Option<ToolOutcome>, reasoning: &str) -> TranscriptEntry {
        TranscriptEntry {
            message,
            outcome,
            reasoning: reasoning.into(),
            reasoning_ms: None,
            stats: crate::stream::ReplyStats::default(),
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
            reasoning: None,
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
            reasoning: None,
        }
    }

    #[test]
    fn transcript_rows_keep_the_whole_exchange_in_order() {
        let run = AgentRun {
            gave_up: false,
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
            gave_up: false,
            transcript: vec![entry(assistant(Some(""), None), None, "")],
            text: String::new(),
            cancelled: true,
            error: None,
        };
        assert!(transcript_rows(&empty).is_empty());

        let partial = AgentRun {
            gave_up: false,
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
            gave_up: false,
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
