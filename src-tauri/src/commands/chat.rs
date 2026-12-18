//! Chat commands: plain streaming (`chat_stream`) and the agent tool loop (`chat_agent`).
//! Results reach the UI as events (`ipc::events`), not as command return values.

use crate::agent::{run_agent, step_limit, AgentEvent, AgentRun, Approval, UNLIMITED_STEPS};
use crate::approval;
use crate::attachments::{long_block, prepare_input, text_block, AttachmentCheck, AttachmentInput, Kind, Prepared};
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

pub mod agent;
pub mod compaction;
pub mod gate;
pub mod history;
pub mod prompt;
pub mod replies;
pub mod scheduled;

use agent::*;
use compaction::*;
use history::*;
use prompt::*;

fn emit_error(app: &AppHandle, session_id: String, message: String) {
    log::error!("czat {session_id}: {message}");
    let _ = app.emit(events::CHAT_ERROR, StreamErrorPayload { session_id, message });
}

fn emit_done(app: &AppHandle, session_id: String, reply: Reply, cancelled: bool) {
    emit_done_with(app, session_id, reply, cancelled, true, Stored::default());
}

/// What the plain chat stored for `chat/done` (see `StreamDonePayload`).
#[derive(Default)]
struct Stored {
    question_id: Option<i64>,
    message_id: Option<i64>,
    model: Option<String>,
}

/// `chat/done` without the "reply ready" notification (a subtask: its parent's answer notifies).
fn emit_done_quiet(app: &AppHandle, session_id: String, reply: Reply, cancelled: bool) {
    emit_done_with(app, session_id, reply, cancelled, false, Stored::default());
}

fn emit_done_with(app: &AppHandle, session_id: String, reply: Reply, cancelled: bool, notify: bool, stored: Stored) {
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
            question_id: stored.question_id,
            message_id: stored.message_id,
            model: stored.model,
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
    // Parts this server already refused for the model are left out from the start.
    let request = st.client.without_declined(&settings.api_base, request);
    let mut outcome = attempt(app, session_id, settings, request.clone(), cancel, &kind).await;
    // A clear refusal of an optional part (`stream_options`, tools the run can do without), before
    // anything was answered: once more without it, remembered for this server and model. Both
    // tries stay in the request inspector.
    let declined = match &outcome {
        Err(failed) => failed.status.and_then(|status| {
            crate::client::declined_part(status, failed.response.as_deref().unwrap_or(""), &request)
        }),
        Ok(_) => None,
    };
    if let Some(part) = declined {
        log::info!("the server refused {part:?} for {}; asking again without it", request.model);
        st.client.remember_declined(&settings.api_base, &request.model, part);
        outcome = attempt(app, session_id, settings, request.clone().without(part), cancel, &kind).await;
    }
    // A refusal of what the reply needs (the agent's tools, a picture) says so in words; the
    // inspector keeps the server's own answer.
    if let Err(failed) = &mut outcome {
        if let Some(hint) = failed
            .status
            .and_then(|status| crate::client::refusal_hint(status, failed.response.as_deref().unwrap_or(""), &request))
        {
            failed.error = Some(hint);
        }
    }
    if let Ok((StreamOutcome::Completed(reply), _)) = &outcome {
        let stats = reply.stats();
        if let Some(prompt_tokens) = stats.prompt_tokens {
            let usage = crate::ipc::StreamUsagePayload {
                session_id: session_id.to_string(),
                prompt_tokens,
                completion_tokens: stats.completion_tokens,
            };
            let _ = app.emit(events::CHAT_USAGE, usage);
        }
    }
    outcome.map(|(outcome, _)| outcome).map_err(|failed| failed.error.unwrap_or_default())
}

/// One request as the inspector records it.
async fn attempt(
    app: &AppHandle,
    session_id: &str,
    settings: &AppSettings,
    request: ChatCompletionRequest,
    cancel: &CancelToken,
    kind: &RequestKind,
) -> Result<(StreamOutcome, Option<u16>), StreamError> {
    let st = app.state::<AppState>();
    let log_id = st.requests.start(session_id, kind.0, kind.1, &settings.api_base, &request, crate::inspect::now_ms());
    let outcome = stream_reply(app, session_id, settings, request, cancel).await;
    st.requests.finish(
        log_id,
        match &outcome {
            Ok((outcome, status)) => crate::inspect::Outcome::from_stream(outcome, *status),
            Err(failed) => (**failed).clone(),
        },
    );
    outcome
}

/// A failed request as the inspector shows it; `error` is the text for the user.
type StreamError = Box<crate::inspect::Outcome>;

async fn stream_reply(
    app: &AppHandle,
    session_id: &str,
    settings: &AppSettings,
    request: ChatCompletionRequest,
    cancel: &CancelToken,
) -> Result<(StreamOutcome, Option<u16>), StreamError> {
    let client = app.state::<AppState>().client.clone();
    let started = std::time::Instant::now();
    // With a long context the first byte can take minutes - make that cancellable too.
    let res = tokio::select! {
        biased;
        // Stopped before the server answered: no HTTP status.
        _ = cancel.cancelled() => return Ok((StreamOutcome::Cancelled(Reply::default()), None)),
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
    let status = Some(res.status().as_u16());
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
    match outcome {
        Ok(outcome) => Ok((outcome, status)),
        Err(e) => Err(Box::new(crate::inspect::Outcome::from_result(&Err(e), status))),
    }
}

/// Stores an assistant reply (and its reasoning, if any); returns the row id.
fn store_reply(db: &crate::db::Db, session_id: &str, reply: &Reply, model: &str) -> Result<i64, String> {
    store_reply_as(db, session_id, reply, model, false)
}

/// The reply with its details in one step (`Db::add_reply`).
fn store_reply_as(
    db: &crate::db::Db,
    session_id: &str,
    reply: &Reply,
    model: &str,
    cancelled: bool,
) -> Result<i64, String> {
    let new = crate::db::NewReply {
        content: &reply.content,
        model,
        reasoning: Some(reply.reasoning.as_str()),
        reasoning_ms: reply.reasoning_ms,
        stats: reply.stats(),
        cancelled,
    };
    db.add_reply(session_id, &new).map_err(|e| e.0)
}

/// Keeps the part of a reply that arrived before it was stopped or broke (flagged `cancelled`).
/// A stopped or broken reply, when anything arrived; returns its id.
fn store_partial(db: &crate::db::Db, session_id: &str, partial: &Reply, model: &str) -> Result<Option<i64>, String> {
    if partial.content.is_empty() && partial.reasoning.is_empty() {
        return Ok(None);
    }
    store_reply_as(db, session_id, partial, model, true).map(Some)
}

/// Plain streaming chat: emits `chat/delta`, `chat/done`, `chat/error`.
/// A stopped reply is kept (flagged `cancelled`) when any text arrived.
#[tauri::command]
pub async fn chat_stream(app: AppHandle, req: ChatRequest) -> Result<(), String> {
    // Registered before the question is prepared: Stop works from the start, and the history is
    // not mended (`Db::bring_back_reply`) under a "Ponów" on its way.
    let token = app.state::<AppState>().cancels.begin(&req.session_id);
    let (settings, history) = record_user_turn(&app, &req, HistoryMode::Plain, &token).await?;
    let Some(history) =
        compact_if_needed(&app, &settings, &req.model, &req.session_id, HistoryMode::Plain, history, &token).await
    else {
        token.finish();
        emit_done(&app, req.session_id, Reply::default(), true);
        return Ok(());
    };
    let fitted = token.unless_stopped(fit_to_context(&app, &settings, &req.model, &req.session_id, history)).await;
    let Some(history) = fitted else {
        token.finish();
        emit_done(&app, req.session_id, Reply::default(), true);
        return Ok(());
    };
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
    // Unregistered before the UI hears of the end, so its next message starts on a free chat.
    token.finish();

    let st = app.state::<AppState>();
    match outcome {
        Ok(StreamOutcome::Completed(reply)) if reply.content.trim().is_empty() && reply.reasoning.is_empty() => {
            emit_error(&app, session_id, tr!("chat.empty-reply"));
        }
        Ok(StreamOutcome::Completed(reply)) => {
            let id = store_reply(&st.db, &session_id, &reply, &model)
                .map_err(|e| format!("failed to persist assistant message: {e}"))?;
            maybe_name_session(&app, &settings, &session_id, &model);
            let stored =
                Stored { question_id: st.db.last_question_id(&session_id), message_id: Some(id), model: Some(model) };
            emit_done_with(&app, session_id, reply, false, true, stored);
        }
        Ok(StreamOutcome::Cancelled(partial)) => {
            let id = store_partial(&st.db, &session_id, &partial, &model)?;
            let stored =
                Stored { question_id: st.db.last_question_id(&session_id), message_id: id, model: Some(model) };
            emit_done_with(&app, session_id, partial, true, true, stored);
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
    let assistant = st.db.session_assistant(&session_id);
    let settings = with_session_mode(history::chat_settings(&st, &session_id), None, assistant.as_deref());
    let dirs = st.db.folders(&session_id);
    let prompt = crate::project::system_prompt(base_prompt(&settings, assistant.as_deref()), &dirs);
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
        project_dir: dirs.first().map(String::as_str),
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
    let token = token.ended();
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

/// Stops the reply running for `session_id` ("Zatrzymaj" / Esc).
/// Returns `false` when nothing was running.
#[tauri::command]
pub fn cancel_chat(state: State<'_, AppState>, session_id: String) -> bool {
    state.cancels.cancel(&session_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn max_tokens_zero_means_no_limit() {
        assert_eq!(max_tokens_limit(0), None);
        assert_eq!(max_tokens_limit(512), Some(512));
    }
}
