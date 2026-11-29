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
}

/// Accumulates pieces into a [`Reply`] and times the reasoning phase.
#[derive(Default)]
struct ReplyBuilder {
    reply: Reply,
    reasoning_started: Option<Instant>,
}

impl ReplyBuilder {
    fn push(&mut self, piece: &Piece) {
        match piece {
            Piece::Reasoning(r) => {
                self.reasoning_started.get_or_insert_with(Instant::now);
                self.reply.reasoning.push_str(r);
            }
            Piece::Content(c) => {
                self.stop_reasoning_clock();
                self.reply.content.push_str(c);
            }
        }
    }

    /// Merges one `delta.tool_calls[]` entry; arguments arrive in fragments.
    fn push_tool_delta(&mut self, position: usize, v: &serde_json::Value) {
        let index = v["index"].as_u64().map_or(position, |i| i as usize);
        let calls = &mut self.reply.tool_calls;
        if calls.len() <= index {
            calls.resize_with(index + 1, ToolCall::default);
        }
        let call = &mut calls[index];
        if let Some(id) = v["id"].as_str().filter(|s| !s.is_empty()) {
            call.id = id.to_string();
        }
        if let Some(name) = v["function"]["name"].as_str() {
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
        self.reply.reasoning = self.reply.reasoning.trim().to_string();
        self.reply
    }
}

/// Reads an SSE body of `/chat/completions`, calling `on_piece` for every
/// answer or reasoning fragment, until the stream ends or `cancel` is tripped.
pub async fn consume_stream<S, B, E>(
    stream: S,
    cancel: &CancelToken,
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
    let mut builder = ReplyBuilder::default();
    // Without a single SSE event the body is probably an error document.
    let mut saw_event = false;
    let mut head: Vec<u8> = Vec::new();
    let mut emit = |piece: Piece, builder: &mut ReplyBuilder| {
        builder.push(&piece);
        on_piece(&piece);
    };
    let cancelled = loop {
        let chunk = tokio::select! {
            biased;
            _ = cancel.cancelled() => break true,
            next = stream.next() => match next {
                Some(chunk) => chunk.map_err(|e| e.to_string())?,
                None => break false,
            },
        };
        if head.len() < 4096 {
            head.extend_from_slice(chunk.as_ref());
        }
        for ev in parser.feed(chunk.as_ref()) {
            if ev.data.is_empty() {
                continue;
            }
            saw_event = true;
            if sse::is_done(&ev.data) {
                continue;
            }
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&ev.data) else {
                continue;
            };
            if v.get("error").is_some() {
                return Err(format!("Serwer zgłosił błąd: {}", crate::client::error_message(&v)));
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
    };
    if !saw_event && !cancelled {
        let body = String::from_utf8_lossy(&head);
        return Err(match serde_json::from_str::<serde_json::Value>(body.trim()) {
            Ok(v) if v.get("error").is_some() => {
                format!("Serwer zgłosił błąd: {}", crate::client::error_message(&v))
            }
            _ => "Serwer nie zwrócił odpowiedzi w formacie strumienia (SSE). Sprawdź adres API — zwykle kończy się na /v1."
                .to_string(),
        });
    }
    for piece in splitter.finish() {
        emit(piece, &mut builder);
    }
    let reply = builder.finish();
    Ok(if cancelled {
        StreamOutcome::Cancelled(reply)
    } else {
        StreamOutcome::Completed(reply)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sse_chunk(text: &str) -> Result<Vec<u8>, String> {
        Ok(format!(
            "data: {}\n\n",
            serde_json::json!({"choices": [{"delta": {"content": text}}]})
        )
        .into_bytes())
    }

    #[tokio::test]
    async fn consume_stream_collects_all_deltas_until_done() {
        use futures_util::stream;
        let chunks = vec![
            sse_chunk("Ala "),
            sse_chunk("ma kota"),
            Ok(b"data: [DONE]\n\n".to_vec()),
        ];
        let mut seen = Vec::new();
        let out = consume_stream(stream::iter(chunks), &CancelToken::new(), |p| {
            seen.push(p.clone())
        })
        .await
        .unwrap();
        let StreamOutcome::Completed(reply) = out else { panic!("expected completion") };
        assert_eq!(reply.content, "Ala ma kota");
        assert_eq!(reply.reasoning, "");
        assert_eq!(reply.reasoning_ms, None);
        assert_eq!(seen, [Piece::Content("Ala ".into()), Piece::Content("ma kota".into())]);
    }

    #[tokio::test]
    async fn consume_stream_stops_on_cancel_and_keeps_partial_text() {
        use futures_util::{stream, StreamExt};
        // After the first chunk the server would hang forever; only cancel ends it.
        let s = stream::iter(vec![sse_chunk("Częściowa")]).chain(stream::pending());
        let token = CancelToken::new();
        let t = token.clone();
        let out = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            consume_stream(s, &token, move |_| t.cancel()),
        )
        .await
        .expect("cancel must interrupt a hanging stream")
        .unwrap();
        let StreamOutcome::Cancelled(reply) = out else { panic!("expected cancel") };
        assert_eq!(reply.content, "Częściowa");
    }

    fn sse_reasoning(text: &str) -> Result<Vec<u8>, String> {
        Ok(format!(
            "data: {}\n\n",
            serde_json::json!({"choices": [{"delta": {"reasoning_content": text}}]})
        )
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
        ];
        let mut seen = Vec::new();
        let out = consume_stream(stream::iter(chunks), &CancelToken::new(), |p| seen.push(p.clone()))
            .await
            .unwrap();
        let StreamOutcome::Completed(reply) = out else { panic!("expected completion") };
        assert_eq!(reply.content, "Odpowiedź");
        assert_eq!(reply.reasoning, "Sprawdzam plan.i jeszcze");
        assert!(reply.reasoning_ms.is_some());
        assert!(seen.contains(&Piece::Reasoning("Sprawdzam ".into())));
        assert_eq!(seen.last(), Some(&Piece::Content("Odpowiedź".into())));
    }

    #[tokio::test]
    async fn consume_stream_reports_transport_errors() {
        use futures_util::stream;
        let chunks = vec![sse_chunk("x"), Err("połączenie zerwane".to_string())];
        let err = consume_stream(stream::iter(chunks), &CancelToken::new(), |_| {})
            .await
            .unwrap_err();
        assert!(err.contains("zerwane"));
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
