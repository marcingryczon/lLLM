//! Versions of the last reply ("‹ 2/3 ›", "Porównaj", "Pokaż wersje obok siebie"). "Ponów" keeps
//! the reply on screen as a version and removes it in one transaction (`rewind_for_retry`);
//! switching versions (`switch_reply_version`) swaps the messages and the session's model in one
//! transaction, so a failed write leaves everything as it was. A question left without a reply
//! (the new one failed, was stopped before any text, or the app closed meanwhile) gets its newest
//! version back (`bring_back_reply`, run when the history is read and no reply runs there), so an
//! answer once given stays reachable. No transaction spans a request to the model.

use crate::db::{now_ms, Db, RusqliteError};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Where the last reply stands among its versions ("‹ 2/3 ›" under it).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VersionInfo {
    /// 1-based position of the reply on screen, by creation time.
    pub index: i64,
    pub count: i64,
}

/// One version of the last reply, for the side-by-side comparison.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ReplyVersion {
    /// 1-based, by creation time (same numbering as `VersionInfo` and `switch_reply_version`).
    pub index: i64,
    /// The version shown in the conversation now.
    pub current: bool,
    pub model: Option<String>,
    /// The final answer (an agent reply's tool steps are only counted).
    pub content: String,
    pub tool_steps: i64,
    pub stats: Option<crate::stream::ReplyStats>,
    pub cancelled: bool,
}

/// Model, answer and stats of one stored reply (`VERSION_COLUMNS` rows as JSON).
fn summarize_version(index: i64, current: bool, rows: &[serde_json::Value]) -> ReplyVersion {
    let assistant: Vec<&serde_json::Value> = rows.iter().filter(|r| r["role"] == "assistant").collect();
    let answer = assistant
        .iter()
        .rev()
        .find(|r| r["content"].as_str().is_some_and(|c| !c.trim().is_empty()))
        .or(assistant.last())
        .copied();
    let int = |r: &serde_json::Value, col: &str| r[col].as_i64();
    let stats = answer
        .map(|r| crate::stream::ReplyStats {
            prompt_tokens: int(r, "prompt_tokens"),
            completion_tokens: int(r, "completion_tokens"),
            first_token_ms: int(r, "first_token_ms"),
            gen_ms: int(r, "gen_ms"),
            hit_limit: int(r, "hit_limit").unwrap_or(0) != 0,
        })
        .filter(|s| !s.is_empty());
    ReplyVersion {
        index,
        current,
        model: answer
            .and_then(|r| r["model"].as_str())
            .or_else(|| assistant.iter().find_map(|r| r["model"].as_str()))
            .map(str::to_string),
        content: answer.and_then(|r| r["content"].as_str()).unwrap_or("").to_string(),
        tool_steps: assistant.iter().filter(|r| !r["tool_calls"].is_null()).count() as i64,
        stats,
        cancelled: answer.is_some_and(|r| int(r, "cancelled").unwrap_or(0) != 0),
    }
}

/// Message columns kept in a reply version (everything but `id` and `session_id`).
const VERSION_COLUMNS: [&str; 17] = [
    "role",
    "content",
    "tool_calls",
    "tool_call_id",
    "tool_name",
    "is_error",
    "timestamp",
    "cancelled",
    "reasoning",
    "reasoning_ms",
    "model",
    "prompt_tokens",
    "completion_tokens",
    "first_token_ms",
    "gen_ms",
    "hit_limit",
    "checkpoint_id",
];

fn sql(e: rusqlite::Error) -> RusqliteError {
    RusqliteError(e.to_string())
}

/// Keeps the reply after `user_message_id` (with its tool exchange) as a version; `false` when
/// there is none.
fn keep_in(conn: &Connection, session_id: &str, user_message_id: i64) -> Result<bool, RusqliteError> {
    let rows = reply_rows(conn, session_id, user_message_id)?;
    let Some(first) = rows.first() else { return Ok(false) };
    let created = first["timestamp"].as_i64().unwrap_or_else(now_ms);
    conn.execute(
        "INSERT INTO reply_versions (session_id, user_message_id, created_at, rows) VALUES (?1, ?2, ?3, ?4)",
        params![session_id, user_message_id, created, serde_json::Value::Array(rows).to_string()],
    )
    .map_err(sql)?;
    Ok(true)
}

/// Puts the stored rows of version `version_id` in place of the messages after `user_id` and
/// removes the version; returns the rows.
fn show_in(
    conn: &Connection,
    session_id: &str,
    user_id: i64,
    version_id: i64,
) -> Result<Vec<serde_json::Value>, RusqliteError> {
    conn.execute("DELETE FROM messages WHERE session_id = ?1 AND id > ?2", params![session_id, user_id])
        .map_err(sql)?;
    let rows: String = conn
        .query_row("SELECT rows FROM reply_versions WHERE id = ?1", params![version_id], |r| r.get(0))
        .map_err(sql)?;
    let rows: Vec<serde_json::Value> = serde_json::from_str(&rows).map_err(|e| RusqliteError(e.to_string()))?;
    let placeholders = (1..=VERSION_COLUMNS.len() + 1).map(|i| format!("?{i}")).collect::<Vec<_>>().join(",");
    let insert = format!("INSERT INTO messages (session_id, {}) VALUES ({placeholders})", VERSION_COLUMNS.join(","));
    for row in &rows {
        let mut values: Vec<rusqlite::types::Value> = vec![session_id.to_string().into()];
        for col in VERSION_COLUMNS {
            values.push(match &row[col] {
                serde_json::Value::Null => rusqlite::types::Value::Null,
                serde_json::Value::Bool(b) => (*b as i64).into(),
                serde_json::Value::Number(n) => n.as_i64().map_or_else(|| n.as_f64().unwrap_or(0.0).into(), Into::into),
                serde_json::Value::String(s) => s.clone().into(),
                other => other.to_string().into(),
            });
        }
        conn.execute(&insert, rusqlite::params_from_iter(values)).map_err(sql)?;
    }
    conn.execute("DELETE FROM reply_versions WHERE id = ?1", params![version_id]).map_err(sql)?;
    Ok(rows)
}

impl Db {
    /// "Ponów": the reply after `user_message_id` becomes a version and every message after the
    /// question goes — both or neither.
    pub fn rewind_for_retry(&self, session_id: &str, user_message_id: i64) -> Result<(), RusqliteError> {
        let mut conn = self.conn();
        let tx = conn.transaction().map_err(sql)?;
        keep_in(&tx, session_id, user_message_id)?;
        crate::db::truncate_in(&tx, session_id, user_message_id)?;
        tx.commit().map_err(sql)
    }

    /// Keeps the reply after `user_message_id` as a version (without removing it).
    #[cfg(test)]
    pub fn keep_reply_as_version(&self, session_id: &str, user_message_id: i64) -> Result<(), RusqliteError> {
        keep_in(&self.conn(), session_id, user_message_id).map(|_| ())
    }

    /// Editing a question: its old replies (and those of later questions) no longer apply.
    pub fn drop_versions_from(&self, session_id: &str, user_message_id: i64) -> Result<(), RusqliteError> {
        self.conn()
            .execute(
                "DELETE FROM reply_versions WHERE session_id = ?1 AND user_message_id >= ?2",
                params![session_id, user_message_id],
            )
            .map_err(sql)?;
        Ok(())
    }

    /// Where the reply on screen stands among the versions; `None` when there is only one or no
    /// reply is on screen (never "0/N").
    pub fn reply_versions(&self, session_id: &str) -> Result<Option<VersionInfo>, RusqliteError> {
        let conn = self.conn();
        let Some((_, items)) = version_items(&conn, session_id)? else { return Ok(None) };
        let Some(at) = items.iter().position(|(id, _)| id.is_none()) else { return Ok(None) };
        if items.len() < 2 {
            return Ok(None);
        }
        Ok(Some(VersionInfo { index: at as i64 + 1, count: items.len() as i64 }))
    }

    /// Every version of the reply to the last question: empty when there is only the one on
    /// screen; stored ones also when none is on screen.
    pub fn reply_version_list(&self, session_id: &str) -> Result<Vec<ReplyVersion>, RusqliteError> {
        let conn = self.conn();
        let Some((user_id, items)) = version_items(&conn, session_id)? else { return Ok(Vec::new()) };
        if items.len() < 2 && items.iter().any(|(id, _)| id.is_none()) {
            return Ok(Vec::new());
        }
        let mut list = Vec::with_capacity(items.len());
        for (i, (version_id, _)) in items.iter().enumerate() {
            let rows = match version_id {
                Some(id) => {
                    let json: String = conn
                        .query_row("SELECT rows FROM reply_versions WHERE id = ?1", params![id], |r| r.get(0))
                        .map_err(sql)?;
                    serde_json::from_str(&json).map_err(|e| RusqliteError(e.to_string()))?
                }
                None => reply_rows(&conn, session_id, user_id)?,
            };
            list.push(summarize_version(i as i64 + 1, version_id.is_none(), &rows));
        }
        Ok(list)
    }

    /// Shows version `index` (1-based) of the last reply; the one on screen is kept as a version.
    /// The session takes that version's model, which is returned (the UI switches to it). One
    /// transaction: a failure leaves the reply, the versions and the model as they were.
    pub fn switch_reply_version(&self, session_id: &str, index: i64) -> Result<Option<String>, RusqliteError> {
        let mut conn = self.conn();
        let tx = conn.transaction().map_err(sql)?;
        let (user_id, items) =
            version_items(&tx, session_id)?.ok_or_else(|| RusqliteError(crate::tr!("db.no-versions")))?;
        let target = usize::try_from(index - 1)
            .ok()
            .and_then(|i| items.get(i))
            .ok_or_else(|| RusqliteError(crate::tr!("db.no-version", index)))?;
        let rows = match target.0 {
            Some(version_id) => {
                keep_in(&tx, session_id, user_id)?;
                show_in(&tx, session_id, user_id, version_id)?
            }
            None => reply_rows(&tx, session_id, user_id)?, // already on screen
        };
        let model = summarize_version(index, true, &rows).model;
        if let Some(m) = &model {
            tx.execute("UPDATE sessions SET model = ?2 WHERE id = ?1", params![session_id, m]).map_err(sql)?;
        }
        tx.commit().map_err(sql)?;
        Ok(model)
    }

    /// The last question has no reply but stored versions: the newest comes back on screen.
    /// Returns whether it did. Call only when no reply runs in the session.
    pub fn bring_back_reply(&self, session_id: &str) -> Result<bool, RusqliteError> {
        let mut conn = self.conn();
        let tx = conn.transaction().map_err(sql)?;
        let Some((user_id, items)) = version_items(&tx, session_id)? else { return Ok(false) };
        if items.iter().any(|(id, _)| id.is_none()) {
            return Ok(false);
        }
        let Some((Some(newest), _)) = items.last() else { return Ok(false) };
        show_in(&tx, session_id, user_id, *newest)?;
        tx.commit().map_err(sql)?;
        Ok(true)
    }
}

/// The messages after `user_message_id` as JSON objects of [`VERSION_COLUMNS`].
fn reply_rows(
    conn: &Connection,
    session_id: &str,
    user_message_id: i64,
) -> Result<Vec<serde_json::Value>, RusqliteError> {
    let sql =
        format!("SELECT {} FROM messages WHERE session_id = ?1 AND id > ?2 ORDER BY id", VERSION_COLUMNS.join(","));
    let mut stmt = conn.prepare(&sql).map_err(|e| RusqliteError(e.to_string()))?;
    let rows = stmt
        .query_map(params![session_id, user_message_id], |r| {
            let mut obj = serde_json::Map::new();
            for (i, col) in VERSION_COLUMNS.iter().enumerate() {
                let v = match r.get_ref(i)? {
                    rusqlite::types::ValueRef::Null => serde_json::Value::Null,
                    rusqlite::types::ValueRef::Integer(n) => n.into(),
                    rusqlite::types::ValueRef::Real(f) => f.into(),
                    rusqlite::types::ValueRef::Text(t) => String::from_utf8_lossy(t).into_owned().into(),
                    rusqlite::types::ValueRef::Blob(_) => serde_json::Value::Null,
                };
                obj.insert(col.to_string(), v);
            }
            Ok(serde_json::Value::Object(obj))
        })
        .map_err(|e| RusqliteError(e.to_string()))?;
    rows.collect::<Result<_, _>>().map_err(|e| RusqliteError(e.to_string()))
}

/// The last question and its reply versions by creation time: `(Some(version id), _)` for a
/// stored one, `(None, _)` for the reply on screen.
type VersionItems = (i64, Vec<(Option<i64>, i64)>);

fn version_items(conn: &Connection, session_id: &str) -> Result<Option<VersionItems>, RusqliteError> {
    let user_id: Option<i64> = conn
        .query_row("SELECT MAX(id) FROM messages WHERE session_id = ?1 AND role = 'user'", params![session_id], |r| {
            r.get(0)
        })
        .map_err(|e| RusqliteError(e.to_string()))?;
    let Some(user_id) = user_id else { return Ok(None) };
    let mut stmt = conn
        .prepare("SELECT id, created_at FROM reply_versions WHERE session_id = ?1 AND user_message_id = ?2")
        .map_err(|e| RusqliteError(e.to_string()))?;
    let mut items: Vec<(Option<i64>, i64)> = stmt
        .query_map(params![session_id, user_id], |r| Ok((Some(r.get::<_, i64>(0)?), r.get::<_, i64>(1)?)))
        .map_err(|e| RusqliteError(e.to_string()))?
        .collect::<Result<_, _>>()
        .map_err(|e| RusqliteError(e.to_string()))?;
    if items.is_empty() {
        return Ok(None);
    }
    let current: Option<i64> = conn
        .query_row(
            "SELECT MIN(timestamp) FROM messages WHERE session_id = ?1 AND id > ?2",
            params![session_id, user_id],
            |r| r.get(0),
        )
        .map_err(|e| RusqliteError(e.to_string()))?;
    if let Some(created) = current {
        items.push((None, created));
    }
    // Same time: stored versions by id, the reply on screen after them.
    items.sort_by_key(|(id, created)| (*created, id.unwrap_or(i64::MAX)));
    Ok(Some((user_id, items)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contents(db: &Db, s: &str) -> Vec<String> {
        db.messages_of(s).unwrap().into_iter().map(|m| m.content).collect()
    }

    fn model_of(db: &Db, s: &str) -> Option<String> {
        db.conn().query_row("SELECT model FROM sessions WHERE id = ?1", [s], |r| r.get(0)).unwrap()
    }

    fn version_count(db: &Db) -> i64 {
        db.conn().query_row("SELECT COUNT(*) FROM reply_versions", [], |r| r.get(0)).unwrap()
    }

    /// A session with question "q" answered by "one" (model A), then "Ponów" answered by "two" (B).
    fn two_versions() -> (Db, String, i64) {
        let db = Db::in_memory().unwrap();
        let s = db.create_session("t").unwrap().id;
        let q = db.add_message(&s, "user", "q", None, None, None, false).unwrap();
        let a = db.add_message(&s, "assistant", "one", None, None, None, false).unwrap();
        db.conn().execute("UPDATE messages SET model = 'A' WHERE id = ?1", [a.id]).unwrap();
        db.rewind_for_retry(&s, q.id).unwrap();
        let b = db.add_message(&s, "assistant", "two", None, None, None, false).unwrap();
        db.conn().execute("UPDATE messages SET model = 'B' WHERE id = ?1", [b.id]).unwrap();
        (db, s, q.id)
    }

    #[test]
    fn a_failed_switch_leaves_the_reply_versions_and_model_as_they_were() {
        // Probe `switch_atomic`.
        let (db, s, _) = two_versions();
        db.set_session_model(&s, "B").unwrap();
        db.conn()
            .execute_batch("CREATE TRIGGER fail BEFORE INSERT ON messages BEGIN SELECT RAISE(ABORT, 'disk'); END;")
            .unwrap();
        assert!(db.switch_reply_version(&s, 1).is_err());
        assert_eq!(contents(&db, &s), ["q", "two"]);
        assert_eq!(version_count(&db), 1);
        assert_eq!(db.reply_versions(&s).unwrap(), Some(VersionInfo { index: 2, count: 2 }));
        assert_eq!(model_of(&db, &s).as_deref(), Some("B"));
    }

    #[test]
    fn switching_brings_the_version_and_its_model_and_back_again() {
        let (db, s, _) = two_versions();
        assert_eq!(db.switch_reply_version(&s, 1).unwrap().as_deref(), Some("A"));
        assert_eq!(contents(&db, &s), ["q", "one"]);
        assert_eq!(model_of(&db, &s).as_deref(), Some("A"));
        assert_eq!(db.reply_versions(&s).unwrap(), Some(VersionInfo { index: 1, count: 2 }));
        assert_eq!(db.switch_reply_version(&s, 2).unwrap().as_deref(), Some("B"));
        assert_eq!(contents(&db, &s), ["q", "two"]);
    }

    #[test]
    fn a_retry_that_gave_nothing_keeps_the_previous_reply_reachable() {
        // Probe `retry_without_replacement`: "Ponów" stored the old reply, the new one never came.
        let db = Db::in_memory().unwrap();
        let s = db.create_session("t").unwrap().id;
        let q = db.add_message(&s, "user", "q", None, None, None, false).unwrap();
        db.add_message(&s, "assistant", "one", None, None, None, false).unwrap();
        db.rewind_for_retry(&s, q.id).unwrap();
        assert_eq!(db.reply_versions(&s).unwrap(), None, "never 0/N");
        assert_eq!(db.reply_version_list(&s).unwrap().len(), 1, "offered while none is on screen");
        assert!(db.bring_back_reply(&s).unwrap());
        assert_eq!(contents(&db, &s), ["q", "one"]);
        assert_eq!(version_count(&db), 0);
        assert!(!db.bring_back_reply(&s).unwrap(), "only once");
    }

    #[test]
    fn with_two_stored_versions_and_none_on_screen_the_newest_comes_back() {
        let (db, s, q) = two_versions();
        db.rewind_for_retry(&s, q).unwrap();
        assert_eq!(db.reply_versions(&s).unwrap(), None);
        assert_eq!(db.reply_version_list(&s).unwrap().iter().map(|v| v.current).collect::<Vec<_>>(), [false, false]);
        assert!(db.bring_back_reply(&s).unwrap());
        assert_eq!(contents(&db, &s), ["q", "two"]);
        assert_eq!(db.reply_versions(&s).unwrap(), Some(VersionInfo { index: 2, count: 2 }));
    }

    #[test]
    fn a_new_question_without_a_reply_is_left_alone() {
        let (db, s, _) = two_versions();
        db.add_message(&s, "user", "next", None, None, None, false).unwrap();
        assert!(!db.bring_back_reply(&s).unwrap());
        assert_eq!(contents(&db, &s), ["q", "two", "next"]);
    }

    #[test]
    fn a_failed_rewind_removes_nothing() {
        let db = Db::in_memory().unwrap();
        let s = db.create_session("t").unwrap().id;
        let q = db.add_message(&s, "user", "q", None, None, None, false).unwrap();
        db.add_message(&s, "assistant", "one", None, None, None, false).unwrap();
        db.conn()
            .execute_batch("CREATE TRIGGER fail BEFORE DELETE ON messages BEGIN SELECT RAISE(ABORT, 'disk'); END;")
            .unwrap();
        assert!(db.rewind_for_retry(&s, q.id).is_err());
        assert_eq!(contents(&db, &s), ["q", "one"]);
        assert_eq!(version_count(&db), 0, "no version without the removal");
    }

    #[test]
    fn a_question_is_stored_with_its_files_or_not_at_all() {
        let db = Db::in_memory().unwrap();
        let s = db.create_session("t").unwrap().id;
        let file = crate::attachments::prepare("a.txt", b"tekst").unwrap();
        let q = db.add_question(&s, "pytanie", std::slice::from_ref(&file)).unwrap();
        assert_eq!(q.attachments.len(), 1);
        assert_eq!(db.messages_of(&s).unwrap()[0].attachments.len(), 1);
        db.conn()
            .execute_batch("CREATE TRIGGER fail BEFORE INSERT ON attachments BEGIN SELECT RAISE(ABORT, 'disk'); END;")
            .unwrap();
        assert!(db.add_question(&s, "drugie", &[file]).is_err());
        assert_eq!(contents(&db, &s), ["pytanie"], "no question without its file");
    }

    #[test]
    fn a_reply_is_stored_with_its_model_stats_and_reasoning_or_not_at_all() {
        let db = Db::in_memory().unwrap();
        let s = db.create_session("t").unwrap().id;
        let q = db.add_question(&s, "q", &[]).unwrap();
        assert_eq!(db.last_question_id(&s), Some(q.id));
        let stats = crate::stream::ReplyStats { completion_tokens: Some(7), ..Default::default() };
        let reply = crate::db::NewReply {
            content: "odp",
            model: "m",
            reasoning: Some("myśl"),
            reasoning_ms: Some(5),
            stats,
            cancelled: true,
        };
        let id = db.add_reply(&s, &reply).unwrap();
        let m = db.messages_of(&s).unwrap().pop().unwrap();
        assert_eq!(m.id, id);
        assert_eq!((m.model.as_deref(), m.reasoning.as_deref(), m.cancelled), (Some("m"), Some("myśl"), true));
        assert_eq!(m.stats.and_then(|s| s.completion_tokens), Some(7));
        db.conn()
            .execute_batch("CREATE TRIGGER fail BEFORE UPDATE ON messages BEGIN SELECT RAISE(ABORT, 'disk'); END;")
            .unwrap();
        assert!(db.add_reply(&s, &reply).is_err());
        assert_eq!(db.messages_of(&s).unwrap().len(), 2, "no reply without its details");
    }

    #[test]
    fn versions_made_in_the_same_millisecond_keep_their_order() {
        let (db, s, q) = two_versions();
        db.conn().execute("UPDATE reply_versions SET created_at = 5", []).unwrap();
        db.conn().execute("UPDATE messages SET timestamp = 5 WHERE id > ?1", [q]).unwrap();
        let list = db.reply_version_list(&s).unwrap();
        assert_eq!(
            list.iter().map(|v| (v.content.as_str(), v.current)).collect::<Vec<_>>(),
            [("one", false), ("two", true)]
        );
    }

    #[test]
    fn tool_steps_and_attachments_survive_a_switch_and_a_restart() {
        let tmp = tempfile::TempDir::new().unwrap();
        let path = tmp.path().join("t.db");
        let s;
        {
            let db = Db::open(&path).unwrap();
            s = db.create_session("t").unwrap().id;
            let q = db.add_message(&s, "user", "q", None, None, None, false).unwrap();
            let file = crate::attachments::prepare("a.txt", b"tekst").unwrap();
            db.add_attachments(q.id, &[file]).unwrap();
            db.add_message(&s, "assistant", "", Some("[{\"id\":\"c1\"}]"), None, None, false).unwrap();
            db.add_message(&s, "tool", "wynik", None, Some("c1"), Some("read_file"), false).unwrap();
            db.add_message(&s, "assistant", "agent", None, None, None, false).unwrap();
            db.rewind_for_retry(&s, q.id).unwrap();
            db.add_message(&s, "assistant", "plain", None, None, None, false).unwrap();
            db.switch_reply_version(&s, 1).unwrap();
        }
        let db = Db::open(&path).unwrap();
        let m = db.messages_of(&s).unwrap();
        assert_eq!(m.iter().map(|m| m.content.as_str()).collect::<Vec<_>>(), ["q", "", "wynik", "agent"]);
        assert_eq!(m[0].attachments.len(), 1, "the question keeps its file");
        assert_eq!(m[2].tool_call_id.as_deref(), Some("c1"));
        assert_eq!(db.reply_version_list(&s).unwrap()[0].tool_steps, 1);
    }
}
