//! Compaction in the chat: the older part of a conversation replaced by its summary.

use super::*;

/// Summarizes the session's older messages (whole turns; the newest ones that fit in
/// `keep_tokens` stay) and saves the summary. `Ok(None)` = nothing old enough to summarize.
pub(super) async fn compact(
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
