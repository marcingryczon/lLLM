//! Cancellation of in-flight chat replies (the UI "Zatrzymaj" button / Esc).
//!
//! Each running reply registers a [`CancelToken`] under its session id;
//! `cancel_chat` trips it and the streaming loop stops at the next await.

use crate::sync::LockExt;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

#[derive(Default)]
struct Inner {
    cancelled: AtomicBool,
    notify: Notify,
}

/// Cheap to clone; all clones observe the same cancellation.
#[derive(Clone, Default)]
pub struct CancelToken(Arc<Inner>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::SeqCst);
        self.0.notify.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::SeqCst)
    }

    /// Resolves once [`cancel`](Self::cancel) has been called (immediately if it already was).
    pub async fn cancelled(&self) {
        loop {
            // Registered before the flag check, so a cancel in between is not lost.
            let notified = self.0.notify.notified();
            if self.is_cancelled() {
                return;
            }
            notified.await;
        }
    }

    fn same_as(&self, other: &CancelToken) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// In-flight replies, one per session.
/// While any of them runs, the computer is asked to stay awake (`awake::system`): a long agent
/// run or a scheduled task should not stop because the laptop went to sleep.
#[derive(Default)]
pub struct Cancellations {
    running: Mutex<HashMap<String, CancelToken>>,
    /// Told `true` when the first reply starts and `false` when the last one ends.
    power: Option<Box<dyn Fn(bool) + Send + Sync>>,
}

impl Cancellations {
    pub fn with_power(power: Box<dyn Fn(bool) + Send + Sync>) -> Self {
        Self { running: Default::default(), power: Some(power) }
    }

    fn tell_power(&self, on: bool) {
        if let Some(power) = &self.power {
            power(on);
        }
    }

    /// Registers a new reply for `session_id`. A reply still running for the
    /// same session is cancelled — only one may stream at a time.
    pub fn begin(&self, session_id: &str) -> CancelToken {
        let token = CancelToken::new();
        let mut running = self.running.lock_ok();
        if running.is_empty() {
            self.tell_power(true);
        }
        if let Some(previous) = running.insert(session_id.to_string(), token.clone()) {
            previous.cancel();
        }
        token
    }

    /// Trips the reply running for `session_id`. Returns `false` when there is none.
    pub fn cancel(&self, session_id: &str) -> bool {
        match self.running.lock_ok().remove(session_id) {
            Some(token) => {
                token.cancel();
                true
            }
            None => false,
        }
    }

    /// Unregisters `token` once its reply ended (no-op if a newer reply replaced it).
    pub fn finish(&self, session_id: &str, token: &CancelToken) {
        let mut running = self.running.lock_ok();
        if running.get(session_id).is_some_and(|t| t.same_as(token)) {
            running.remove(session_id);
            if running.is_empty() {
                self.tell_power(false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// What the computer was told: true = stay awake.
    fn watched() -> (Cancellations, Arc<Mutex<Vec<bool>>>) {
        let said = Arc::new(Mutex::new(Vec::new()));
        let log = said.clone();
        (Cancellations::with_power(Box::new(move |on| log.lock().unwrap().push(on))), said)
    }

    #[test]
    fn the_computer_stays_awake_while_any_reply_runs() {
        let (replies, said) = watched();
        let a = replies.begin("a");
        let b = replies.begin("b");
        assert_eq!(*said.lock().unwrap(), [true], "once, with the first reply");
        replies.finish("a", &a);
        assert_eq!(*said.lock().unwrap(), [true], "another one still runs");
        replies.finish("b", &b);
        assert_eq!(*said.lock().unwrap(), [true, false], "may sleep again");
    }

    #[test]
    fn a_reply_replaced_in_its_chat_keeps_the_computer_awake() {
        let (replies, said) = watched();
        let old = replies.begin("a");
        let new = replies.begin("a");
        replies.finish("a", &old);
        assert_eq!(*said.lock().unwrap(), [true]);
        replies.finish("a", &new);
        assert_eq!(*said.lock().unwrap(), [true, false]);
    }

    #[tokio::test]
    async fn cancelled_resolves_after_cancel_from_another_task() {
        let token = CancelToken::new();
        let t2 = token.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(10)).await;
            t2.cancel();
        });
        tokio::time::timeout(Duration::from_secs(2), token.cancelled())
            .await
            .expect("cancelled() must resolve after cancel()");
        assert!(token.is_cancelled());
    }

    #[tokio::test]
    async fn cancelled_resolves_immediately_when_already_cancelled() {
        let token = CancelToken::new();
        token.cancel();
        tokio::time::timeout(Duration::from_millis(100), token.cancelled()).await.unwrap();
    }

    #[test]
    fn cancel_trips_the_running_reply_once() {
        let c = Cancellations::default();
        let token = c.begin("s1");
        assert!(c.cancel("s1"));
        assert!(token.is_cancelled());
        assert!(!c.cancel("s1"), "nothing left to cancel");
        assert!(!c.cancel("other"));
    }

    #[test]
    fn begin_on_a_busy_session_cancels_the_previous_reply() {
        let c = Cancellations::default();
        let first = c.begin("s1");
        let second = c.begin("s1");
        assert!(first.is_cancelled());
        assert!(!second.is_cancelled());
    }

    #[test]
    fn finish_of_a_replaced_reply_keeps_the_newer_one() {
        let c = Cancellations::default();
        let first = c.begin("s1");
        let second = c.begin("s1");
        c.finish("s1", &first);
        assert!(c.cancel("s1"));
        assert!(second.is_cancelled());
    }

    #[test]
    fn finish_unregisters_the_reply() {
        let c = Cancellations::default();
        let token = c.begin("s1");
        c.finish("s1", &token);
        assert!(!c.cancel("s1"));
        assert!(!token.is_cancelled());
    }
}
