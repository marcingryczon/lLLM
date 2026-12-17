//! Windows notifications while the window is in the background (`settings.notifications`):
//! a reply is ready, or the agent waits for approval.

use tauri::{AppHandle, Manager};

/// Longest answer excerpt in a notification (Windows cuts long toasts anyway).
pub const BODY_CHARS: usize = 120;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
}

/// Only with the switch on and when the user is not looking at the app.
pub fn should_notify(enabled: bool, window_focused: bool) -> bool {
    enabled && !window_focused
}

fn with_session(session: &str, text: &str) -> String {
    match (session.trim(), text.trim()) {
        ("", t) => t.to_string(),
        (s, "") => s.to_string(),
        (s, t) => format!("{s} · {t}"),
    }
}

/// The first line of a Markdown answer as plain text, cut to `BODY_CHARS`.
fn excerpt(answer: &str) -> String {
    let line = answer.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let line = line.trim_start_matches(|c: char| matches!(c, '#' | '>' | '-' | '*' | '+') || c.is_whitespace());
    let plain: String = line.chars().filter(|c| !matches!(c, '*' | '`' | '_')).collect();
    let plain = plain.trim();
    if plain.chars().count() <= BODY_CHARS {
        return plain.to_string();
    }
    let cut: String = plain.chars().take(BODY_CHARS).collect();
    format!("{}…", cut.trim_end())
}

pub fn reply_ready(session: &str, answer: &str) -> Notice {
    Notice { title: tr!("notify.reply-ready"), body: with_session(session, &excerpt(answer)) }
}

pub fn approval_needed(session: &str, reason: &str) -> Notice {
    Notice { title: tr!("notify.approval-needed"), body: with_session(session, reason) }
}

/// A scheduled task could not do its work.
pub fn task_failed(task: &str, error: &str) -> Notice {
    Notice { title: tr!("notify.task-failed"), body: with_session(task, &excerpt(error)) }
}

/// The session's title for the notification (empty when unknown).
pub fn session_title(app: &AppHandle, session_id: &str) -> String {
    let st = app.state::<crate::AppState>();
    st.db
        .list_sessions()
        .ok()
        .and_then(|all| all.into_iter().find(|s| s.id == session_id))
        .map(|s| s.title)
        .unwrap_or_default()
}

/// Shows the notice (and flashes the taskbar button) unless the window has focus or the
/// switch is off. Failures are only logged: a notification is never worth an error.
pub fn send(app: &AppHandle, notice: Notice) {
    use tauri_plugin_notification::NotificationExt;
    let enabled = app.state::<crate::AppState>().settings.get().notifications;
    let window = app.get_webview_window("main");
    let focused = window.as_ref().and_then(|w| w.is_focused().ok()).unwrap_or(false);
    if !should_notify(enabled, focused) {
        return;
    }
    if let Some(w) = &window {
        let _ = w.request_user_attention(Some(tauri::UserAttentionType::Informational));
    }
    if let Err(e) = app.notification().builder().title(&notice.title).body(&notice.body).show() {
        log::warn!("notification: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ready_reply_shows_the_session_and_the_start_of_the_answer() {
        let n =
            reply_ready("Refaktoryzacja formularza", "## Gotowe\n\n**Dodałem** walidację pól `email`.\nDruga linia.");
        assert_eq!(n.title, "Odpowiedź gotowa");
        assert_eq!(n.body, "Refaktoryzacja formularza · Gotowe");

        let long = "słowo ".repeat(60);
        let n = reply_ready("S", &long);
        assert!(n.body.chars().count() <= BODY_CHARS + 4 && n.body.ends_with('…'), "{}", n.body);

        assert_eq!(reply_ready("S", "  \n").body, "S", "an empty answer (only tool calls) shows just the session");
        assert_eq!(reply_ready("", "Tak.").body, "Tak.", "no title yet");
    }

    #[test]
    fn a_waiting_agent_says_what_it_wants_to_do() {
        let n = approval_needed("Refaktoryzacja formularza", "Polecenie powłoki: npm test");
        assert_eq!(n.title, "Agent czeka na zgodę");
        assert_eq!(n.body, "Refaktoryzacja formularza · Polecenie powłoki: npm test");
        crate::i18n::with_language("en", || {
            assert_eq!(approval_needed("S", "r").title, "Agent is waiting for approval");
            assert_eq!(reply_ready("S", "r").title, "Reply ready");
        });
    }

    #[test]
    fn only_when_switched_on_and_the_window_is_in_the_background() {
        assert!(should_notify(true, false));
        assert!(!should_notify(true, true), "the user is looking at the app");
        assert!(!should_notify(false, false), "switched off");
    }
}
