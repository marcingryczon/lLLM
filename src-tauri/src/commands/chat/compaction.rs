//! Compaction in the chat: the older part of a conversation replaced by its summary.

use super::*;

/// Summarizes the session's older messages (whole turns; the newest ones that fit in
/// `keep_tokens` stay) and saves the summary. The part goes in batches that each fit in
/// `context` (a smaller model after a long conversation), every batch with the summary so far;
/// it is saved only after the last one, so a failure keeps the earlier summary and the history
/// as they were. `Ok(None)` = nothing old enough to summarize.
#[allow(clippy::too_many_arguments, reason = "the glue of one compaction: connection, chat, room, stop")]
pub(super) async fn compact(
    app: &AppHandle,
    settings: &AppSettings,
    model: &str,
    session_id: &str,
    mode: HistoryMode,
    keep_tokens: usize,
    context: u32,
    cancel: &CancelToken,
) -> Result<Option<crate::db::SessionSummary>, String> {
    let st = app.state::<AppState>();
    let stored = st.db.messages_of(session_id).map_err(|e| e.0)?;
    let previous = st.db.summary_of(session_id).map_err(|e| e.0)?;
    let (stored, _) = apply_summary(stored, previous.as_ref());
    let files = st.db.attachment_contents(session_id, previous.as_ref().map_or(0, |s| s.upto)).map_err(|e| e.0)?;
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
    let room = crate::compact::SummaryRoom::of(context);
    let batches = crate::compact::batches(&part, room.batch);
    let mut summary = previous.map(|p| p.text);
    for (n, batch) in batches.iter().enumerate() {
        if batches.len() > 1 {
            notice(app, session_id, tr!("chat.compacting-part", part = n + 1, of = batches.len()));
        }
        let text =
            summarize(app, settings, model, session_id, &part[batch.clone()], summary.as_deref(), room, cancel).await?;
        summary = Some(text);
    }
    let text = summary.unwrap_or_default();
    log::info!("compacting {session_id}: summarized messages up to #{upto} in {} part(s)", batches.len());
    st.db.set_summary(session_id, &text, upto).map(Some).map_err(|e| e.0)
}

/// One summary request: `part` with the summary so far; returns the new summary.
#[allow(clippy::too_many_arguments, reason = "the glue of one request: connection, chat, text, room, stop")]
async fn summarize(
    app: &AppHandle,
    settings: &AppSettings,
    model: &str,
    session_id: &str,
    part: &[ChatMessage],
    previous: Option<&str>,
    room: crate::compact::SummaryRoom,
    cancel: &CancelToken,
) -> Result<String, String> {
    let st = app.state::<AppState>();
    let mut request = ChatCompletionRequest::build(
        crate::client::Purpose::Summary,
        settings,
        model,
        crate::compact::summary_prompt(previous, part),
    );
    request.max_tokens = Some(room.reply as u32);
    let client = st.client.clone();
    let log_id = st.requests.start(session_id, "summary", None, &settings.api_base, &request, crate::inspect::now_ms());
    let res = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            st.requests.finish(log_id, crate::inspect::Outcome::cancelled());
            return Err(tr!("chat.stopped"));
        }
        res = client.start_chat_stream(settings, request) => res.map_err(|e| {
            st.requests.finish(log_id, crate::inspect::Outcome::failed(&e));
            e.to_string()
        })?,
    };
    let status = Some(res.status().as_u16());
    let streamed = consume_stream_since(res.bytes_stream(), cancel, std::time::Instant::now(), |_| {}).await;
    st.requests.finish(log_id, crate::inspect::Outcome::from_result(&streamed, status));
    let reply = match streamed? {
        StreamOutcome::Completed(r) => r,
        StreamOutcome::Cancelled(_) => return Err(tr!("chat.stopped")),
        StreamOutcome::Broken(_, why) => return Err(why),
    };
    let text = reply.content.trim();
    if text.is_empty() {
        return Err(tr!("chat.empty-summary"));
    }
    Ok(text.to_string())
}

pub(super) fn notice(app: &AppHandle, session_id: &str, message: String) {
    let _ = app.emit(events::AGENT_NOTICE, AgentNoticePayload { session_id: session_id.to_string(), message });
}

/// Before a request: near the context limit, the older part is summarized and the history
/// rebuilt. A failed summary leaves the history as it was (`fit_to_context` then drops the
/// oldest turns). `None` = the user stopped the reply meanwhile.
pub(super) async fn compact_if_needed(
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
    // Stop while the model's context is asked for ends the reply (`None` = stopped).
    let Some(context) = cancel.unless_stopped(crate::commands::settings::context_with(app, settings, model)).await?
    else {
        return Some(history);
    };
    let budget = crate::context::history_budget(context, settings.max_tokens);
    let total: usize = history.iter().map(crate::context::estimate_tokens).sum();
    if !crate::compact::needs_compaction(total, budget) {
        return Some(history);
    }
    notice(app, session_id, tr!("chat.compacting"));
    let keep = budget * crate::compact::KEEP_PERCENT / 100;
    match compact(app, settings, model, session_id, mode, keep, context, cancel).await {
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
    let settings = super::history::chat_settings(&app.state::<AppState>(), &session_id);
    let context = match crate::commands::settings::context_with(&app, &settings, &model).await {
        Some(c) => c,
        None if settings.context_length > 0 => settings.context_length,
        None => 32_768,
    };
    let keep = crate::context::history_budget(context, settings.max_tokens) * crate::compact::KEEP_PERCENT / 100;
    let token = app.state::<AppState>().cancels.begin(&session_id);
    let result = compact(&app, &settings, &model, &session_id, HistoryMode::Agent, keep, context, &token).await;
    token.finish();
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
