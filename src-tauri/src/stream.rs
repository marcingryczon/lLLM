//! Reading a streamed `/chat/completions` reply (SSE): answer, reasoning and
//! tool calls, with cancellation. Independent of Tauri so it can be tested alone.

use crate::cancel::CancelToken;
use crate::reasoning::{Piece, ThinkSplitter};
use crate::sse;
use futures_util::{Stream, StreamExt};
use std::time::Instant;

/// A reply as received: the answer and, separately, the model's reasoning.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Reply {
    pub content: String,
    pub reasoning: String,
    /// From the first reasoning fragment to the first answer fragment.
    pub reasoning_ms: Option<i64>,
    /// Functions the model asked to call (agent mode), assembled from deltas.
    pub tool_calls: Vec<ToolCall>,
    /// Token counts reported by the server (`stream_options.include_usage`).
    pub usage: Option<Usage>,
    /// From sending the request to the first fragment (prompt processing).
    pub first_token_ms: Option<i64>,
    /// From the first fragment to the end of the stream (generation).
    pub gen_ms: Option<i64>,
    /// `choices[0].finish_reason` of the last chunk that had one (`stop`, `length`, `tool_calls`).
    pub finish_reason: Option<String>,
}

/// What the UI shows under a reply (tokens, speed) and uses for the context meter.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ReplyStats {
    pub prompt_tokens: Option<i64>,
    pub completion_tokens: Option<i64>,
    pub first_token_ms: Option<i64>,
    pub gen_ms: Option<i64>,
    /// The server stopped at `max_tokens` (`finish_reason: "length"`): the reply is cut off.
    #[serde(default)]
    pub hit_limit: bool,
}

impl ReplyStats {
    pub fn is_empty(&self) -> bool {
        *self == ReplyStats::default()
    }
}

impl Reply {
    pub fn stats(&self) -> ReplyStats {
        ReplyStats {
            prompt_tokens: self.usage.map(|u| u.prompt_tokens),
            completion_tokens: self.usage.map(|u| u.completion_tokens),
            first_token_ms: self.first_token_ms,
            gen_ms: self.gen_ms,
            hit_limit: self.finish_reason.as_deref() == Some("length"),
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
}

/// One requested function call; `arguments` is the raw JSON text from the model.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

/// How a streamed reply ended.
#[derive(Debug, PartialEq, Eq)]
pub enum StreamOutcome {
    Completed(Reply),
    /// Stopped by the user; carries what was received so far.
    Cancelled(Reply),
    /// The server failed or the connection broke mid-reply: what arrived and why it ended.
    Broken(Reply, String),
}

/// Accumulates pieces into a [`Reply`] and times the reasoning phase.
struct ReplyBuilder {
    reply: Reply,
    reasoning_started: Option<Instant>,
    started: Instant,
    first_token: Option<Instant>,
    /// Place in `reply.tool_calls` of the call the server sends under each `index`.
    slots: std::collections::HashMap<usize, usize>,
}

impl ReplyBuilder {
    fn new(started: Instant) -> Self {
        Self { reply: Reply::default(), reasoning_started: None, started, first_token: None, slots: Default::default() }
    }

    /// Something generated arrived (text, reasoning or a tool call).
    fn mark_token(&mut self) {
        if self.first_token.is_none() {
            let now = Instant::now();
            self.first_token = Some(now);
            self.reply.first_token_ms = Some(now.duration_since(self.started).as_millis() as i64);
        }
    }

    fn push(&mut self, piece: &Piece) {
        self.mark_token();
        match piece {
            Piece::Reasoning(r) => {
                self.reasoning_started.get_or_insert_with(Instant::now);
                self.reply.reasoning.push_str(r);
            }
            Piece::Content(c) => {
                self.stop_reasoning_clock();
                self.reply.content.push_str(c);
            }
            Piece::LateReasoning(r) => {
                let earlier = std::mem::take(&mut self.reply.content);
                self.reply.reasoning.push_str(&earlier);
                self.reply.reasoning.push_str(r);
                // Reasoning ran from the first token until now.
                if let Some(first) = self.first_token {
                    self.reply.reasoning_ms = Some(first.elapsed().as_millis() as i64);
                }
            }
        }
    }

    /// Merges one `delta.tool_calls[]` entry; arguments arrive in fragments.
    fn push_tool_delta(&mut self, position: usize, v: &serde_json::Value) {
        self.mark_token();
        let index = v["index"].as_u64().map_or(position, |i| i as usize);
        let id = v["id"].as_str().filter(|s| !s.is_empty());
        let name = v["function"]["name"].as_str().filter(|s| !s.is_empty());
        let calls = &mut self.reply.tool_calls;
        // Some servers send parallel calls all under index 0: another id with a name is a new call.
        let same = self.slots.get(&index).copied().filter(|&at| {
            let known = &calls[at].id;
            !(name.is_some() && id.is_some_and(|id| !known.is_empty() && known != id))
        });
        let at = same.unwrap_or_else(|| {
            calls.push(ToolCall::default());
            calls.len() - 1
        });
        self.slots.insert(index, at);
        let call = &mut calls[at];
        if let Some(id) = id {
            call.id = id.to_string();
        }
        if let Some(name) = name {
            call.name.push_str(name);
        }
        if let Some(args) = v["function"]["arguments"].as_str() {
            call.arguments.push_str(args);
        }
    }

    fn stop_reasoning_clock(&mut self) {
        if let (Some(start), None) = (self.reasoning_started, self.reply.reasoning_ms) {
            self.reply.reasoning_ms = Some(start.elapsed().as_millis() as i64);
        }
    }

    fn finish(mut self) -> Reply {
        self.stop_reasoning_clock();
        self.reply.gen_ms = self.first_token.map(|t| t.elapsed().as_millis() as i64);
        self.reply.reasoning = self.reply.reasoning.trim().to_string();
        self.reply
    }
}

/// [`consume_stream_since`] timed from now (tests and the live checks).
#[allow(dead_code)]
pub async fn consume_stream<S, B, E>(
    stream: S,
    cancel: &CancelToken,
    on_piece: impl FnMut(&Piece),
) -> Result<StreamOutcome, String>
where
    S: Stream<Item = Result<B, E>>,
    B: AsRef<[u8]>,
    E: std::fmt::Display,
{
    consume_stream_since(stream, cancel, Instant::now(), on_piece).await
}

/// Reads an SSE body of `/chat/completions`, calling `on_piece` for every
/// answer or reasoning fragment, until the stream ends or `cancel` is tripped.
/// `started` is when the request was sent (time to the first token is measured from it).
pub async fn consume_stream_since<S, B, E>(
    stream: S,
    cancel: &CancelToken,
    started: Instant,
    mut on_piece: impl FnMut(&Piece),
) -> Result<StreamOutcome, String>
where
    S: Stream<Item = Result<B, E>>,
    B: AsRef<[u8]>,
    E: std::fmt::Display,
{
    let mut stream = std::pin::pin!(stream);
    let mut parser = sse::SseParser::new();
    let mut splitter = ThinkSplitter::default();
    let mut builder = ReplyBuilder::new(started);
    // Without a single SSE event the body is probably an error document.
    let mut saw_event = false;
    let mut head: Vec<u8> = Vec::new();
    let mut emit = |piece: Piece, builder: &mut ReplyBuilder| {
        builder.push(&piece);
        on_piece(&piece);
    };
    // `[DONE]` or a `finish_reason`: the server says the reply is complete.
    let mut complete = false;
    let mut cancelled = false;
    let mut failure: Option<String> = None;
    let mut open = true;
    'reading: while open {
        let events = tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                cancelled = true;
                break;
            }
            next = stream.next() => match next {
                Some(Ok(chunk)) => {
                    // Before the first event the whole body is kept: it may be a plain JSON reply.
                    if !saw_event && head.len() < MAX_PLAIN_BODY {
                        head.extend_from_slice(chunk.as_ref());
                    }
                    parser.feed(chunk.as_ref())
                }
                Some(Err(e)) => {
                    log::warn!("reading the reply: {e}");
                    failure = Some(tr!("stream.broken"));
                    break;
                }
                None => {
                    open = false;
                    parser.finish().into_iter().collect()
                }
            },
        };
        for ev in events {
            if ev.data.is_empty() {
                continue;
            }
            saw_event = true;
            if sse::is_done(&ev.data) {
                // The end: some servers keep the connection open after it, so stop reading here
                // (statistics sent after `finish_reason` came before it). No overall time limit.
                complete = true;
                break 'reading;
            }
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&ev.data) else {
                continue;
            };
            if let Some(message) = crate::client::error_in(&v) {
                failure = Some(tr!("stream.server-error", message));
                break 'reading;
            }
            if let Some(u) = v.get("usage").filter(|u| u.is_object()) {
                builder.reply.usage = Some(Usage {
                    prompt_tokens: u["prompt_tokens"].as_i64().unwrap_or(0),
                    completion_tokens: u["completion_tokens"].as_i64().unwrap_or(0),
                });
            }
            if let Some(reason) = v["choices"][0]["finish_reason"].as_str() {
                builder.reply.finish_reason = Some(reason.to_string());
                complete = true;
            }
            let delta = &v["choices"][0]["delta"];
            let reasoning = delta["reasoning_content"].as_str().or(delta["reasoning"].as_str());
            if let Some(r) = reasoning.filter(|r| !r.is_empty()) {
                emit(Piece::Reasoning(r.to_string()), &mut builder);
            }
            if let Some(c) = delta["content"].as_str() {
                for piece in splitter.feed(c) {
                    emit(piece, &mut builder);
                }
            }
            if let Some(calls) = delta["tool_calls"].as_array() {
                for (position, call) in calls.iter().enumerate() {
                    builder.push_tool_delta(position, call);
                }
            }
        }
    }
    if !saw_event && !cancelled {
        let body = String::from_utf8_lossy(&head);
        let parsed = serde_json::from_str::<serde_json::Value>(body.trim()).ok();
        let reported = parsed.as_ref().and_then(crate::client::error_in);
        // A server that ignores `stream: true` and answers with one JSON document.
        if let (None, None, Some(v)) = (&reported, &failure, &parsed) {
            let message = &v["choices"][0]["message"];
            if message.is_object() {
                if let Some(u) = v.get("usage").filter(|u| u.is_object()) {
                    builder.reply.usage = Some(Usage {
                        prompt_tokens: u["prompt_tokens"].as_i64().unwrap_or(0),
                        completion_tokens: u["completion_tokens"].as_i64().unwrap_or(0),
                    });
                }
                builder.reply.finish_reason = v["choices"][0]["finish_reason"].as_str().map(str::to_string);
                let reasoning = message["reasoning_content"].as_str().or(message["reasoning"].as_str());
                if let Some(r) = reasoning.filter(|r| !r.is_empty()) {
                    emit(Piece::Reasoning(r.to_string()), &mut builder);
                }
                if let Some(c) = message["content"].as_str() {
                    for piece in splitter.feed(c).into_iter().chain(splitter.finish()) {
                        emit(piece, &mut builder);
                    }
                }
                if let Some(calls) = message["tool_calls"].as_array() {
                    for (position, call) in calls.iter().enumerate() {
                        builder.push_tool_delta(position, call);
                    }
                }
                return Ok(StreamOutcome::Completed(builder.finish()));
            }
        }
        return Err(match (reported, failure) {
            (Some(message), _) => tr!("stream.server-error", message),
            (None, Some(failure)) => failure,
            (None, None) => tr!("stream.not-sse"),
        });
    }
    if !cancelled && !complete && failure.is_none() {
        failure = Some(tr!("stream.cut"));
    }
    for piece in splitter.finish() {
        emit(piece, &mut builder);
    }
    let reply = builder.finish();
    Ok(match failure {
        _ if cancelled => StreamOutcome::Cancelled(reply),
        Some(why) if reply.content.is_empty() && reply.reasoning.is_empty() => return Err(why),
        Some(why) => StreamOutcome::Broken(reply, why),
        None => StreamOutcome::Completed(reply),
    })
}

/// Most of a body kept before its first SSE event (a plain JSON reply is read whole).
const MAX_PLAIN_BODY: usize = 16 * 1024 * 1024;

/// How often streamed text is sent to the UI (each event is a JSON message over the bridge;
/// at 100+ tok/s one per token is wasted work).
pub const EMIT_EVERY: std::time::Duration = std::time::Duration::from_millis(25);

/// Collects answer and reasoning fragments and releases them at most every [`EMIT_EVERY`].
#[derive(Debug)]
pub struct StreamBatcher {
    content: String,
    reasoning: String,
    last_emit: Instant,
}

/// Text ready to send: (reasoning, answer); either may be empty.
pub type Batch = (String, String);

impl StreamBatcher {
    pub fn new(now: Instant) -> Self {
        Self { content: String::new(), reasoning: String::new(), last_emit: now }
    }

    /// Adds a fragment; returns what to send when enough time has passed since the last send.
    pub fn push(&mut self, piece: &Piece, now: Instant) -> Option<Batch> {
        match piece {
            Piece::Content(c) => self.content.push_str(c),
            Piece::Reasoning(r) => self.reasoning.push_str(r),
            // The live bubble keeps it as the answer; `chat/done` carries the fix.
            Piece::LateReasoning(_) => {}
        }
        (now.duration_since(self.last_emit) >= EMIT_EVERY).then(|| self.take(now))
    }

    /// Whatever is left (end of the stream).
    pub fn finish(&mut self) -> Option<Batch> {
        (!self.content.is_empty() || !self.reasoning.is_empty()).then(|| self.take(Instant::now()))
    }

    fn take(&mut self, now: Instant) -> Batch {
        self.last_emit = now;
        (std::mem::take(&mut self.reasoning), std::mem::take(&mut self.content))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A body that never closes after its last bytes (servers that keep the connection open).
    fn then_silence(text: &'static str) -> impl futures_util::Stream<Item = Result<&'static str, String>> {
        use futures_util::StreamExt;
        futures_util::stream::iter([Ok::<_, String>(text)]).chain(futures_util::stream::pending())
    }

    #[tokio::test]
    async fn a_server_that_answers_plain_json_instead_of_a_stream_still_gives_the_reply() {
        // Split in two pieces, as a network would: the whole body is read before parsing.
        let json = r#"{"choices":[{"message":{"role":"assistant","content":"<think>hm</think>Wynik","reasoning_content":null,"tool_calls":[{"id":"c1","type":"function","function":{"name":"get_local_time","arguments":"{}"}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":12,"completion_tokens":3}}"#;
        let (a, b) = json.split_at(40);
        let body = futures_util::stream::iter([Ok::<_, String>(a), Ok(b)]);
        let mut seen = String::new();
        let out = consume_stream(body, &CancelToken::new(), |p| {
            if let Piece::Content(c) = p {
                seen.push_str(c);
            }
        })
        .await
        .unwrap();
        let StreamOutcome::Completed(reply) = out else { panic!("{out:?}") };
        assert_eq!((reply.content.as_str(), reply.reasoning.as_str()), ("Wynik", "hm"));
        assert_eq!(seen, "Wynik", "the UI gets the text too");
        assert_eq!(reply.finish_reason.as_deref(), Some("tool_calls"));
        assert_eq!(reply.tool_calls.len(), 1);
        assert_eq!(reply.tool_calls[0].name, "get_local_time");
        let usage = reply.usage.expect("usage");
        assert_eq!((usage.prompt_tokens, usage.completion_tokens), (12, 3));
        // Reasoning in its own field, as some servers send it.
        let other = r#"{"choices":[{"message":{"content":"Tak","reasoning":"myślę"},"finish_reason":"stop"}]}"#;
        let out = consume_stream(futures_util::stream::iter([Ok::<_, String>(other)]), &CancelToken::new(), |_| {})
            .await
            .unwrap();
        let StreamOutcome::Completed(reply) = out else { panic!("{out:?}") };
        assert_eq!((reply.content.as_str(), reply.reasoning.as_str()), ("Tak", "myślę"));
        // An error document is still an error, not an empty reply.
        let err = consume_stream(
            futures_util::stream::iter([Ok::<_, String>(r#"{"error":{"message":"zły model"}}"#)]),
            &CancelToken::new(),
            |_| {},
        )
        .await
        .unwrap_err();
        assert!(err.contains("zły model"), "{err}");
    }

    #[tokio::test]
    async fn done_ends_the_reading_even_when_the_body_stays_open() {
        // Probe `done_no_eof` of the 1.6.5 review.
        let body = then_silence("data: {\"choices\":[{\"delta\":{\"content\":\"OK\"}}]}\n\ndata: [DONE]\n\n");
        let out = tokio::time::timeout(
            std::time::Duration::from_millis(500),
            consume_stream(body, &CancelToken::new(), |_| {}),
        )
        .await
        .expect("still waiting after [DONE]")
        .unwrap();
        let StreamOutcome::Completed(reply) = out else { panic!("{out:?}") };
        assert_eq!(reply.content, "OK");
    }

    #[tokio::test]
    async fn usage_sent_after_the_finish_reason_is_kept_and_done_ends_it() {
        let body = then_silence(concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"<think>hm</think>Wynik\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":12,\"completion_tokens\":3}}\n\n",
            "data: [DONE]\n\n",
        ));
        let out = tokio::time::timeout(
            std::time::Duration::from_millis(500),
            consume_stream(body, &CancelToken::new(), |_| {}),
        )
        .await
        .expect("ended at [DONE]")
        .unwrap();
        let StreamOutcome::Completed(reply) = out else { panic!("{out:?}") };
        assert_eq!((reply.content.as_str(), reply.reasoning.as_str()), ("Wynik", "hm"), "buffers flushed");
        assert_eq!(reply.finish_reason.as_deref(), Some("stop"));
        let usage = reply.usage.expect("usage after finish_reason");
        assert_eq!((usage.prompt_tokens, usage.completion_tokens), (12, 3));
    }

    #[tokio::test]
    async fn a_finish_reason_alone_waits_for_the_usage_that_follows() {
        // No [DONE] yet: the reading goes on (statistics may still come), Stop still works.
        let body = then_silence("data: {\"choices\":[{\"delta\":{\"content\":\"A\"},\"finish_reason\":\"stop\"}]}\n\n");
        let token = CancelToken::new();
        let stopper = token.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            stopper.cancel();
        });
        let out = consume_stream(body, &token, |_| {}).await.unwrap();
        assert!(matches!(out, StreamOutcome::Cancelled(ref r) if r.content == "A"), "{out:?}");
    }

    #[test]
    fn fragments_are_sent_in_batches_and_nothing_is_lost() {
        let t0 = Instant::now();
        let ms = |n| t0 + std::time::Duration::from_millis(n);
        let mut b = StreamBatcher::new(t0);
        assert_eq!(b.push(&Piece::Reasoning("myślę ".into()), ms(1)), None);
        assert_eq!(b.push(&Piece::Content("Ala ".into()), ms(5)), None);
        assert_eq!(b.push(&Piece::Content("ma ".into()), ms(10)), None);
        assert_eq!(b.push(&Piece::Content("kota".into()), ms(30)), Some(("myślę ".into(), "Ala ma kota".into())));
        assert_eq!(b.push(&Piece::Content(".".into()), ms(35)), None, "the clock restarts after a send");
        assert_eq!(b.push(&Piece::LateReasoning("x".into()), ms(40)), None);
        assert_eq!(b.finish(), Some((String::new(), ".".into())));
        assert_eq!(b.finish(), None);
    }

    fn sse_chunk(text: &str) -> Result<Vec<u8>, String> {
        Ok(format!("data: {}\n\n", serde_json::json!({"choices": [{"delta": {"content": text}}]})).into_bytes())
    }

    #[tokio::test]
    async fn consume_stream_collects_all_deltas_until_done() {
        use futures_util::stream;
        let chunks = vec![sse_chunk("Ala "), sse_chunk("ma kota"), Ok(b"data: [DONE]\n\n".to_vec())];
        let mut seen = Vec::new();
        let out = consume_stream(stream::iter(chunks), &CancelToken::new(), |p| seen.push(p.clone())).await.unwrap();
        let StreamOutcome::Completed(reply) = out else { panic!("expected completion") };
        assert_eq!(reply.content, "Ala ma kota");
        assert_eq!(reply.reasoning, "");
        assert_eq!(reply.reasoning_ms, None);
        assert_eq!(seen, [Piece::Content("Ala ".into()), Piece::Content("ma kota".into())]);
    }

    #[tokio::test]
    async fn a_reply_stopped_by_max_tokens_is_flagged() {
        use futures_util::stream;
        let chunks = vec![
            sse_reasoning("myślę i myślę"),
            sse_json(serde_json::json!({"choices": [{"delta": {}, "finish_reason": "length"}]})),
            Ok(b"data: [DONE]\n\n".to_vec()),
        ];
        let out = consume_stream(stream::iter(chunks), &CancelToken::new(), |_| {}).await.unwrap();
        let StreamOutcome::Completed(reply) = out else { panic!() };
        assert_eq!(reply.finish_reason.as_deref(), Some("length"));
        assert!(reply.stats().hit_limit);

        let done =
            vec![sse_chunk("ok"), sse_json(serde_json::json!({"choices": [{"delta": {}, "finish_reason": "stop"}]}))];
        let StreamOutcome::Completed(reply) =
            consume_stream(stream::iter(done), &CancelToken::new(), |_| {}).await.unwrap()
        else {
            panic!()
        };
        assert!(!reply.stats().hit_limit);
    }

    #[tokio::test]
    async fn usage_from_the_last_chunk_and_timings_are_kept() {
        use futures_util::stream;
        let chunks = vec![
            sse_chunk("Hej"),
            sse_json(
                serde_json::json!({"choices": [], "usage": {"prompt_tokens": 1200, "completion_tokens": 3, "total_tokens": 1203}}),
            ),
            Ok(b"data: [DONE]\n\n".to_vec()),
        ];
        let started = Instant::now() - std::time::Duration::from_millis(250);
        let out = consume_stream_since(stream::iter(chunks), &CancelToken::new(), started, |_| {}).await.unwrap();
        let StreamOutcome::Completed(reply) = out else { panic!() };
        assert_eq!(reply.usage, Some(Usage { prompt_tokens: 1200, completion_tokens: 3 }));
        assert!(reply.first_token_ms.unwrap() >= 250, "counted from the request start");
        assert!(reply.gen_ms.is_some());
    }

    #[tokio::test]
    async fn a_lone_closing_think_tag_moves_the_start_to_reasoning() {
        use futures_util::stream;
        let chunks = vec![sse_chunk("Liczę 2+2."), sse_chunk("</think>\n\n4"), Ok(b"data: [DONE]\n\n".to_vec())];
        let out = consume_stream(stream::iter(chunks), &CancelToken::new(), |_| {}).await.unwrap();
        let StreamOutcome::Completed(reply) = out else { panic!() };
        assert_eq!(reply.reasoning, "Liczę 2+2.");
        assert_eq!(reply.content, "4");
        assert!(reply.reasoning_ms.is_some());
    }

    #[tokio::test]
    async fn without_any_token_there_are_no_timings() {
        use futures_util::stream;
        let out = consume_stream(
            stream::iter(vec![Ok::<_, String>(
                b"data: [DONE]

"
                .to_vec(),
            )]),
            &CancelToken::new(),
            |_| {},
        )
        .await
        .unwrap();
        let StreamOutcome::Completed(reply) = out else { panic!() };
        assert_eq!((reply.usage, reply.first_token_ms, reply.gen_ms), (None, None, None));
    }

    #[tokio::test]
    async fn consume_stream_stops_on_cancel_and_keeps_partial_text() {
        use futures_util::{stream, StreamExt};
        // After the first chunk the server would hang forever; only cancel ends it.
        let s = stream::iter(vec![sse_chunk("Częściowa")]).chain(stream::pending());
        let token = CancelToken::new();
        let t = token.clone();
        let out =
            tokio::time::timeout(std::time::Duration::from_secs(2), consume_stream(s, &token, move |_| t.cancel()))
                .await
                .expect("cancel must interrupt a hanging stream")
                .unwrap();
        let StreamOutcome::Cancelled(reply) = out else { panic!("expected cancel") };
        assert_eq!(reply.content, "Częściowa");
    }

    fn sse_reasoning(text: &str) -> Result<Vec<u8>, String> {
        Ok(format!("data: {}\n\n", serde_json::json!({"choices": [{"delta": {"reasoning_content": text}}]}))
            .into_bytes())
    }

    #[tokio::test]
    async fn consume_stream_separates_reasoning_field_and_think_tags() {
        use futures_util::stream;
        let chunks = vec![
            sse_reasoning("Sprawdzam "),
            sse_reasoning("plan."),
            sse_chunk("<think>i jeszcze</think>\n\n"),
            sse_chunk("Odpowiedź"),
            Ok(b"data: [DONE]\n\n".to_vec()),
        ];
        let mut seen = Vec::new();
        let out = consume_stream(stream::iter(chunks), &CancelToken::new(), |p| seen.push(p.clone())).await.unwrap();
        let StreamOutcome::Completed(reply) = out else { panic!("expected completion") };
        assert_eq!(reply.content, "Odpowiedź");
        assert_eq!(reply.reasoning, "Sprawdzam plan.i jeszcze");
        assert!(reply.reasoning_ms.is_some());
        assert!(seen.contains(&Piece::Reasoning("Sprawdzam ".into())));
        assert_eq!(seen.last(), Some(&Piece::Content("Odpowiedź".into())));
    }

    #[tokio::test]
    async fn a_broken_connection_keeps_the_text_that_arrived() {
        use futures_util::stream;
        let chunks = vec![sse_chunk("Pół odpo"), Err("reset".to_string())];
        let out = consume_stream(stream::iter(chunks), &CancelToken::new(), |_| {}).await.unwrap();
        let StreamOutcome::Broken(reply, why) = out else { panic!("{out:?}") };
        assert_eq!((reply.content.as_str(), why), ("Pół odpo", tr!("stream.broken")));

        let nothing = vec![Err::<Vec<u8>, _>("reset".to_string())];
        let err = consume_stream(stream::iter(nothing), &CancelToken::new(), |_| {}).await.unwrap_err();
        assert_eq!(err, tr!("stream.broken"));
    }

    #[tokio::test]
    async fn a_server_error_mid_reply_keeps_the_text_that_arrived() {
        use futures_util::stream;
        let chunks = vec![sse_chunk("Pół"), sse_json(serde_json::json!({"error": {"message": "CUDA OOM"}}))];
        let out = consume_stream(stream::iter(chunks), &CancelToken::new(), |_| {}).await.unwrap();
        let StreamOutcome::Broken(reply, why) = out else { panic!("{out:?}") };
        assert_eq!(reply.content, "Pół");
        assert!(why.contains("CUDA OOM"), "{why}");
    }

    #[tokio::test]
    async fn a_stream_that_ends_without_an_end_signal_is_cut() {
        use futures_util::stream;
        let out = consume_stream(stream::iter(vec![sse_chunk("Pół")]), &CancelToken::new(), |_| {}).await.unwrap();
        assert!(matches!(&out, StreamOutcome::Broken(r, why) if r.content == "Pół" && *why == tr!("stream.cut")));
    }

    #[tokio::test]
    async fn the_last_event_counts_even_without_a_blank_line() {
        use futures_util::stream;
        let last = serde_json::json!({"choices": [{"delta": {"content": " kota"}, "finish_reason": "stop"}]});
        let chunks = vec![sse_chunk("Ala ma"), Ok(format!("data: {last}").into_bytes())];
        let out = consume_stream(stream::iter(chunks), &CancelToken::new(), |_| {}).await.unwrap();
        assert!(matches!(&out, StreamOutcome::Completed(r) if r.content == "Ala ma kota"), "{out:?}");
    }

    #[tokio::test]
    async fn an_empty_error_field_is_not_an_error() {
        use futures_util::stream;
        let part = |text: &str, end: serde_json::Value| {
            sse_json(
                serde_json::json!({"error": null, "choices": [{"delta": {"content": text}, "finish_reason": end}]}),
            )
        };
        let chunks = vec![part("Ala ", serde_json::Value::Null), part("ma kota", "stop".into())];
        let out = consume_stream(stream::iter(chunks), &CancelToken::new(), |_| {}).await.unwrap();
        assert!(matches!(&out, StreamOutcome::Completed(r) if r.content == "Ala ma kota"), "{out:?}");
    }

    #[tokio::test]
    async fn parallel_calls_under_one_index_stay_separate() {
        use futures_util::stream;
        use serde_json::json;
        let call = |v: serde_json::Value| sse_json(json!({"choices": [{"delta": {"tool_calls": [v]}}]}));
        let chunks = vec![
            call(json!({"index": 0, "id": "a", "function": {"name": "read_file", "arguments": "{\"path\":"}})),
            call(json!({"index": 0, "id": "a", "function": {"arguments": "\"x\"}"}})),
            call(json!({"index": 0, "id": "b", "function": {"name": "list_directory", "arguments": "{\"path\":"}})),
            call(json!({"index": 0, "function": {"arguments": "\"y\"}"}})),
            sse_json(json!({"choices": [{"delta": {}, "finish_reason": "tool_calls"}]})),
        ];
        let StreamOutcome::Completed(reply) =
            consume_stream(stream::iter(chunks), &CancelToken::new(), |_| {}).await.unwrap()
        else {
            panic!()
        };
        let got: Vec<_> = reply.tool_calls.iter().map(|c| (&*c.id, &*c.name, &*c.arguments)).collect();
        assert_eq!(got, [("a", "read_file", r#"{"path":"x"}"#), ("b", "list_directory", r#"{"path":"y"}"#)]);
    }

    fn sse_json(v: serde_json::Value) -> Result<Vec<u8>, String> {
        Ok(format!("data: {v}\n\n").into_bytes())
    }

    #[tokio::test]
    async fn consume_stream_assembles_tool_calls_from_deltas() {
        use futures_util::stream;
        use serde_json::json;
        let call = |v: serde_json::Value| sse_json(json!({"choices": [{"delta": {"tool_calls": [v]}}]}));
        let chunks = vec![
            sse_json(json!({"choices": [{"delta": {"content": "Sprawdzę plik."}}]})),
            call(json!({"index": 0, "id": "call_1", "type": "function",
                        "function": {"name": "read_file", "arguments": ""}})),
            call(json!({"index": 0, "function": {"arguments": "{\"path\":"}})),
            call(json!({"index": 0, "function": {"arguments": "\"a.txt\"}"}})),
            call(json!({"index": 1, "id": "call_2", "function": {"name": "get_local_time", "arguments": "{}"}})),
            sse_json(json!({"choices": [{"delta": {}, "finish_reason": "tool_calls"}]})),
        ];
        let out = consume_stream(stream::iter(chunks), &CancelToken::new(), |_| {}).await.unwrap();
        let StreamOutcome::Completed(reply) = out else { panic!("expected completion") };
        assert_eq!(reply.content, "Sprawdzę plik.");
        assert_eq!(
            reply.tool_calls,
            vec![
                ToolCall { id: "call_1".into(), name: "read_file".into(), arguments: "{\"path\":\"a.txt\"}".into() },
                ToolCall { id: "call_2".into(), name: "get_local_time".into(), arguments: "{}".into() },
            ]
        );
    }

    #[tokio::test]
    async fn a_json_error_body_instead_of_sse_is_an_error() {
        use futures_util::stream;
        let body = br#"{"error":"Unexpected endpoint or method. (POST /chat/completions). Returning 200 anyway"}"#;
        let err = consume_stream(stream::iter(vec![Ok::<_, String>(body.to_vec())]), &CancelToken::new(), |_| {})
            .await
            .unwrap_err();
        assert!(err.contains("Unexpected endpoint"), "{err}");
    }

    #[tokio::test]
    async fn an_error_event_in_the_stream_is_an_error() {
        use futures_util::stream;
        let chunks = vec![sse_json(serde_json::json!({"error": {"message": "Model is not loaded"}}))];
        let err = consume_stream(stream::iter(chunks), &CancelToken::new(), |_| {}).await.unwrap_err();
        assert!(err.contains("Model is not loaded"), "{err}");
    }

    #[tokio::test]
    async fn an_empty_response_is_an_error_not_a_blank_reply() {
        use futures_util::stream;
        let err = consume_stream(stream::iter(Vec::<Result<Vec<u8>, String>>::new()), &CancelToken::new(), |_| {})
            .await
            .unwrap_err();
        assert!(err.contains("nie zwrócił"), "{err}");
    }
}
