//! SSE (text/event-stream) parser for OpenAI-compatible chat completions.
//!
//! Pure state machine: feed raw network chunks (they may split any event at
//! any byte boundary) and receive completed frames. Each frame is a group of
//! fields terminated by a blank line; `data` is the joined `data:` lines.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

#[derive(Debug, Default)]
pub struct SseParser {
    buf: Vec<u8>,
    /// `data:` fields collected for the frame currently being parsed.
    data_lines: Vec<String>,
    /// `event:` field of the frame currently being parsed.
    event_name: Option<String>,
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed a raw network chunk; returns every completed frame in order.
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<SseEvent> {
        self.buf.extend_from_slice(chunk);
        let mut out = Vec::new();
        while let Some(nl) = self.buf.iter().position(|b| *b == b'\n') {
            let line_bytes: Vec<u8> = self.buf.drain(..=nl).collect();
            let line = String::from_utf8_lossy(&line_bytes).trim_end_matches(['\r', '\n']).to_string();

            if line.is_empty() {
                // Blank line = end of frame. A frame with no data field and no
                // event name (e.g. leading server keep-alives) is discarded.
                if self.data_lines.is_empty() && self.event_name.is_none() {
                    continue;
                }
                out.push(SseEvent { event: self.event_name.take(), data: self.data_lines.join("\n") });
                self.data_lines.clear();
            } else if let Some(d) = line.strip_prefix("data:") {
                self.data_lines.push(d.trim().to_string());
            } else if let Some(e) = line.strip_prefix("event:") {
                self.event_name = Some(e.trim().to_string());
            }
            // `id:` lines and `: comment` lines are ignored.
        }
        out
    }

    /// The end of the stream: the last frame, when the server closed without the blank line.
    pub fn finish(&mut self) -> Option<SseEvent> {
        let mut events = self.feed(b"\n\n");
        events.pop()
    }
}

/// True when a frame's data is the OpenAI stream terminator.
pub fn is_done(data: &str) -> bool {
    data.trim() == "[DONE]"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(chunks: &[&[u8]]) -> Vec<SseEvent> {
        let mut p = SseParser::new();
        let mut out = Vec::new();
        for c in chunks {
            out.extend(p.feed(c));
        }
        out
    }

    #[test]
    fn parses_single_data_frame() {
        let evs = parse(&[b"data: {\"ok\":1}\n\n"]);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].data, "{\"ok\":1}");
        assert!(evs[0].event.is_none());
    }

    #[test]
    fn parses_event_name_plus_data() {
        let evs = parse(&[b"event: message\ndata: hi\n\n"]);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].event.as_deref(), Some("message"));
        assert_eq!(evs[0].data, "hi");
    }

    #[test]
    fn handles_byte_split_across_chunks() {
        let evs = parse(&[b"data: he", b"llo\r\n\r\n"]);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].data, "hello");
    }

    #[test]
    fn handles_multiple_frames_in_one_chunk() {
        let payload = "data: {\"a\":1}\n\ndata: {\"b\":2}\n\n";
        let evs = parse(&[payload.as_bytes()]);
        assert_eq!(evs.len(), 2);
        assert_eq!(evs[0].data, "{\"a\":1}");
        assert_eq!(evs[1].data, "{\"b\":2}");
    }

    #[test]
    fn multi_data_lines_are_joined() {
        let evs = parse(&[b"data: one\ndata: two\n\n"]);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].data, "one\ntwo");
    }

    #[test]
    fn ignores_comments_and_unknown_fields() {
        let evs = parse(&[b": keep-alive\nid: 42\ndata: x\n\n"]);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].data, "x");
    }

    #[test]
    fn leading_blank_lines_emit_nothing() {
        let evs = parse(&[b"\n\ndata: x\n\n"]);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].data, "x");
    }

    #[test]
    fn partial_frame_is_not_emitted_until_blank_line() {
        let mut p = SseParser::new();
        assert!(p.feed(b"data: {\"a\":1}\n").is_empty());
        let evs = p.feed(b"\n");
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].data, "{\"a\":1}");
    }

    #[test]
    fn the_last_frame_without_a_blank_line_is_returned_at_the_end() {
        let mut p = SseParser::new();
        assert!(p.feed(b"data: a").is_empty());
        assert_eq!(p.finish().unwrap().data, "a");
        assert_eq!(p.finish(), None);
        assert!(p.feed(b"data: b\n").is_empty());
        assert_eq!(p.finish().unwrap().data, "b");
    }

    #[test]
    fn done_marker_detection() {
        assert!(is_done("[DONE]"));
        assert!(is_done("  [DONE] "));
        assert!(!is_done("data: [DONE]"));
        assert!(!is_done("{}"));
    }
}
