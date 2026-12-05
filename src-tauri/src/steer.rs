//! Steering: messages the user sends while an agent run works on a session. The run picks
//! them up between steps (`agent::run_agent`'s `steer`); a message that arrives when no run
//! can take it is refused, so the UI keeps it and sends it as a normal message afterwards.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::sync::LockExt;

#[derive(Default)]
pub struct Steering {
    /// Sessions with an agent run in progress → messages waiting for its next step.
    inbox: Mutex<HashMap<String, Vec<String>>>,
}

impl Steering {
    /// An agent run starts on `session`: it can take messages from now on.
    pub fn begin(&self, session: &str) {
        self.inbox.lock_ok().insert(session.to_string(), Vec::new());
    }

    /// Queues `text` for the running agent; `false` when no run is taking messages.
    pub fn push(&self, session: &str, text: &str) -> bool {
        let text = text.trim();
        match self.inbox.lock_ok().get_mut(session) {
            Some(queue) if !text.is_empty() => {
                queue.push(text.to_string());
                true
            }
            _ => false,
        }
    }

    /// Messages waiting for the run's next step (in the order they were sent).
    pub fn take(&self, session: &str) -> Vec<String> {
        self.inbox.lock_ok().get_mut(session).map(std::mem::take).unwrap_or_default()
    }

    /// The run ended: later messages are refused. Returns what it never took (the UI still
    /// holds those — it removes a message only when told it was taken).
    pub fn end(&self, session: &str) -> Vec<String> {
        self.inbox.lock_ok().remove(session).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_reach_only_a_running_agent_in_order() {
        let s = Steering::default();
        assert!(!s.push("s1", "za wcześnie"), "no run yet");
        s.begin("s1");
        assert!(s.push("s1", " najpierw to "));
        assert!(s.push("s1", "potem to"));
        assert!(!s.push("s1", "   "), "empty text is not a message");
        assert!(!s.push("s2", "inna sesja"));
        assert_eq!(s.take("s1"), ["najpierw to", "potem to"]);
        assert!(s.take("s1").is_empty(), "taken once");
        assert!(s.push("s1", "zostało"));
        assert_eq!(s.end("s1"), ["zostało"]);
        assert!(!s.push("s1", "po końcu"), "the run is over");
        assert!(s.take("s1").is_empty());
    }
}
