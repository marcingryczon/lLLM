//! Separates a model's reasoning ("thinking") from the answer.
//!
//! Servers either send reasoning in a separate delta field (`reasoning_content`
//! / `reasoning`) or inline as `<think>…</think>` inside `content` (Qwen3 & co).
//! The UI shows reasoning in its own block; it is never sent back to the model.

const OPEN: &str = "<think>";
const CLOSE: &str = "</think>";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    Content(String),
    Reasoning(String),
    /// A `</think>` came without `<think>` (the chat template opened it in the prompt):
    /// every `Content` so far, plus this text, was reasoning.
    LateReasoning(String),
}

/// Incremental splitter for streamed `content`. Tags may arrive cut across chunks,
/// so a possible tag prefix at the end of a chunk is held back until the next one.
#[derive(Debug, Default)]
pub struct ThinkSplitter {
    inside: bool,
    /// Any think tag seen; before that a lone `</think>` means "it was reasoning".
    seen_tag: bool,
    pending: String,
    /// Drop the blank lines models put right after `</think>`.
    trim_next_content: bool,
}

impl ThinkSplitter {
    pub fn feed(&mut self, chunk: &str) -> Vec<Piece> {
        let mut text = std::mem::take(&mut self.pending);
        text.push_str(chunk);
        let mut out = Vec::new();
        let mut rest = text.as_str();
        loop {
            if !self.seen_tag {
                let close = rest.find(CLOSE);
                if close.is_some_and(|c| rest.find(OPEN).is_none_or(|o| c < o)) {
                    let c = close.unwrap_or_default();
                    out.push(Piece::LateReasoning(rest[..c].to_string()));
                    rest = &rest[c + CLOSE.len()..];
                    self.seen_tag = true;
                    self.trim_next_content = true;
                    continue;
                }
            }
            let tag = if self.inside { CLOSE } else { OPEN };
            if let Some(i) = rest.find(tag) {
                self.seen_tag = true;
                self.emit(&rest[..i], &mut out);
                rest = &rest[i + tag.len()..];
                self.inside = !self.inside;
                if !self.inside {
                    self.trim_next_content = true;
                }
                continue;
            }
            let mut keep = partial_tag_suffix(rest, tag);
            if !self.seen_tag {
                keep = keep.max(partial_tag_suffix(rest, CLOSE));
            }
            let (now, later) = rest.split_at(rest.len() - keep);
            self.emit(now, &mut out);
            self.pending = later.to_string();
            return out;
        }
    }

    /// Flushes text held back as a possible tag prefix (end of stream).
    pub fn finish(&mut self) -> Vec<Piece> {
        let rest = std::mem::take(&mut self.pending);
        let mut out = Vec::new();
        self.emit(&rest, &mut out);
        out
    }

    fn emit(&mut self, s: &str, out: &mut Vec<Piece>) {
        if s.is_empty() {
            return;
        }
        if self.inside {
            out.push(Piece::Reasoning(s.to_string()));
            return;
        }
        let s = if self.trim_next_content {
            let t = s.trim_start();
            if t.is_empty() {
                return;
            }
            self.trim_next_content = false;
            t
        } else {
            s
        };
        out.push(Piece::Content(s.to_string()));
    }
}

/// Length of the longest suffix of `s` that is a proper prefix of `tag`.
fn partial_tag_suffix(s: &str, tag: &str) -> usize {
    (1..tag.len())
        .rev()
        .find(|&len| {
            len <= s.len() && s.is_char_boundary(s.len() - len) && tag.starts_with(&s[s.len() - len..])
        })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(chunks: &[&str]) -> Vec<Piece> {
        let mut s = ThinkSplitter::default();
        let mut out = Vec::new();
        for c in chunks {
            out.extend(s.feed(c));
        }
        out.extend(s.finish());
        merge(out)
    }

    /// Joins adjacent pieces of the same kind (chunking is not part of the contract).
    fn merge(pieces: Vec<Piece>) -> Vec<Piece> {
        let mut out: Vec<Piece> = Vec::new();
        for p in pieces {
            match (out.last_mut(), p) {
                (Some(Piece::Content(a)), Piece::Content(b)) => a.push_str(&b),
                (Some(Piece::Reasoning(a)), Piece::Reasoning(b)) => a.push_str(&b),
                (Some(Piece::LateReasoning(a)), Piece::Reasoning(b)) => a.push_str(&b),
                (_, p) => out.push(p),
            }
        }
        out
    }

    #[test]
    fn plain_text_is_content() {
        assert_eq!(run(&["Ala ", "ma kota"]), vec![Piece::Content("Ala ma kota".into())]);
    }

    #[test]
    fn think_block_becomes_reasoning_and_leading_newlines_are_dropped() {
        assert_eq!(
            run(&["<think>Sprawdzam plan.</think>\n\nOdpowiedź"]),
            vec![
                Piece::Reasoning("Sprawdzam plan.".into()),
                Piece::Content("Odpowiedź".into())
            ]
        );
    }

    #[test]
    fn tags_split_across_chunks_are_recognised() {
        assert_eq!(
            run(&["<thi", "nk>ab", "c</th", "ink>", "x"]),
            vec![Piece::Reasoning("abc".into()), Piece::Content("x".into())]
        );
    }

    #[test]
    fn a_lone_angle_bracket_is_not_swallowed() {
        assert_eq!(run(&["a <", " b"]), vec![Piece::Content("a < b".into())]);
        assert_eq!(run(&["koniec <thi"]), vec![Piece::Content("koniec <thi".into())]);
    }

    #[test]
    fn a_closing_tag_without_an_opening_one_turns_the_start_into_reasoning() {
        assert_eq!(
            run(&["Najpierw sprawdzę", " dane.</th", "ink>\n\nOdpowiedź"]),
            vec![
                Piece::Content("Najpierw sprawdzę dane.".into()),
                Piece::LateReasoning("".into()),
                Piece::Content("Odpowiedź".into()),
            ]
        );
        assert_eq!(
            run(&["Krótko.</think>Tak"]),
            vec![Piece::LateReasoning("Krótko.".into()), Piece::Content("Tak".into())]
        );
    }

    #[test]
    fn after_a_normal_think_block_a_stray_closing_tag_is_just_text() {
        assert_eq!(
            run(&["<think>a</think>Tag </think> w kodzie"]),
            vec![Piece::Reasoning("a".into()), Piece::Content("Tag </think> w kodzie".into())]
        );
    }

    #[test]
    fn unterminated_think_stays_reasoning() {
        assert_eq!(run(&["<think>urwane"]), vec![Piece::Reasoning("urwane".into())]);
    }
}
