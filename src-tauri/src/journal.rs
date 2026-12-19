//! The agent's journal: every step of a reply in progress is written down at once (`agent_journal`),
//! so a reply cut short by closing the app (or a crash) is not lost. A reply that ends the usual way
//! stores its transcript and clears the journal; what is left in it at the next start is turned
//! into messages (`Db::recover_interrupted`): the steps that ran, a result for every call that had
//! none, a note that the reply was interrupted, and the reply's file changes (its checkpoint) —
//! nothing is run again.

use crate::db::{Db, RusqliteError};
use crate::stream::ReplyStats;
use rusqlite::params;
use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS agent_journal (
    checkpoint_id TEXT NOT NULL,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    model TEXT NOT NULL,
    seq INTEGER NOT NULL,
    row TEXT NOT NULL,
    PRIMARY KEY (checkpoint_id, seq)
);
"#;

/// One message of an agent run as it is stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PersistRow {
    pub role: String,
    pub content: String,
    pub tool_calls: Option<String>,
    pub tool_call_id: Option<String>,
    pub tool_name: Option<String>,
    pub is_error: bool,
    pub reasoning: String,
    pub reasoning_ms: Option<i64>,
    pub cancelled: bool,
    pub stats: ReplyStats,
}

fn err(e: impl std::fmt::Display) -> RusqliteError {
    RusqliteError(e.to_string())
}

/// Stores the rows of a run in order; the reply's last assistant message gets its checkpoint (when
/// files changed). Returns the id of that message.
pub fn store_rows(
    db: &Db,
    session_id: &str,
    model: &str,
    rows: &[PersistRow],
    checkpoint_id: &str,
) -> Result<Option<i64>, String> {
    let mut last_assistant = None;
    for row in rows {
        let stored = db
            .add_message(
                session_id,
                &row.role,
                &row.content,
                row.tool_calls.as_deref(),
                row.tool_call_id.as_deref(),
                row.tool_name.as_deref(),
                row.is_error,
            )
            .map_err(|e| e.0)?;
        if row.role == "assistant" {
            db.set_model(stored.id, model).map_err(|e| e.0)?;
            last_assistant = Some(stored.id);
        }
        if !row.reasoning.is_empty() {
            db.set_reasoning(stored.id, &row.reasoning, row.reasoning_ms).map_err(|e| e.0)?;
        }
        if row.cancelled {
            db.mark_cancelled(stored.id).map_err(|e| e.0)?;
        }
        if !row.stats.is_empty() {
            db.set_stats(stored.id, &row.stats).map_err(|e| e.0)?;
        }
    }
    if let (Some(id), true) = (last_assistant, db.checkpoint_exists(checkpoint_id)) {
        db.set_message_checkpoint(id, checkpoint_id).map_err(|e| e.0)?;
    }
    Ok(last_assistant)
}

/// Ids of the calls in `rows` that never got a result (the app closed while they ran or waited).
fn unanswered(rows: &[PersistRow]) -> Vec<(String, String)> {
    let mut open: Vec<(String, String)> = Vec::new();
    for row in rows {
        match row.role.as_str() {
            "assistant" => {
                let calls: serde_json::Value =
                    row.tool_calls.as_deref().and_then(|c| serde_json::from_str(c).ok()).unwrap_or_default();
                for call in calls.as_array().into_iter().flatten() {
                    let id = call["id"].as_str().unwrap_or_default().to_string();
                    let name = call["function"]["name"].as_str().unwrap_or_default().to_string();
                    open.push((id, name));
                }
            }
            "tool" => open.retain(|(id, _)| Some(id.as_str()) != row.tool_call_id.as_deref()),
            _ => {}
        }
    }
    open
}

impl Db {
    /// Writes (or rewrites) step `seq` of the reply with `checkpoint_id`; `None` = that step is
    /// not stored (an empty turn).
    pub fn journal_put(
        &self,
        session_id: &str,
        checkpoint_id: &str,
        model: &str,
        seq: usize,
        row: Option<&PersistRow>,
    ) -> Result<(), RusqliteError> {
        let conn = self.conn();
        match row {
            Some(row) => conn.execute(
                "INSERT INTO agent_journal (checkpoint_id, session_id, model, seq, row) VALUES (?1,?2,?3,?4,?5)
                 ON CONFLICT (checkpoint_id, seq) DO UPDATE SET row = excluded.row",
                params![checkpoint_id, session_id, model, seq as i64, serde_json::to_string(row).map_err(err)?],
            ),
            None => conn.execute(
                "DELETE FROM agent_journal WHERE checkpoint_id = ?1 AND seq = ?2",
                params![checkpoint_id, seq as i64],
            ),
        }
        .map(|_| ())
        .map_err(err)
    }

    /// The reply was stored the usual way: its journal goes.
    pub fn journal_end(&self, checkpoint_id: &str) -> Result<(), RusqliteError> {
        self.conn()
            .execute("DELETE FROM agent_journal WHERE checkpoint_id = ?1", [checkpoint_id])
            .map(|_| ())
            .map_err(err)
    }

    /// At start: replies the app did not finish become messages (see the module note). Returns the
    /// sessions they belong to.
    pub fn recover_interrupted(&self) -> Result<Vec<String>, RusqliteError> {
        let runs: Vec<(String, String, String)> = {
            let conn = self.conn();
            let mut stmt = conn
                .prepare(
                    "SELECT checkpoint_id, session_id, model FROM agent_journal
                     GROUP BY checkpoint_id ORDER BY MIN(rowid)",
                )
                .map_err(err)?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(err)?;
            rows.collect::<Result<_, _>>().map_err(err)?
        };
        let mut sessions = Vec::new();
        for (checkpoint_id, session_id, model) in runs {
            let mut rows: Vec<PersistRow> = {
                let conn = self.conn();
                let mut stmt =
                    conn.prepare("SELECT row FROM agent_journal WHERE checkpoint_id = ?1 ORDER BY seq").map_err(err)?;
                let rows = stmt.query_map([&checkpoint_id], |r| r.get::<_, String>(0)).map_err(err)?;
                rows.flatten().filter_map(|json| serde_json::from_str(&json).ok()).collect()
            };
            for (id, name) in unanswered(&rows) {
                rows.push(PersistRow {
                    role: "tool".into(),
                    content: tr!("journal.call-interrupted"),
                    tool_calls: None,
                    tool_call_id: Some(id),
                    tool_name: Some(name),
                    is_error: true,
                    reasoning: String::new(),
                    reasoning_ms: None,
                    cancelled: false,
                    stats: ReplyStats::default(),
                });
            }
            rows.push(PersistRow {
                role: "assistant".into(),
                content: tr!("journal.interrupted"),
                tool_calls: None,
                tool_call_id: None,
                tool_name: None,
                is_error: false,
                reasoning: String::new(),
                reasoning_ms: None,
                cancelled: true,
                stats: ReplyStats::default(),
            });
            store_rows(self, &session_id, &model, &rows, &checkpoint_id).map_err(RusqliteError)?;
            self.journal_end(&checkpoint_id)?;
            log::info!("an interrupted agent reply in {session_id} was recovered ({} messages)", rows.len());
            if !sessions.contains(&session_id) {
                sessions.push(session_id);
            }
        }
        Ok(sessions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(role: &str, content: &str) -> PersistRow {
        PersistRow {
            role: role.into(),
            content: content.into(),
            tool_calls: None,
            tool_call_id: None,
            tool_name: None,
            is_error: false,
            reasoning: String::new(),
            reasoning_ms: None,
            cancelled: false,
            stats: ReplyStats::default(),
        }
    }

    fn call(id: &str, name: &str, args: &str) -> PersistRow {
        let calls = serde_json::json!([{"id": id, "type": "function", "function": {"name": name, "arguments": args}}]);
        PersistRow { tool_calls: Some(calls.to_string()), ..row("assistant", "") }
    }

    fn result(id: &str, name: &str, text: &str) -> PersistRow {
        PersistRow { tool_call_id: Some(id.into()), tool_name: Some(name.into()), ..row("tool", text) }
    }

    /// The app closes after the agent wrote a file and before its answer: at the next start the
    /// chat shows what ran, the change can be seen and undone, and nothing runs again.
    #[test]
    fn a_reply_cut_by_closing_the_app_comes_back_with_its_file_changes() {
        let tmp = tempfile::TempDir::new().unwrap();
        let db = Db::open(&tmp.path().join("lLLM.db")).unwrap();
        let s = db.create_session("x").unwrap().id;
        db.add_message(&s, "user", "Popraw plik", None, None, None, false).unwrap();
        let file = tmp.path().join("a.txt");
        std::fs::write(&file, "stare").unwrap();

        // The run, as agent_job writes it down step by step.
        let cp = "cp-1";
        db.journal_put(&s, cp, "gemma", 0, Some(&call("c1", "write_file", r#"{"path":"a.txt"}"#))).unwrap();
        db.backup_file(&s, cp, &file).unwrap();
        std::fs::write(&file, "nowe").unwrap();
        db.record_after(cp, &file).unwrap();
        db.journal_put(&s, cp, "gemma", 1, Some(&result("c1", "write_file", "zapisano"))).unwrap();
        db.journal_put(&s, cp, "gemma", 2, Some(&call("c2", "run_command", r#"{"command":"npm test"}"#))).unwrap();
        // … and the process ends here (the second call never got a result).
        drop(db);

        let db = Db::open(&tmp.path().join("lLLM.db")).unwrap();
        assert_eq!(db.recover_interrupted().unwrap(), std::slice::from_ref(&s));
        let msgs = db.messages_of(&s).unwrap();
        let roles: Vec<&str> = msgs.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(roles, ["user", "assistant", "tool", "assistant", "tool", "assistant"]);
        assert_eq!(msgs[2].content, "zapisano");
        assert_eq!(msgs[4].tool_call_id.as_deref(), Some("c2"), "every call has a result: the history stays valid");
        assert!(msgs[4].is_error != 0 && msgs[4].content == tr!("journal.call-interrupted"));
        let last = msgs.last().unwrap();
        assert_eq!(last.content, tr!("journal.interrupted"));
        assert_eq!(last.model.as_deref(), Some("gemma"));
        // The change made before closing can be seen and undone from that reply.
        let checkpoint = last.checkpoint.as_ref().expect("the reply's file changes");
        let changes = db.checkpoint_changes(&s, &checkpoint.id).unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "nowe", "nothing was undone or run again");

        // Done once: the next start finds nothing.
        assert!(db.recover_interrupted().unwrap().is_empty());
        assert_eq!(db.messages_of(&s).unwrap().len(), msgs.len());
    }

    #[test]
    fn a_reply_that_ends_the_usual_way_leaves_no_journal() {
        let db = Db::in_memory().unwrap();
        let s = db.create_session("x").unwrap().id;
        db.journal_put(&s, "cp", "m", 0, Some(&call("c1", "read_file", "{}"))).unwrap();
        db.journal_put(&s, "cp", "m", 0, Some(&row("assistant", "rewritten"))).unwrap();
        db.journal_put(&s, "cp", "m", 1, None).unwrap();
        db.journal_end("cp").unwrap();
        assert!(db.recover_interrupted().unwrap().is_empty());
        assert!(db.messages_of(&s).unwrap().is_empty());
    }

    #[test]
    fn a_deleted_chat_takes_its_journal_along() {
        let db = Db::in_memory().unwrap();
        let s = db.create_session("x").unwrap().id;
        db.journal_put(&s, "cp", "m", 0, Some(&row("assistant", "a"))).unwrap();
        db.delete_session(&s).unwrap();
        assert!(db.recover_interrupted().unwrap().is_empty());
    }
}
