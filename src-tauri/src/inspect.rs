//! Request inspector: the last requests sent to the model (in memory only, lost on exit), so the
//! user can see exactly what went to the server — the body as sent (images shortened, no API
//! key: it travels in a header) and what came back (status, usage, times, finish reason).

use crate::client::{normalize_api_base, ChatCompletionRequest};
use crate::stream::ReplyStats;
use crate::sync::LockExt;
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::Mutex;
use ts_rs::TS;

/// How many requests the log keeps (all sessions together).
pub const LOG_SIZE: usize = 50;
/// And how much text: every agent step of a long conversation sends all of it again.
pub const MAX_LOG_BYTES: usize = 8 * 1024 * 1024;

/// Where a request is, apart from the HTTP status (a request stopped before the server answered
/// has no status; one stopped while streaming has 200 and is still `cancelled`).
#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq, Eq, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum RequestState {
    #[default]
    Running,
    Completed,
    Cancelled,
    /// The stream ended early after some text (connection or server failed).
    Broken,
    /// No reply: refused, unreachable, or not a stream.
    Failed,
}

/// One request to `/chat/completions` and its result.
#[derive(Debug, Clone, Serialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RequestEntry {
    pub id: u32,
    pub session_id: String,
    /// `chat`, `agent`, `summary` (compaction) or `title`.
    pub kind: String,
    /// Agent step (1-based) for `agent`.
    pub step: Option<u32>,
    pub at_ms: i64,
    pub url: String,
    /// The body as sent, pretty JSON (image data shortened).
    pub request: String,
    /// HTTP status; `None` while waiting, when the server was not reached or the request was
    /// stopped before it answered.
    pub status: Option<u16>,
    pub state: RequestState,
    pub error: Option<String>,
    pub stats: Option<ReplyStats>,
    pub finish_reason: Option<String>,
    /// What the model returned: text, or the tool calls it asked for.
    pub response: Option<String>,
    pub done: bool,
}

/// The request log in `AppState`.
#[derive(Default)]
pub struct RequestLog {
    inner: Mutex<(u32, VecDeque<RequestEntry>)>,
}

/// What a finished request returned.
#[derive(Debug, Default, Clone)]
pub struct Outcome {
    pub status: Option<u16>,
    pub state: RequestState,
    pub error: Option<String>,
    pub stats: Option<ReplyStats>,
    pub finish_reason: Option<String>,
    pub response: Option<String>,
}

impl Outcome {
    /// What a streamed reply returned (also a stopped one), without status or state.
    fn from_reply(reply: &crate::stream::Reply) -> Self {
        let response = if reply.tool_calls.is_empty() {
            reply.content.clone()
        } else {
            reply.tool_calls.iter().map(|c| format!("{}({})", c.name, c.arguments)).collect::<Vec<_>>().join("\n")
        };
        let stats = reply.stats();
        Outcome {
            status: None,
            state: RequestState::Completed,
            error: None,
            stats: (!stats.is_empty()).then_some(stats),
            finish_reason: reply.finish_reason.clone(),
            response: Some(response),
        }
    }

    /// A streamed reply, also one that broke (the part that came and why it ended). `status` =
    /// what the server answered; `None` when the request was stopped before that.
    pub fn from_stream(outcome: &crate::stream::StreamOutcome, status: Option<u16>) -> Self {
        use crate::stream::StreamOutcome::{Broken, Cancelled, Completed};
        let (reply, state, error) = match outcome {
            Completed(r) => (r, RequestState::Completed, None),
            Cancelled(r) => (r, RequestState::Cancelled, None),
            Broken(r, why) => (r, RequestState::Broken, Some(why.clone())),
        };
        Outcome { status, state, error, ..Self::from_reply(reply) }
    }

    /// The reading of a stream that started (`status` came back): its outcome, or why it failed.
    pub fn from_result(read: &Result<crate::stream::StreamOutcome, String>, status: Option<u16>) -> Self {
        match read {
            Ok(outcome) => Self::from_stream(outcome, status),
            Err(e) => Outcome { status, state: RequestState::Failed, error: Some(e.clone()), ..Default::default() },
        }
    }

    /// Stopped before the server answered.
    pub fn cancelled() -> Self {
        Outcome { state: RequestState::Cancelled, ..Default::default() }
    }

    /// The request failed before a reply: the server's status when it answered.
    pub fn failed(e: &crate::client::ClientError) -> Self {
        // The chat shows a short text; here the body stays as the server sent it.
        let (status, response) = match e {
            crate::client::ClientError::Api { status, body } => {
                (Some(*status), (!body.is_empty()).then(|| body.chars().take(MAX_ERROR_BODY).collect()))
            }
            _ => (None, None),
        };
        Outcome { status, state: RequestState::Failed, error: Some(e.to_string()), response, ..Default::default() }
    }
}

/// Longest error body kept.
const MAX_ERROR_BODY: usize = 20_000;

impl RequestLog {
    /// Records a request about to be sent; returns its id for [`RequestLog::finish`].
    pub fn start(
        &self,
        session_id: &str,
        kind: &str,
        step: Option<u32>,
        api_base: &str,
        req: &ChatCompletionRequest,
        at_ms: i64,
    ) -> u32 {
        let mut g = self.inner.lock_ok();
        let id = g.0;
        g.0 = g.0.wrapping_add(1);
        g.1.push_back(RequestEntry {
            id,
            session_id: session_id.to_string(),
            kind: kind.to_string(),
            step,
            at_ms,
            url: format!("{}/chat/completions", normalize_api_base(api_base)),
            request: redacted_body(req),
            status: None,
            state: RequestState::Running,
            error: None,
            stats: None,
            finish_reason: None,
            response: None,
            done: false,
        });
        let size = |e: &RequestEntry| e.request.len() + e.response.as_ref().map_or(0, String::len);
        let mut total: usize = g.1.iter().map(size).sum();
        while g.1.len() > LOG_SIZE || (total > MAX_LOG_BYTES && g.1.len() > 1) {
            total -= g.1.pop_front().as_ref().map_or(0, size);
        }
        id
    }

    pub fn finish(&self, id: u32, outcome: Outcome) {
        let mut g = self.inner.lock_ok();
        if let Some(e) = g.1.iter_mut().find(|e| e.id == id) {
            e.status = outcome.status;
            // An outcome that says nothing of its own still ends the request.
            e.state = if outcome.state == RequestState::Running { RequestState::Failed } else { outcome.state };
            e.error = outcome.error;
            e.stats = outcome.stats;
            e.finish_reason = outcome.finish_reason;
            e.response = outcome.response;
            e.done = true;
        }
    }

    /// The session's requests, newest first.
    pub fn for_session(&self, session_id: &str) -> Vec<RequestEntry> {
        self.inner.lock_ok().1.iter().rev().filter(|e| e.session_id == session_id).cloned().collect()
    }
}

/// Wall-clock time in ms (when a request was sent).
pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// The request body as JSON text, with `data:` image URLs replaced by a short note.
pub fn redacted_body(req: &ChatCompletionRequest) -> String {
    let mut v = serde_json::to_value(req).unwrap_or_default();
    shorten_images(&mut v);
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

fn shorten_images(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::String(s) if s.starts_with("data:") && s.contains(";base64,") => {
            let (head, data) = s.split_once(";base64,").unwrap_or_default();
            let kb = (data.len() * 3 / 4 + 512) / 1024;
            *s = format!("[obraz {}, {kb} kB]", head.trim_start_matches("data:"));
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(shorten_images),
        serde_json::Value::Object(o) => o.values_mut().for_each(shorten_images),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::ChatMessage;

    fn req(text: &str) -> ChatCompletionRequest {
        ChatCompletionRequest {
            model: "qwen".into(),
            messages: vec![ChatMessage::user(text)],
            stream: true,
            ..Default::default()
        }
    }

    #[test]
    fn long_conversations_do_not_fill_the_memory_with_old_requests() {
        let log = RequestLog::default();
        let big = "x".repeat(MAX_LOG_BYTES / 4);
        for _ in 0..10 {
            log.start("s1", "agent", None, "http://localhost", &req(&big), 0);
        }
        let kept = log.for_session("s1");
        assert_eq!(kept.len(), 3, "as many as fit");
        assert_eq!(kept[0].id, 9, "the newest stay");
        let huge = "x".repeat(MAX_LOG_BYTES * 2);
        log.start("s1", "agent", None, "http://localhost", &req(&huge), 0);
        assert_eq!(log.for_session("s1").len(), 1, "the last request is always there");
    }

    #[test]
    fn a_request_is_logged_and_its_result_added_later() {
        let log = RequestLog::default();
        let id = log.start("s1", "agent", Some(2), "http://localhost:5000", &req("Cześć"), 1000);
        let open = &log.for_session("s1")[0];
        assert_eq!((open.kind.as_str(), open.step, open.done), ("agent", Some(2), false));
        assert_eq!(open.url, "http://localhost:5000/v1/chat/completions");
        assert!(open.request.contains("\"Cześć\"") && open.request.contains('\n'), "pretty JSON: {}", open.request);
        let stats = ReplyStats { prompt_tokens: Some(12), completion_tokens: Some(3), ..Default::default() };
        log.finish(
            id,
            Outcome {
                status: Some(200),
                stats: Some(stats),
                finish_reason: Some("stop".into()),
                response: Some("Hej".into()),
                ..Default::default()
            },
        );
        let done = &log.for_session("s1")[0];
        assert!(done.done);
        assert_eq!(
            (done.status, done.stats, done.finish_reason.as_deref(), done.response.as_deref()),
            (Some(200), Some(stats), Some("stop"), Some("Hej"))
        );
    }

    #[test]
    fn only_the_sessions_requests_newest_first_and_at_most_the_log_size() {
        let log = RequestLog::default();
        for i in 0..LOG_SIZE + 5 {
            log.start(
                if i % 2 == 0 { "a" } else { "b" },
                "chat",
                None,
                "http://h:1/v1",
                &req(&format!("m{i}")),
                i as i64,
            );
        }
        let a = log.for_session("a");
        assert!(a.iter().all(|e| e.session_id == "a"));
        assert!(a.windows(2).all(|w| w[0].at_ms > w[1].at_ms), "newest first");
        let total = a.len() + log.for_session("b").len();
        assert_eq!(total, LOG_SIZE, "the oldest are dropped");
        assert!(a[0].request.contains(&format!("m{}", LOG_SIZE + 4)));
        // finishing an entry that was already dropped is harmless
        log.finish(0, Outcome::default());
    }

    #[test]
    fn image_data_is_shortened_and_the_key_never_appears() {
        let mut r = req("Co jest na obrazku?");
        r.messages[0].images = vec![format!("data:image/png;base64,{}", "A".repeat(4000))];
        let body = redacted_body(&r);
        assert!(!body.contains(&"A".repeat(100)), "{body}");
        assert!(body.contains("[obraz image/png, 3 kB]"), "{body}");
        assert!(body.contains("Co jest na obrazku?"));
    }

    #[test]
    fn the_outcome_of_a_reply_is_its_text_or_the_tools_it_asked_for() {
        use crate::stream::{Reply, ToolCall};
        let text = Reply { content: "Hej".into(), finish_reason: Some("stop".into()), ..Default::default() };
        let o = Outcome::from_stream(&crate::stream::StreamOutcome::Completed(text), Some(200));
        assert_eq!(
            (o.status, o.response.as_deref(), o.finish_reason.as_deref()),
            (Some(200), Some("Hej"), Some("stop"))
        );
        let calls = Reply {
            tool_calls: vec![ToolCall {
                id: "c1".into(),
                name: "git_status".into(),
                arguments: r#"{"path":"D:/Repo"}"#.into(),
            }],
            ..Default::default()
        };
        assert_eq!(Outcome::from_reply(&calls).response.as_deref(), Some(r#"git_status({"path":"D:/Repo"})"#));
        let failed = Outcome::failed(&crate::client::ClientError::Api { status: 401, body: "brak klucza".into() });
        assert_eq!((failed.status, failed.response.as_deref()), (Some(401), Some("brak klucza")));
        assert!(failed.error.unwrap().contains("401"));
    }

    #[test]
    fn the_operation_state_is_kept_apart_from_the_http_status() {
        use crate::stream::{Reply, StreamOutcome};
        let log = RequestLog::default();
        let id = log.start("s1", "chat", None, "http://h:1", &req("x"), 1);
        assert_eq!(log.for_session("s1")[0].state, RequestState::Running);

        // Stop before the server answered: no HTTP status at all.
        log.finish(id, Outcome::from_stream(&StreamOutcome::Cancelled(Reply::default()), None));
        let e = &log.for_session("s1")[0];
        assert_eq!((e.state, e.status, e.done), (RequestState::Cancelled, None, true));

        // Stop while text streamed: the server did answer 200.
        let part = || Reply { content: "Pół".into(), ..Default::default() };
        let o = Outcome::from_stream(&StreamOutcome::Cancelled(part()), Some(200));
        assert_eq!((o.state, o.status, o.response.as_deref()), (RequestState::Cancelled, Some(200), Some("Pół")));

        let done = Outcome::from_stream(&StreamOutcome::Completed(part()), Some(200));
        assert_eq!((done.state, done.error), (RequestState::Completed, None));
        let broken = Outcome::from_stream(&StreamOutcome::Broken(part(), "urwane".into()), Some(200));
        assert_eq!((broken.state, broken.error.as_deref()), (RequestState::Broken, Some("urwane")));
        let refused = Outcome::failed(&crate::client::ClientError::Api { status: 400, body: String::new() });
        assert_eq!((refused.state, refused.status), (RequestState::Failed, Some(400)));
    }

    #[test]
    fn a_stream_that_failed_after_the_headers_still_closes_its_entry() {
        // The title request used to leave such an entry "waiting" for ever.
        let log = RequestLog::default();
        let id = log.start("s1", "title", None, "http://h:1", &req("x"), 1);
        log.finish(id, Outcome::from_result(&Err("to nie jest SSE".into()), Some(200)));
        let e = &log.for_session("s1")[0];
        assert!(e.done);
        assert_eq!((e.state, e.status, e.error.as_deref()), (RequestState::Failed, Some(200), Some("to nie jest SSE")));
        let ok = Outcome::from_result(
            &Ok(crate::stream::StreamOutcome::Completed(crate::stream::Reply::default())),
            Some(200),
        );
        assert_eq!(ok.state, RequestState::Completed);
    }

    #[test]
    fn entries_cross_the_bridge_in_camel_case() {
        let log = RequestLog::default();
        log.start("s1", "title", None, "http://h:1", &req("x"), 5);
        let v = serde_json::to_value(&log.for_session("s1")[0]).unwrap();
        assert_eq!(v["sessionId"], "s1");
        assert_eq!(v["atMs"], 5);
        assert!(v.get("finishReason").is_some());
    }
}
