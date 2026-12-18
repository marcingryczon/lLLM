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

    /// Runs `work` unless Stop comes first: `None` when stopped (before or during), and the work
    /// is dropped at once — preparing a question (model list, MCP start, documents) never holds
    /// a Stop back until a slow server answers.
    pub async fn unless_stopped<T>(&self, work: impl std::future::Future<Output = T>) -> Option<T> {
        if self.is_cancelled() {
            return None;
        }
        tokio::select! {
            biased;
            _ = self.cancelled() => None,
            out = work => Some(out),
        }
    }

    fn same_as(&self, other: &CancelToken) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// In-flight replies, one per session.
/// While any of them runs, the computer is asked to stay awake (`awake::system`): a long agent
/// run or a scheduled task should not stop because the laptop went to sleep.
///
/// A reply is registered by `begin` and stays registered until its [`Running`] guard is dropped —
/// when the work really ended, also through an error or an early `?`. Stop only trips the token:
/// the entry (and the power request) lives until the stopped work has wound down.
#[derive(Default)]
pub struct Cancellations(Arc<Shared>);

#[derive(Default)]
struct Shared {
    running: Mutex<HashMap<String, CancelToken>>,
    /// Told `true` when the first reply starts and `false` when the last one ends.
    power: Option<Box<dyn Fn(bool) + Send + Sync>>,
}

impl Shared {
    fn tell_power(&self, on: bool) {
        if let Some(power) = &self.power {
            power(on);
        }
    }
}

/// A registered reply: derefs to its token; dropping it (or `finish`) unregisters the reply.
pub struct Running {
    token: CancelToken,
    session_id: String,
    shared: Arc<Shared>,
}

impl std::ops::Deref for Running {
    type Target = CancelToken;
    fn deref(&self) -> &CancelToken {
        &self.token
    }
}

impl Running {
    /// Says, at a chosen point, that the reply ended (the same as dropping it).
    pub fn finish(self) {}

    /// Ends the reply and keeps its token, for what is decided after the end (was it stopped?).
    pub fn ended(self) -> CancelToken {
        self.token.clone()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let mut running = self.shared.running.lock_ok();
        // A newer reply of the same chat replaced this one: it stays.
        if running.get(&self.session_id).is_some_and(|t| t.same_as(&self.token)) {
            running.remove(&self.session_id);
            if running.is_empty() {
                self.shared.tell_power(false);
            }
        }
    }
}

impl Cancellations {
    pub fn with_power(power: Box<dyn Fn(bool) + Send + Sync>) -> Self {
        Self(Arc::new(Shared { running: Default::default(), power: Some(power) }))
    }

    /// Registers a new reply for `session_id`. A reply still running for the
    /// same session is cancelled — only one may stream at a time.
    pub fn begin(&self, session_id: &str) -> Running {
        let token = CancelToken::new();
        let mut running = self.0.running.lock_ok();
        if running.is_empty() {
            self.0.tell_power(true);
        }
        if let Some(previous) = running.insert(session_id.to_string(), token.clone()) {
            previous.cancel();
        }
        Running { token, session_id: session_id.to_string(), shared: self.0.clone() }
    }

    /// Whether a reply of `session_id` is registered (running or winding down after Stop).
    pub fn is_running(&self, session_id: &str) -> bool {
        self.0.running.lock_ok().contains_key(session_id)
    }

    /// Trips the reply running for `session_id`. Returns `false` when there is none, or when it
    /// was already stopped (a second Stop changes nothing).
    pub fn cancel(&self, session_id: &str) -> bool {
        match self.0.running.lock_ok().get(session_id) {
            Some(token) if !token.is_cancelled() => {
                token.cancel();
                true
            }
            _ => false,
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
    fn a_chat_counts_as_running_until_its_work_really_ends() {
        let (reg, _) = watched();
        assert!(!reg.is_running("a"));
        let a = reg.begin("a");
        assert!(reg.cancel("a"));
        assert!(reg.is_running("a"), "stopped but still winding down");
        a.finish();
        assert!(!reg.is_running("a"));
    }

    #[test]
    fn the_computer_stays_awake_while_any_reply_runs() {
        let (replies, said) = watched();
        let a = replies.begin("a");
        let b = replies.begin("b");
        assert_eq!(*said.lock().unwrap(), [true], "once, with the first reply");
        drop(a);
        assert_eq!(*said.lock().unwrap(), [true], "another one still runs");
        drop(b);
        assert_eq!(*said.lock().unwrap(), [true, false], "may sleep again");
    }

    #[test]
    fn stopping_the_last_reply_lets_the_computer_sleep_once_it_ends() {
        // Probe `stop_last` of the 1.6.5 review: Stop used to drop the entry, so the end was not seen.
        let (replies, said) = watched();
        let a = replies.begin("a");
        assert!(replies.cancel("a"));
        assert_eq!(*said.lock().unwrap(), [true], "still winding down");
        drop(a);
        assert_eq!(*said.lock().unwrap(), [true, false]);
    }

    #[test]
    fn two_chats_stopped_one_after_the_other_switch_power_exactly_twice() {
        let (replies, said) = watched();
        let a = replies.begin("a");
        let b = replies.begin("b");
        assert!(replies.cancel("a"));
        drop(a);
        assert!(replies.cancel("b"));
        drop(b);
        assert_eq!(*said.lock().unwrap(), [true, false]);
    }

    #[test]
    fn a_second_stop_is_not_a_second_cancellation() {
        let (replies, said) = watched();
        let a = replies.begin("a");
        assert!(replies.cancel("a"));
        assert!(!replies.cancel("a"), "already stopping");
        drop(a);
        assert!(!replies.cancel("a"), "nothing running");
        assert_eq!(*said.lock().unwrap(), [true, false]);
    }

    #[test]
    fn a_reply_that_ends_with_an_error_still_unregisters() {
        fn fails(replies: &Cancellations) -> Result<(), String> {
            let _running = replies.begin("a");
            Err("the model is gone".into())
        }
        let (replies, said) = watched();
        assert!(fails(&replies).is_err());
        assert_eq!(*said.lock().unwrap(), [true, false]);
        assert!(!replies.cancel("a"));
    }

    #[test]
    fn a_reply_replaced_in_its_chat_keeps_the_computer_awake() {
        let (replies, said) = watched();
        let old = replies.begin("a");
        let new = replies.begin("a");
        assert!(old.is_cancelled());
        drop(old);
        assert_eq!(*said.lock().unwrap(), [true]);
        assert!(replies.cancel("a"), "the end of the old one left the new one registered");
        assert!(new.is_cancelled());
        drop(new);
        assert_eq!(*said.lock().unwrap(), [true, false]);
    }

    #[test]
    fn stop_of_a_closed_chat_ends_its_reply_and_power_follows_the_end() {
        let (replies, said) = watched();
        let a = replies.begin("a");
        let token = a.clone();
        // delete_session: every removed chat is stopped.
        assert!(replies.cancel("a"));
        assert!(token.is_cancelled());
        drop(a);
        assert_eq!(*said.lock().unwrap(), [true, false]);
    }

    #[test]
    fn finish_says_when_the_reply_ended() {
        let (replies, said) = watched();
        let a = replies.begin("a");
        a.finish();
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
    fn finish_unregisters_the_reply() {
        let c = Cancellations::default();
        let token = c.begin("s1");
        let kept = token.clone();
        drop(token);
        assert!(!c.cancel("s1"));
        assert!(!kept.is_cancelled());
    }

    #[tokio::test]
    async fn work_before_the_request_ends_at_once_on_stop() {
        let token = CancelToken::new();
        let stopper = token.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            stopper.cancel();
        });
        // Waits for a server that never answers: Stop must not wait with it.
        let never = std::future::pending::<u32>();
        let got = tokio::time::timeout(std::time::Duration::from_secs(5), token.unless_stopped(never)).await;
        assert_eq!(got.expect("Stop ends the wait"), None);
        let fresh = CancelToken::new();
        assert_eq!(fresh.unless_stopped(async { 7 }).await, Some(7));
        assert_eq!(token.unless_stopped(async { 7 }).await, None, "stopped before: nothing runs");
    }
}
