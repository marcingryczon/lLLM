use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use std::path::Path;
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Message {
    pub id: i64,
    pub role: String, // "user" | "assistant" | "tool"
    pub content: String,
    pub tool_calls: Option<String>,
    pub tool_call_id: Option<String>,
    pub tool_name: Option<String>,
    pub is_error: i64,
    pub timestamp: i64,
    /// The reply was stopped by the user ("Zatrzymaj"); content is partial.
    pub cancelled: bool,
    /// The model's reasoning for this reply (shown collapsed, never sent back to the model).
    pub reasoning: Option<String>,
    pub reasoning_ms: Option<i64>,
    /// Model that wrote an assistant reply (shown instead of "Asystent").
    pub model: Option<String>,
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS sessions (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    role TEXT NOT NULL,
    content TEXT NOT NULL,
    tool_calls TEXT,
    tool_call_id TEXT,
    tool_name TEXT,
    is_error INTEGER NOT NULL DEFAULT 0,
    timestamp INTEGER NOT NULL,
    cancelled INTEGER NOT NULL DEFAULT 0,
    reasoning TEXT,
    reasoning_ms INTEGER,
    model TEXT
);
CREATE INDEX IF NOT EXISTS idx_messages_session ON messages(session_id, id);
PRAGMA journal_mode=WAL;
"#;

pub struct Db {
    conn: Mutex<Connection>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl Db {
    pub fn open(path: &Path) -> Result<Self, RusqliteError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| RusqliteError(format!("create dir: {e}")))?;
        }
        let conn = Connection::open(path)
            .map_err(|e| RusqliteError(e.to_string()))?;
        conn.execute_batch(SCHEMA)
            .map_err(|e| RusqliteError(e.to_string()))?;
        migrate(&conn).map_err(|e| RusqliteError(e.to_string()))?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap()
    }

    pub fn create_session(&self, title: &str) -> Result<Session, RusqliteError> {
        let id = uuid::Uuid::new_v4().to_string();
        let ts = now_ms();
        self.conn()
            .execute(
                "INSERT INTO sessions (id, title, created_at, updated_at) VALUES (?1,?2,?3,?3)",
                params![id, title, ts],
            )
            .map_err(|e| RusqliteError(e.to_string()))?;
        Ok(Session {
            id,
            title: title.to_string(),
            created_at: ts,
            updated_at: ts,
        })
    }

    pub fn list_sessions(&self) -> Result<Vec<Session>, RusqliteError> {
        let guard = self.conn();
        let mut stmt = guard
            .prepare("SELECT id, title, created_at, updated_at FROM sessions ORDER BY updated_at DESC")
            .map_err(|e| RusqliteError(e.to_string()))?;
        let rows = stmt
            .query_map([], |r| {
                Ok(Session {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    created_at: r.get(2)?,
                    updated_at: r.get(3)?,
                })
            })
            .map_err(|e| RusqliteError(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| RusqliteError(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn rename_session(&self, id: &str, title: &str) -> Result<(), RusqliteError> {
        self.conn()
            .execute(
                "UPDATE sessions SET title = ?2, updated_at = ?3 WHERE id = ?1",
                params![id, title, now_ms()],
            )
            .map_err(|e| RusqliteError(e.to_string()))?;
        Ok(())
    }

    pub fn delete_session(&self, id: &str) -> Result<(), RusqliteError> {
        self.conn()
            .execute("DELETE FROM sessions WHERE id = ?1", params![id])
            .map_err(|e| RusqliteError(e.to_string()))?;
        Ok(())
    }

    pub fn add_message(
        &self,
        session_id: &str,
        role: &str,
        content: &str,
        tool_calls: Option<&str>,
        tool_call_id: Option<&str>,
        tool_name: Option<&str>,
        is_error: bool,
    ) -> Result<Message, RusqliteError> {
        let ts = now_ms();
        let conn = self.conn();
        conn.execute(
            "INSERT INTO messages (session_id, role, content, tool_calls, tool_call_id, tool_name, is_error, timestamp)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                session_id,
                role,
                content,
                tool_calls,
                tool_call_id,
                tool_name,
                is_error as i64,
                ts
            ],
        )
        .map_err(|e| RusqliteError(e.to_string()))?;
        let id = conn.last_insert_rowid();
        conn.execute(
            "UPDATE sessions SET updated_at = ?2 WHERE id = ?1",
            params![session_id, ts],
        )
        .map_err(|e| RusqliteError(e.to_string()))?;
        Ok(Message {
            id,
            role: role.to_string(),
            content: content.to_string(),
            tool_calls: tool_calls.map(str::to_string),
            tool_call_id: tool_call_id.map(str::to_string),
            tool_name: tool_name.map(str::to_string),
            is_error: is_error as i64,
            timestamp: ts,
            cancelled: false,
            reasoning: None,
            reasoning_ms: None,
            model: None,
        })
    }

    /// Records which model wrote a reply.
    pub fn set_model(&self, message_id: i64, model: &str) -> Result<(), RusqliteError> {
        self.conn()
            .execute("UPDATE messages SET model = ?2 WHERE id = ?1", params![message_id, model])
            .map_err(|e| RusqliteError(e.to_string()))?;
        Ok(())
    }

    /// Attaches the model's reasoning (and how long it took) to a stored reply.
    pub fn set_reasoning(
        &self,
        message_id: i64,
        reasoning: &str,
        reasoning_ms: Option<i64>,
    ) -> Result<(), RusqliteError> {
        self.conn()
            .execute(
                "UPDATE messages SET reasoning = ?2, reasoning_ms = ?3 WHERE id = ?1",
                params![message_id, reasoning, reasoning_ms],
            )
            .map_err(|e| RusqliteError(e.to_string()))?;
        Ok(())
    }

    /// Flags a stored reply as stopped by the user.
    pub fn mark_cancelled(&self, message_id: i64) -> Result<(), RusqliteError> {
        self.conn()
            .execute(
                "UPDATE messages SET cancelled = 1 WHERE id = ?1",
                params![message_id],
            )
            .map_err(|e| RusqliteError(e.to_string()))?;
        Ok(())
    }

    pub fn messages_of(&self, session_id: &str) -> Result<Vec<Message>, RusqliteError> {
        let guard = self.conn();
        let mut stmt = guard
            .prepare(
                "SELECT id, role, content, tool_calls, tool_call_id, tool_name, is_error, timestamp, cancelled, reasoning, reasoning_ms, model
                 FROM messages WHERE session_id = ?1 ORDER BY id ASC",
            )
            .map_err(|e| RusqliteError(e.to_string()))?;
        let rows = stmt
            .query_map(params![session_id], |r| {
                Ok(Message {
                    id: r.get(0)?,
                    role: r.get(1)?,
                    content: r.get(2)?,
                    tool_calls: r.get(3)?,
                    tool_call_id: r.get(4)?,
                    tool_name: r.get(5)?,
                    is_error: r.get(6)?,
                    timestamp: r.get(7)?,
                    cancelled: r.get(8)?,
                    reasoning: r.get(9)?,
                    reasoning_ms: r.get(10)?,
                    model: r.get(11)?,
                })
            })
            .map_err(|e| RusqliteError(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| RusqliteError(e.to_string()))?);
        }
        Ok(out)
    }
}

/// Brings databases created by older versions up to the current schema.
fn migrate(conn: &Connection) -> rusqlite::Result<()> {
    add_column_if_missing(conn, "cancelled", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_if_missing(conn, "reasoning", "TEXT")?;
    add_column_if_missing(conn, "reasoning_ms", "INTEGER")?;
    add_column_if_missing(conn, "model", "TEXT")?;
    Ok(())
}

fn add_column_if_missing(conn: &Connection, column: &str, decl: &str) -> rusqlite::Result<()> {
    let exists = conn
        .prepare("SELECT 1 FROM pragma_table_info('messages') WHERE name = ?1")?
        .exists([column])?;
    if !exists {
        conn.execute_batch(&format!("ALTER TABLE messages ADD COLUMN {column} {decl};"))?;
    }
    Ok(())
}

#[derive(Debug)]
pub struct RusqliteError(pub String);
impl std::fmt::Display for RusqliteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "db error: {}", self.0)
    }
}
impl std::error::Error for RusqliteError {}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn db_in(dir: &TempDir) -> Db {
        Db::open(&dir.path().join("test.db")).unwrap()
    }

    #[test]
    fn creates_schema_and_sessions() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);

        let s = db.create_session("First chat").unwrap();
        assert!(!s.id.is_empty());
        assert_eq!(s.title, "First chat");

        let list = db.list_sessions().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, s.id);
    }

    #[test]
    fn add_and_read_messages() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("x").unwrap();

        db.add_message(&s.id, "user", "hello", None, None, None, false).unwrap();
        db.add_message(&s.id, "assistant", "hi", Some("[{\"id\":\"c1\"}]"), None, None, false).unwrap();

        let msgs = db.messages_of(&s.id).unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].role, "user");
        assert_eq!(msgs[1].role, "assistant");
        assert_eq!(msgs[1].tool_calls.as_deref(), Some("[{\"id\":\"c1\"}]"));
        assert_eq!(msgs[1].is_error, 0);
    }

    #[test]
    fn delete_session_cascades_messages() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("x").unwrap();
        db.add_message(&s.id, "user", "a", None, None, None, false).unwrap();

        db.delete_session(&s.id).unwrap();
        assert!(db.list_sessions().unwrap().is_empty());
        assert!(db.messages_of(&s.id).unwrap().is_empty());
    }

    #[test]
    fn rename_updates_title_and_timestamp() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("old").unwrap();

        db.rename_session(&s.id, "new").unwrap();
        let sessions = db.list_sessions().unwrap();
        assert_eq!(sessions[0].title, "new");
        assert!(sessions[0].updated_at >= s.updated_at);
    }

    #[test]
    fn session_touching_updates_recency_order() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let a = db.create_session("a").unwrap();
        // small sleep so timestamps differ
        std::thread::sleep(std::time::Duration::from_millis(5));
        let b = db.create_session("b").unwrap();

        db.add_message(&a.id, "user", "activity", None, None, None, false).unwrap();
        let list = db.list_sessions().unwrap();
        assert_eq!(list[0].id, a.id, "touched session must be first");
        let _ = b;
    }

    #[test]
    fn opencloses_preserve_data_wal() {
        let tmp = TempDir::new().unwrap();
        let p = tmp.path().join("wal.db");
        {
            let db = Db::open(&p).unwrap();
            let s = db.create_session("persist me").unwrap();
            db.add_message(&s.id, "user", "data", None, None, None, false).unwrap();
        }
        let db = Db::open(&p).unwrap();
        let list = db.list_sessions().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(db.messages_of(&list[0].id).unwrap().len(), 1);
    }

    #[test]
    fn session_and_message_serialize_with_camel_case_keys_for_the_ui() {
        let s = serde_json::to_value(Session {
            id: "s".into(),
            title: "t".into(),
            created_at: 1,
            updated_at: 2,
        })
        .unwrap();
        assert_eq!(s["createdAt"], 1);
        assert_eq!(s["updatedAt"], 2);

        let m = serde_json::to_value(Message {
            id: 1,
            role: "tool".into(),
            content: "c".into(),
            tool_calls: Some("[]".into()),
            tool_call_id: Some("call_1".into()),
            tool_name: Some("read_file".into()),
            is_error: 1,
            timestamp: 3,
            cancelled: true,
            reasoning: Some("r".into()),
            reasoning_ms: Some(10),
            model: Some("m".into()),
        })
        .unwrap();
        assert_eq!(m["toolCalls"], "[]");
        assert_eq!(m["toolCallId"], "call_1");
        assert_eq!(m["toolName"], "read_file");
        assert_eq!(m["isError"], 1);
        assert_eq!(m["cancelled"], true);
    }

    #[test]
    fn mark_cancelled_flags_only_that_message() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("c").unwrap();
        let a = db.add_message(&s.id, "user", "pytanie", None, None, None, false).unwrap();
        let b = db.add_message(&s.id, "assistant", "częściowa odp", None, None, None, false).unwrap();
        assert!(!b.cancelled);

        db.mark_cancelled(b.id).unwrap();

        let msgs = db.messages_of(&s.id).unwrap();
        assert!(!msgs.iter().find(|m| m.id == a.id).unwrap().cancelled);
        assert!(msgs.iter().find(|m| m.id == b.id).unwrap().cancelled);
    }

    #[test]
    fn opening_a_database_without_the_cancelled_column_migrates_it() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("old.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE sessions (id TEXT PRIMARY KEY, title TEXT NOT NULL,
                    created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
                 CREATE TABLE messages (id INTEGER PRIMARY KEY AUTOINCREMENT,
                    session_id TEXT NOT NULL, role TEXT NOT NULL, content TEXT NOT NULL,
                    tool_calls TEXT, tool_call_id TEXT, tool_name TEXT,
                    is_error INTEGER NOT NULL DEFAULT 0, timestamp INTEGER NOT NULL);
                 INSERT INTO sessions VALUES ('s1', 'stara', 1, 1);
                 INSERT INTO messages (session_id, role, content, timestamp)
                    VALUES ('s1', 'user', 'hej', 1);",
            )
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        let msgs = db.messages_of("s1").unwrap();
        assert_eq!(msgs.len(), 1);
        assert!(!msgs[0].cancelled);
        // Re-opening an already migrated database is a no-op.
        drop(db);
        assert!(Db::open(&path).is_ok());
    }

    #[test]
    fn reasoning_is_stored_with_its_duration() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("r").unwrap();
        let m = db.add_message(&s.id, "assistant", "odp", None, None, None, false).unwrap();
        assert_eq!(m.reasoning, None);

        db.set_reasoning(m.id, "Najpierw sprawdzę plan.", Some(6200)).unwrap();

        let stored = &db.messages_of(&s.id).unwrap()[0];
        assert_eq!(stored.reasoning.as_deref(), Some("Najpierw sprawdzę plan."));
        assert_eq!(stored.reasoning_ms, Some(6200));
    }

    #[test]
    fn the_model_that_wrote_a_reply_is_stored() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("m").unwrap();
        let q = db.add_message(&s.id, "user", "pytanie", None, None, None, false).unwrap();
        let a = db.add_message(&s.id, "assistant", "odp", None, None, None, false).unwrap();
        assert_eq!(a.model, None);
        db.set_model(a.id, "google/gemma-4-12b-qat").unwrap();
        let msgs = db.messages_of(&s.id).unwrap();
        assert_eq!(msgs.iter().find(|m| m.id == q.id).unwrap().model, None);
        assert_eq!(msgs.iter().find(|m| m.id == a.id).unwrap().model.as_deref(), Some("google/gemma-4-12b-qat"));
    }
}
