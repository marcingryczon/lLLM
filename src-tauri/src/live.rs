//! Tool cards of the agent reply in progress, per session. They exist only as `agent/tool`
//! events until the run stores its transcript, so a chat pane that was showing another
//! session missed them — including a pending approval the run waits for. Coming back, the
//! pane reads them here (`live_tool_calls`) and shows them again.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::ipc::AgentToolPayload;
use crate::sync::LockExt;

#[derive(Default)]
pub struct LiveCards {
    runs: Mutex<HashMap<String, Vec<AgentToolPayload>>>,
}

impl LiveCards {
    /// An agent run starts on `session`: no cards yet.
    pub fn begin(&self, session: &str) {
        self.runs.lock_ok().insert(session.to_string(), Vec::new());
    }

    /// The latest state of a call (pending → running → done) replaces the earlier one.
    pub fn record(&self, card: &AgentToolPayload) {
        let mut runs = self.runs.lock_ok();
        let Some(cards) = runs.get_mut(&card.session_id) else { return };
        match cards.iter_mut().find(|c| c.call_id == card.call_id) {
            Some(c) => *c = card.clone(),
            None => cards.push(card.clone()),
        }
    }

    /// Cards of the run in progress, in call order; empty when nothing runs.
    pub fn cards(&self, session: &str) -> Vec<AgentToolPayload> {
        self.runs.lock_ok().get(session).cloned().unwrap_or_default()
    }

    /// The run ended: its transcript is stored, the cards come from there now.
    pub fn end(&self, session: &str) {
        self.runs.lock_ok().remove(session);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(session: &str, call: &str, status: &str) -> AgentToolPayload {
        AgentToolPayload {
            session_id: session.into(),
            call_id: call.into(),
            name: "write_file".into(),
            arguments: "{}".into(),
            status: status.into(),
            reason: None,
            output: None,
            duration_ms: None,
            step: 1,
            max_steps: 0,
            preview: None,
        }
    }

    #[test]
    fn keeps_the_latest_state_of_each_call_while_the_run_lasts() {
        let live = LiveCards::default();
        live.record(&card("a", "c0", "running")); // no run: ignored
        assert!(live.cards("a").is_empty());

        live.begin("a");
        live.record(&card("a", "c1", "running"));
        live.record(&card("a", "c1", "done"));
        live.record(&card("a", "c2", "pending"));
        live.record(&card("b", "x", "running")); // another session without a run
        let cards = live.cards("a");
        assert_eq!(
            cards.iter().map(|c| (c.call_id.as_str(), c.status.as_str())).collect::<Vec<_>>(),
            [("c1", "done"), ("c2", "pending")]
        );
        assert!(live.cards("b").is_empty());

        live.end("a");
        assert!(live.cards("a").is_empty());
        live.begin("a");
        assert!(live.cards("a").is_empty(), "a new run starts without the old cards");
    }
}
