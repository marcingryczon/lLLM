use crate::attachments::{AttachmentInfo, Kind, Prepared};
use crate::sync::LockExt;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;
use ts_rs::TS;

pub use crate::versions::{ReplyVersion, VersionInfo};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub created_at: i64,
    pub updated_at: i64,
    /// Folder the session works in (project), if any.
    #[serde(default)]
    pub project_dir: Option<String>,
    /// More folders added to the session (the first one is `project_dir`).
    #[serde(default)]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub extra_dirs: Vec<String>,
    /// Model the session was last used with (opening it switches to that model).
    #[serde(default)]
    #[ts(optional)]
    pub model: Option<String>,
    /// Agent mode of this session; `None` = the default from the settings.
    #[serde(default)]
    #[ts(optional)]
    pub agent: Option<bool>,
    /// Id of the session's assistant (`config::Assistant`); `None` = the prompt from the settings.
    #[serde(default)]
    #[ts(optional)]
    pub assistant: Option<String>,
    /// Read-only mode (chip "Tylko odczyt"): the agent only reads, nothing is changed or run.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub read_only: bool,
    /// Autonomous mode (chip "Autonomiczny", risky): every tool call runs without asking,
    /// only saved "deny" rules still block. Never together with `read_only`.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub autonomous: bool,
    /// "Autonomiczny w projekcie": what stays in the chat's folders runs without asking
    /// (`project_mode`). Never together with `read_only` or `autonomous`.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub in_project: bool,
    /// "Mniej narzędzi": the agent gets the core tools only (`tools::left_out_when_lean`).
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub lean_tools: bool,
    /// Ids of the MCP servers switched off for this chat (their tools are not offered and the
    /// servers are not started); empty = all of them, as before the choice existed.
    #[serde(default)]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub mcp_off: Vec<String>,
    /// Groups of built-in tools switched off for this chat (`tools::group_of`); empty = all on.
    #[serde(default)]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub tools_off: Vec<String>,
    /// Ids of the knowledge bases this chat uses (`knowledge.rs`).
    #[serde(default)]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub knowledge: Vec<String>,
    /// When the session was pinned to the top of the list (ms); `None` = not pinned.
    #[serde(default)]
    #[ts(type = "number", optional)]
    pub pinned_at: Option<i64>,
    /// A subtask (`delegate.rs`): the session whose agent started it…
    #[serde(default)]
    #[ts(optional)]
    pub parent_id: Option<String>,
    /// …and the `delegate_task` call there (its card in that chat).
    #[serde(default)]
    #[ts(optional)]
    pub parent_call_id: Option<String>,
    /// Made by "Rozgałęź" (`fork_session`): the sidebar marks it as a branch.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub forked: bool,
    /// Id of the saved connection profile the chat runs on (`config::ConnectionProfile`), taken
    /// at its first question; `None` = the active connection (older chats, no matching profile).
    #[serde(default)]
    #[ts(optional)]
    pub profile: Option<String>,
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
    /// Files attached to a user message (metadata only; content stays in the DB).
    #[serde(default)]
    pub attachments: Vec<AttachmentInfo>,
    /// Tokens and speed of an assistant reply.
    pub stats: Option<crate::stream::ReplyStats>,
    /// Files the agent changed in this reply, restorable with "Cofnij zmiany plików".
    #[serde(default)]
    pub checkpoint: Option<CheckpointInfo>,
    /// Parts of documents that went with a user message (`knowledge.rs`): the model gets them,
    /// the UI only names the files.
    #[serde(skip)]
    #[ts(skip)]
    pub context: Option<String>,
    #[serde(default)]
    #[ts(as = "Option<Vec<crate::knowledge::ContextFile>>", optional)]
    pub context_files: Vec<crate::knowledge::ContextFile>,
}

/// The older part of a session as the model sees it after compaction: messages up to
/// `upto` (inclusive) are replaced by `text` in requests; the UI still shows them.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SessionSummary {
    pub upto: i64,
    pub text: String,
    pub created_at: i64,
}

/// Backup of the files an agent reply changed (shown under that reply).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CheckpointInfo {
    pub id: String,
    pub files: Vec<String>,
    pub restored: bool,
}

/// Larger files are not backed up — and so not changed by the agent.
pub const MAX_BACKUP_BYTES: u64 = 20 * 1024 * 1024;
/// Backups of files the agent changed are kept this many days ("Cofnij zmiany plików" under older
/// replies is gone after that) ...
pub const CHECKPOINT_DAYS: i64 = 30;
/// ... and at most this much of them, newest first.
pub const CHECKPOINT_BUDGET: i64 = 512 * 1024 * 1024;
/// Free room in an older database file (made before it gave room back by itself) worth one
/// rewrite of the whole file.
const REWRITE_AT_BYTES: i64 = 32 * 1024 * 1024;
/// After a failed rewrite (a full disk: it needs room for a copy) the next try waits this long.
const REWRITE_RETRY_MS: i64 = 24 * 3_600_000;

/// What `Db::tidy` did.
#[derive(Debug, Default, PartialEq)]
pub struct Tidied {
    /// File backups (checkpoints) removed.
    pub checkpoints: usize,
    /// Bytes the database file gave back.
    pub freed_bytes: i64,
}

const SCHEMA: &str = r#"
-- Room left by deleted chats goes back to the disk (`Db::tidy`); only a new file takes it here.
PRAGMA auto_vacuum=INCREMENTAL;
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
CREATE TABLE IF NOT EXISTS attachments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    message_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    mime TEXT NOT NULL,
    kind TEXT NOT NULL,
    size INTEGER NOT NULL,
    truncated INTEGER NOT NULL DEFAULT 0,
    text TEXT NOT NULL DEFAULT '',
    data BLOB
);
CREATE INDEX IF NOT EXISTS idx_attachments_message ON attachments(message_id, id);
CREATE INDEX IF NOT EXISTS idx_sessions_updated ON sessions(updated_at);
CREATE TABLE IF NOT EXISTS reply_versions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    user_message_id INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    rows TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS checkpoints (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    restored INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS checkpoint_files (
    checkpoint_id TEXT NOT NULL REFERENCES checkpoints(id) ON DELETE CASCADE,
    path TEXT NOT NULL,
    existed INTEGER NOT NULL,
    content BLOB,
    -- What the agent left (undo.rs): NULL = not known (before 1.6.5), 0 = no file, 1 = after_content.
    after_state INTEGER,
    after_content BLOB,
    PRIMARY KEY (checkpoint_id, path)
);
CREATE TABLE IF NOT EXISTS session_summaries (
    session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
    upto INTEGER NOT NULL,
    summary TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
-- Files of a project's .agents folder the user switched off (kit.rs).
CREATE TABLE IF NOT EXISTS project_kit_off (
    project_dir TEXT NOT NULL,
    path TEXT NOT NULL,
    PRIMARY KEY (project_dir, path)
);
-- The command that checks a project after the agent's edits (check.rs).
CREATE TABLE IF NOT EXISTS project_checks (
    project_dir TEXT PRIMARY KEY,
    command TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1
);
PRAGMA journal_mode=WAL;
-- WAL + NORMAL: no fsync per write (a reply is several writes), still crash-safe.
PRAGMA synchronous=NORMAL;
-- Cascading deletes (session -> messages -> attachments) need it on.
PRAGMA foreign_keys=ON;
PRAGMA busy_timeout=5000;
"#;

/// Attempts to open the database at start, and the pause between them.
const OPEN_TRIES: u32 = 3;
const OPEN_PAUSE: std::time::Duration = std::time::Duration::from_secs(1);

/// The file is not a database SQLite can read (damaged or something else). A file that is only
/// busy or locked, or missing, is not.
pub(crate) fn damaged(path: &Path) -> bool {
    use rusqlite::{ErrorCode, OpenFlags};
    let broken = |e: &rusqlite::Error| {
        matches!(e.sqlite_error_code(), Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase))
    };
    // Read-write (the check of a full-text index needs it), but never creating a missing file.
    let conn = match Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE) {
        Ok(conn) => conn,
        Err(e) => return broken(&e),
    };
    // Busy is an answer too (not damaged): no need to wait long for it.
    let _ = conn.busy_timeout(std::time::Duration::from_millis(500));
    match conn.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0)) {
        Ok(result) => result != "ok",
        Err(e) => broken(&e),
    }
}

pub struct Db {
    conn: Mutex<Connection>,
    /// For reading the whole history (search, statistics, copies): with WAL it does not stop
    /// the work on `conn`. `None` = the in-memory database, which only `conn` sees.
    reader: Option<Mutex<Connection>>,
    /// No rewrite (`give_room_back`) before this time (ms), after one failed.
    rewrite_after: std::sync::atomic::AtomicI64,
}

/// Wall-clock milliseconds, strictly increasing within the process: two writes in the same
/// millisecond would otherwise tie on `updated_at` and the session order would be arbitrary.
fn sql_err(e: rusqlite::Error) -> String {
    e.to_string()
}

pub(crate) fn now_ms() -> i64 {
    use std::sync::atomic::{AtomicI64, Ordering};
    static LAST: AtomicI64 = AtomicI64::new(0);
    let wall =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    let mut prev = LAST.load(Ordering::Relaxed);
    loop {
        let next = wall.max(prev + 1);
        match LAST.compare_exchange_weak(prev, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return next,
            Err(seen) => prev = seen,
        }
    }
}

impl Db {
    pub fn open(path: &Path) -> Result<Self, RusqliteError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| RusqliteError(format!("create dir: {e}")))?;
        }
        let conn = Connection::open(path).map_err(|e| RusqliteError(e.to_string()))?;
        conn.execute_batch(SCHEMA).map_err(|e| RusqliteError(e.to_string()))?;
        conn.execute_batch(crate::knowledge::SCHEMA).map_err(|e| RusqliteError(e.to_string()))?;
        conn.execute_batch(crate::schedule::SCHEMA).map_err(|e| RusqliteError(e.to_string()))?;
        conn.execute_batch(crate::journal::SCHEMA).map_err(|e| RusqliteError(e.to_string()))?;
        migrate(&conn).map_err(|e| RusqliteError(e.to_string()))?;
        let reader = Connection::open(path).map_err(|e| RusqliteError(e.to_string()))?;
        reader.execute_batch("PRAGMA busy_timeout=5000;").map_err(|e| RusqliteError(e.to_string()))?;
        Ok(Self { conn: Mutex::new(conn), reader: Some(Mutex::new(reader)), rewrite_after: Default::default() })
    }

    /// Opens the database without ever failing app start. A file SQLite cannot read (`damaged`)
    /// is moved aside (`<name>.corrupt-<ms>`) and a fresh database is created. A file that only
    /// cannot be opened now (another program holds it, an antivirus scans it) is tried again and
    /// then left alone: history lives in memory for this run. The notice tells the user what happened.
    pub fn open_or_recover(path: &Path) -> (Self, Option<String>) {
        Self::open_or_recover_with(path, OPEN_TRIES, OPEN_PAUSE)
    }

    pub(crate) fn open_or_recover_with(path: &Path, tries: u32, pause: std::time::Duration) -> (Self, Option<String>) {
        let mut first = None;
        for attempt in 0..tries.max(1) {
            match Self::open(path) {
                Ok(db) => return (db, None),
                Err(e) => {
                    log::warn!("database not opened (attempt {}): {}", attempt + 1, e.0);
                    first.get_or_insert(e);
                }
            }
            if attempt + 1 < tries {
                std::thread::sleep(pause);
            }
        }
        let first = first.expect("at least one attempt");
        if path.is_file() && damaged(path) {
            let aside = path.with_extension(format!("db.corrupt-{}", now_ms()));
            if std::fs::rename(path, &aside).is_ok() {
                for ext in ["db-wal", "db-shm"] {
                    let _ = std::fs::remove_file(path.with_extension(ext));
                }
                if let Ok(db) = Self::open(path) {
                    let notice = tr!(
                        "db.corrupt",
                        error = first.0,
                        file = aside.file_name().unwrap_or_default().to_string_lossy()
                    );
                    return (db, Some(notice));
                }
            }
        }
        let db = Self::in_memory().expect("in-memory SQLite always opens");
        let notice = tr!("db.unavailable", path = path.display(), error = first.0);
        (db, Some(notice))
    }

    pub(crate) fn in_memory() -> Result<Self, RusqliteError> {
        let conn = Connection::open_in_memory().map_err(|e| RusqliteError(e.to_string()))?;
        conn.execute_batch(SCHEMA).map_err(|e| RusqliteError(e.to_string()))?;
        conn.execute_batch(crate::knowledge::SCHEMA).map_err(|e| RusqliteError(e.to_string()))?;
        conn.execute_batch(crate::schedule::SCHEMA).map_err(|e| RusqliteError(e.to_string()))?;
        conn.execute_batch(crate::journal::SCHEMA).map_err(|e| RusqliteError(e.to_string()))?;
        migrate(&conn).map_err(|e| RusqliteError(e.to_string()))?;
        Ok(Self { conn: Mutex::new(conn), reader: None, rewrite_after: Default::default() })
    }

    pub(crate) fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock_ok()
    }

    /// The connection for long reads (see `reader`).
    pub(crate) fn reader(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.reader.as_ref().unwrap_or(&self.conn).lock_ok()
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
            project_dir: None,
            model: None,
            agent: None,
            assistant: None,
            read_only: false,
            pinned_at: None,
            ..Default::default()
        })
    }

    /// The folders the session works in: the first is the project, the others were added to it.
    pub fn set_folders(&self, id: &str, dirs: &[String]) -> Result<(), RusqliteError> {
        let extra = dirs.get(1..).filter(|d| !d.is_empty()).map(|d| serde_json::json!(d).to_string());
        let changed = self
            .conn()
            .execute(
                "UPDATE sessions SET project_dir = ?2, extra_dirs = ?3 WHERE id = ?1",
                params![id, dirs.first(), extra],
            )
            .map_err(|e| RusqliteError(e.to_string()))?;
        if changed == 0 {
            return Err(RusqliteError(format!("no session {id}")));
        }
        Ok(())
    }

    /// Remembers the model the session was used with.
    pub fn set_session_model(&self, id: &str, model: &str) -> Result<(), RusqliteError> {
        self.conn()
            .execute("UPDATE sessions SET model = ?2 WHERE id = ?1", params![id, model])
            .map_err(|e| RusqliteError(e.to_string()))?;
        Ok(())
    }

    /// Agent mode of the session (`None` = the default from the settings).
    pub fn set_session_agent(&self, id: &str, agent: Option<bool>) -> Result<(), RusqliteError> {
        let changed = self
            .conn()
            .execute("UPDATE sessions SET agent = ?2 WHERE id = ?1", params![id, agent.map(i64::from)])
            .map_err(|e| RusqliteError(e.to_string()))?;
        if changed == 0 {
            return Err(RusqliteError(format!("no session {id}")));
        }
        Ok(())
    }

    /// The session's assistant (`None` = the prompt from the settings).
    pub fn set_session_assistant(&self, id: &str, assistant: Option<&str>) -> Result<(), RusqliteError> {
        let changed = self
            .conn()
            .execute("UPDATE sessions SET assistant = ?2 WHERE id = ?1", params![id, assistant])
            .map_err(|e| RusqliteError(e.to_string()))?;
        if changed == 0 {
            return Err(RusqliteError(format!("no session {id}")));
        }
        Ok(())
    }

    /// Picks the session's assistant ("Asystent" chip) and switches to its model and agent mode
    /// where it sets them; `None` = back to the prompt from the settings (model and mode stay).
    pub fn apply_assistant(&self, id: &str, assistant: Option<&crate::config::Assistant>) -> Result<(), RusqliteError> {
        self.set_session_assistant(id, assistant.map(|a| a.id.as_str()))?;
        if let Some(a) = assistant {
            if !a.model.trim().is_empty() {
                self.set_session_model(id, a.model.trim())?;
            }
            if a.agent.is_some() {
                self.set_session_agent(id, a.agent)?;
            }
            if let Some(lean) = a.lean_tools {
                self.set_session_lean_tools(id, lean)?;
            }
        }
        Ok(())
    }

    /// Id of the session's assistant (`None` = none chosen, or no such session).
    /// The chat's connection profile (`None` = the active connection).
    pub fn session_profile(&self, id: &str) -> Option<String> {
        self.conn()
            .query_row("SELECT profile FROM sessions WHERE id = ?1", params![id], |r| r.get::<_, Option<String>>(0))
            .ok()
            .flatten()
    }

    /// Picks the chat's connection profile by hand (`None` = follow the active one).
    pub fn set_session_profile(&self, id: &str, profile: Option<&str>) -> Result<(), RusqliteError> {
        let changed = self
            .conn()
            .execute("UPDATE sessions SET profile = ?2 WHERE id = ?1", params![id, profile])
            .map_err(|e| RusqliteError(e.to_string()))?;
        if changed == 0 {
            return Err(RusqliteError(format!("no session {id}")));
        }
        Ok(())
    }

    /// The chat takes `profile` when it has none yet (its first question on a saved connection).
    pub fn claim_profile(&self, id: &str, profile: &str) -> Result<(), RusqliteError> {
        self.conn()
            .execute("UPDATE sessions SET profile = ?2 WHERE id = ?1 AND profile IS NULL", params![id, profile])
            .map(|_| ())
            .map_err(|e| RusqliteError(e.to_string()))
    }

    pub fn session_assistant(&self, id: &str) -> Option<String> {
        self.conn()
            .query_row("SELECT assistant FROM sessions WHERE id = ?1", params![id], |r| r.get::<_, Option<String>>(0))
            .ok()
            .flatten()
    }

    /// Pins the session to the top of the sidebar (or unpins it); returns the pin time (0 when unpinned).
    /// Not activity: `updated_at` stays.
    pub fn set_session_pinned(&self, id: &str, on: bool) -> Result<i64, RusqliteError> {
        let at = if on { now_ms() } else { 0 };
        let changed = self
            .conn()
            .execute("UPDATE sessions SET pinned_at = ?2 WHERE id = ?1", params![id, on.then_some(at)])
            .map_err(|e| RusqliteError(e.to_string()))?;
        if changed == 0 {
            return Err(RusqliteError(format!("no session {id}")));
        }
        Ok(at)
    }

    /// Autonomous mode of the session (chip "Autonomiczny"); turning it on ends read-only mode.
    pub fn set_session_autonomous(&self, id: &str, on: bool) -> Result<(), RusqliteError> {
        let changed = self
            .conn()
            .execute(
                "UPDATE sessions SET autonomous = ?2, read_only = CASE WHEN ?2 THEN 0 ELSE read_only END, in_project = CASE WHEN ?2 THEN 0 ELSE in_project END WHERE id = ?1",
                params![id, on as i64],
            )
            .map_err(|e| RusqliteError(e.to_string()))?;
        if changed == 0 {
            return Err(RusqliteError(format!("no session {id}")));
        }
        Ok(())
    }

    /// "Mniej narzędzi" of the session: the agent gets the core tools only.
    pub fn set_session_lean_tools(&self, id: &str, on: bool) -> Result<(), RusqliteError> {
        let changed = self
            .conn()
            .execute("UPDATE sessions SET lean_tools = ?2 WHERE id = ?1", params![id, on as i64])
            .map_err(|e| RusqliteError(e.to_string()))?;
        if changed == 0 {
            return Err(RusqliteError(format!("no session {id}")));
        }
        Ok(())
    }

    /// Does the session's agent get the core tools only? (`false` for an unknown session.)
    pub fn session_lean_tools(&self, id: &str) -> bool {
        self.conn()
            .query_row("SELECT lean_tools FROM sessions WHERE id = ?1", params![id], |r| r.get::<_, i64>(0))
            .map(|v| v != 0)
            .unwrap_or(false)
    }

    /// Groups of built-in tools switched off for the chat (empty = all on).
    pub fn session_tools_off(&self, id: &str) -> Vec<String> {
        let stored: Option<String> =
            self.conn().query_row("SELECT tools_off FROM sessions WHERE id = ?1", [id], |r| r.get(0)).ok().flatten();
        json_list(stored)
    }

    pub fn set_session_tools_off(&self, id: &str, off: &[String]) -> Result<(), RusqliteError> {
        let list = (!off.is_empty()).then(|| serde_json::json!(off).to_string());
        let changed = self
            .conn()
            .execute("UPDATE sessions SET tools_off = ?2 WHERE id = ?1", params![id, list])
            .map_err(|e| RusqliteError(e.to_string()))?;
        if changed == 0 {
            return Err(RusqliteError(tr!("db.no-session", id)));
        }
        Ok(())
    }

    /// Ids of the MCP servers switched off for the chat (empty = all on).
    pub fn session_mcp_off(&self, id: &str) -> Vec<String> {
        let stored: Option<String> =
            self.conn().query_row("SELECT mcp_off FROM sessions WHERE id = ?1", [id], |r| r.get(0)).ok().flatten();
        json_list(stored)
    }

    pub fn set_session_mcp_off(&self, id: &str, off: &[String]) -> Result<(), RusqliteError> {
        let list = (!off.is_empty()).then(|| serde_json::json!(off).to_string());
        let changed = self
            .conn()
            .execute("UPDATE sessions SET mcp_off = ?2 WHERE id = ?1", params![id, list])
            .map_err(|e| RusqliteError(e.to_string()))?;
        if changed == 0 {
            return Err(RusqliteError(tr!("db.no-session", id)));
        }
        Ok(())
    }

    /// Does every tool call of the session run without asking? (`false` for an unknown session.)
    pub fn session_autonomous(&self, id: &str) -> bool {
        self.conn()
            .query_row("SELECT autonomous FROM sessions WHERE id = ?1", params![id], |r| r.get::<_, i64>(0))
            .map(|v| v != 0)
            .unwrap_or(false)
    }

    /// "Autonomiczny w projekcie"; turning it on ends read-only and autonomous mode.
    pub fn set_session_in_project(&self, id: &str, on: bool) -> Result<(), RusqliteError> {
        let changed = self
            .conn()
            .execute(
                "UPDATE sessions SET in_project = ?2, read_only = CASE WHEN ?2 THEN 0 ELSE read_only END, autonomous = CASE WHEN ?2 THEN 0 ELSE autonomous END WHERE id = ?1",
                params![id, on as i64],
            )
            .map_err(|e| RusqliteError(e.to_string()))?;
        if changed == 0 {
            return Err(RusqliteError(format!("no session {id}")));
        }
        Ok(())
    }

    /// Does what stays in the session's folders run without asking? (`false` for an unknown one.)
    pub fn session_in_project(&self, id: &str) -> bool {
        self.conn()
            .query_row("SELECT in_project FROM sessions WHERE id = ?1", params![id], |r| r.get::<_, i64>(0))
            .map(|v| v != 0)
            .unwrap_or(false)
    }

    /// Read-only mode of the session (chip "Tylko odczyt"); turning it on ends autonomous mode.
    pub fn set_session_read_only(&self, id: &str, on: bool) -> Result<(), RusqliteError> {
        let changed = self
            .conn()
            .execute(
                "UPDATE sessions SET read_only = ?2, autonomous = CASE WHEN ?2 THEN 0 ELSE autonomous END, in_project = CASE WHEN ?2 THEN 0 ELSE in_project END WHERE id = ?1",
                params![id, on as i64],
            )
            .map_err(|e| RusqliteError(e.to_string()))?;
        if changed == 0 {
            return Err(RusqliteError(format!("no session {id}")));
        }
        Ok(())
    }

    /// Is the session read-only? (`false` for an unknown session.)
    pub fn session_read_only(&self, id: &str) -> bool {
        self.conn()
            .query_row("SELECT read_only FROM sessions WHERE id = ?1", params![id], |r| r.get::<_, i64>(0))
            .map(|v| v != 0)
            .unwrap_or(false)
    }

    /// A subtask's session (`delegate.rs`): no computer control or MCP management there.
    pub fn is_subtask(&self, id: &str) -> bool {
        self.conn()
            .query_row("SELECT parent_id IS NOT NULL FROM sessions WHERE id = ?1", params![id], |r| r.get::<_, bool>(0))
            .unwrap_or(false)
    }

    /// The session's own agent mode (`None` = not chosen, or no such session).
    pub fn session_agent(&self, id: &str) -> Option<bool> {
        self.conn()
            .query_row("SELECT agent FROM sessions WHERE id = ?1", params![id], |r| r.get::<_, Option<i64>>(0))
            .ok()
            .flatten()
            .map(|v| v != 0)
    }

    /// A new session "<title> · gałąź" with the messages up to `message_id` (inclusive), their
    /// attachments, the summary when it covers only copied messages, the project, model and mode.
    /// Checkpoints stay with the original (their backups belong to its replies).
    pub fn fork_session(&self, session_id: &str, message_id: i64) -> Result<Session, RusqliteError> {
        let err = |e: rusqlite::Error| RusqliteError(e.to_string());
        let mut guard = self.conn();
        let tx = guard.transaction().map_err(err)?;
        let owner: Option<String> = tx
            .query_row("SELECT session_id FROM messages WHERE id = ?1", params![message_id], |r| r.get(0))
            .optional()
            .map_err(err)?;
        if owner.as_deref() != Some(session_id) {
            return Err(RusqliteError(format!("message {message_id} is not in session {session_id}")));
        }
        #[allow(clippy::type_complexity)]
        let (title, project_dir, extra, model, agent, assistant): (
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<i64>,
            Option<String>,
        ) = tx
            .query_row(
                "SELECT title, project_dir, extra_dirs, model, agent, assistant FROM sessions WHERE id = ?1",
                params![session_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .map_err(err)?;
        let id = uuid::Uuid::new_v4().to_string();
        let ts = now_ms();
        let title = tr!("sessions.branch-title", title);
        tx.execute(
            "INSERT INTO sessions (id, title, created_at, updated_at, project_dir, extra_dirs, model, agent, assistant, forked, profile, lean_tools)
             SELECT ?1,?2,?3,?3,?4,?5,?6,?7,?8,1, profile, lean_tools FROM sessions WHERE id = ?9",
            params![id, title, ts, project_dir, extra, model, agent, assistant, session_id],
        )
        .map_err(err)?;
        let profile: Option<String> =
            tx.query_row("SELECT profile FROM sessions WHERE id = ?1", params![id], |r| r.get(0)).map_err(err)?;
        let read_only: bool = tx
            .query_row("SELECT read_only FROM sessions WHERE id = ?1", params![session_id], |r| r.get::<_, i64>(0))
            .map_err(err)?
            != 0;
        tx.execute("UPDATE sessions SET read_only = ?2 WHERE id = ?1", params![id, read_only as i64]).map_err(err)?;
        tx.execute(
            "UPDATE sessions SET knowledge = (SELECT knowledge FROM sessions WHERE id = ?2),
                    mcp_off = (SELECT mcp_off FROM sessions WHERE id = ?2),
                    tools_off = (SELECT tools_off FROM sessions WHERE id = ?2) WHERE id = ?1",
            params![id, session_id],
        )
        .map_err(err)?;
        let columns: Vec<String> = {
            let mut stmt = tx.prepare("SELECT name FROM pragma_table_info('messages')").map_err(err)?;
            let names = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(err)?;
            names
                .filter_map(Result::ok)
                .filter(|c| !matches!(c.as_str(), "id" | "session_id" | "checkpoint_id"))
                .collect()
        };
        let list = columns.join(", ");
        let old_ids: Vec<i64> = {
            let mut stmt =
                tx.prepare("SELECT id FROM messages WHERE session_id = ?1 AND id <= ?2 ORDER BY id").map_err(err)?;
            let ids = stmt.query_map(params![session_id, message_id], |r| r.get(0)).map_err(err)?;
            ids.filter_map(Result::ok).collect()
        };
        let mut new_id_of = std::collections::HashMap::new();
        for old in old_ids {
            tx.execute(
                &format!("INSERT INTO messages (session_id, {list}) SELECT ?1, {list} FROM messages WHERE id = ?2"),
                params![id, old],
            )
            .map_err(err)?;
            let new = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO attachments (message_id, name, mime, kind, size, truncated, text, data, excerpted)
                 SELECT ?1, name, mime, kind, size, truncated, text, data, excerpted FROM attachments WHERE message_id = ?2 ORDER BY id",
                params![new, old],
            )
            .map_err(err)?;
            new_id_of.insert(old, new);
        }
        let summary: Option<(i64, String)> = tx
            .query_row("SELECT upto, summary FROM session_summaries WHERE session_id = ?1", params![session_id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()
            .map_err(err)?;
        if let Some((upto, text)) = summary {
            if let Some(new_upto) = new_id_of.get(&upto) {
                tx.execute(
                    "INSERT INTO session_summaries (session_id, upto, summary, created_at) VALUES (?1,?2,?3,?4)",
                    params![id, new_upto, text, ts],
                )
                .map_err(err)?;
            }
        }
        tx.commit().map_err(err)?;
        drop(guard);
        let knowledge = self.session_knowledge(&id);
        let mcp_off = self.session_mcp_off(&id);
        let tools_off = self.session_tools_off(&id);
        Ok(Session {
            knowledge,
            mcp_off,
            tools_off,
            id,
            title,
            created_at: ts,
            updated_at: ts,
            project_dir,
            extra_dirs: extra_dirs(extra),
            model,
            agent: agent.map(|v| v != 0),
            assistant,
            read_only,
            pinned_at: None,
            forked: true,
            profile,
            ..Default::default()
        })
    }

    /// A session for a subtask of `parent_id` (`delegate.rs`): the parent's project and assistant,
    /// the given model, agent mode on, read-only unless the subtask may write; a writing subtask of
    /// an autonomous chat is autonomous too.
    pub fn create_subtask(
        &self,
        parent_id: &str,
        call_id: &str,
        title: &str,
        read_only: bool,
        model: &str,
    ) -> Result<Session, RusqliteError> {
        let id = uuid::Uuid::new_v4().to_string();
        let ts = now_ms();
        let changed = self
            .conn()
            .execute(
                "INSERT INTO sessions (id, title, created_at, updated_at, project_dir, extra_dirs, model, agent, assistant, read_only, autonomous, in_project, knowledge, parent_id, parent_call_id, profile, mcp_off, tools_off)
                 SELECT ?1, ?2, ?3, ?3, project_dir, extra_dirs, ?4, 1, assistant, ?5, CASE WHEN ?5 THEN 0 ELSE autonomous END, CASE WHEN ?5 THEN 0 ELSE in_project END, knowledge, id, ?6, profile, mcp_off, tools_off FROM sessions WHERE id = ?7",
                params![id, title, ts, model, read_only as i64, call_id, parent_id],
            )
            .map_err(|e| RusqliteError(e.to_string()))?;
        if changed == 0 {
            return Err(RusqliteError(tr!("db.no-session", parent_id)));
        }
        self.list_sessions()?.into_iter().find(|s| s.id == id).ok_or_else(|| RusqliteError(tr!("db.subtask-gone")))
    }

    /// The session's folders, the project first (empty when it has none or does not exist).
    pub fn folders(&self, id: &str) -> Vec<String> {
        self.conn()
            .query_row("SELECT project_dir, extra_dirs FROM sessions WHERE id = ?1", params![id], |r| {
                Ok((r.get::<_, Option<String>>(0)?, extra_dirs(r.get(1)?)))
            })
            .ok()
            .and_then(|(project, extra)| Some(std::iter::once(project?).chain(extra).collect()))
            .unwrap_or_default()
    }

    /// The project's check command and whether it runs after the agent's edits.
    pub fn project_check(&self, project_dir: &str) -> Option<(String, bool)> {
        let sql = "SELECT command, enabled FROM project_checks WHERE project_dir = ?1";
        self.conn().query_row(sql, params![project_dir], |r| Ok((r.get(0)?, r.get(1)?))).ok()
    }

    pub fn set_project_check(&self, project_dir: &str, command: &str, enabled: bool) -> Result<(), RusqliteError> {
        let sql = "INSERT INTO project_checks (project_dir, command, enabled) VALUES (?1, ?2, ?3)
                   ON CONFLICT(project_dir) DO UPDATE SET command = ?2, enabled = ?3";
        self.conn()
            .execute(sql, params![project_dir, command.trim(), enabled])
            .map_err(|e| RusqliteError(e.to_string()))?;
        Ok(())
    }

    /// A copy of a project (git worktree) starts with the project's check command and switches.
    pub fn copy_project_settings(&self, from: &str, to: &str) -> Result<(), RusqliteError> {
        let conn = self.conn();
        for sql in [
            "INSERT OR REPLACE INTO project_checks (project_dir, command, enabled)
             SELECT ?2, command, enabled FROM project_checks WHERE project_dir = ?1",
            "INSERT OR IGNORE INTO project_kit_off (project_dir, path)
             SELECT ?2, path FROM project_kit_off WHERE project_dir = ?1",
        ] {
            conn.execute(sql, params![from, to]).map_err(|e| RusqliteError(e.to_string()))?;
        }
        Ok(())
    }

    /// Chats that worked in a removed copy go back to the project itself.
    pub fn move_project(&self, from: &str, to: &str) -> Result<(), RusqliteError> {
        let conn = self.conn();
        for (sql, values) in [
            ("UPDATE sessions SET project_dir = ?2 WHERE project_dir = ?1", params![from, to]),
            ("DELETE FROM project_checks WHERE project_dir = ?1", params![from]),
            ("DELETE FROM project_kit_off WHERE project_dir = ?1", params![from]),
        ] {
            conn.execute(sql, values).map_err(|e| RusqliteError(e.to_string()))?;
        }
        Ok(())
    }

    /// Paths of the project's `.agents` files that are switched off.
    pub fn kit_off(&self, project_dir: &str) -> std::collections::HashSet<String> {
        let guard = self.conn();
        let Ok(mut stmt) = guard.prepare("SELECT path FROM project_kit_off WHERE project_dir = ?1") else {
            return Default::default();
        };
        let rows = stmt.query_map(params![project_dir], |r| r.get(0));
        rows.map(|r| r.flatten().collect()).unwrap_or_default()
    }

    pub fn set_kit_enabled(&self, project_dir: &str, path: &str, enabled: bool) -> Result<(), RusqliteError> {
        let sql = if enabled {
            "DELETE FROM project_kit_off WHERE project_dir = ?1 AND path = ?2"
        } else {
            "INSERT OR IGNORE INTO project_kit_off (project_dir, path) VALUES (?1, ?2)"
        };
        self.conn().execute(sql, params![project_dir, path]).map_err(|e| RusqliteError(e.to_string()))?;
        Ok(())
    }

    pub fn list_sessions(&self) -> Result<Vec<Session>, RusqliteError> {
        let guard = self.conn();
        let mut stmt = guard
            .prepare("SELECT id, title, created_at, updated_at, project_dir, model, agent, assistant, read_only, pinned_at, parent_id, parent_call_id, forked, autonomous, extra_dirs, knowledge, profile, lean_tools, mcp_off, tools_off, in_project FROM sessions ORDER BY updated_at DESC")
            .map_err(|e| RusqliteError(e.to_string()))?;
        let rows = stmt
            .query_map([], |r| {
                Ok(Session {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    created_at: r.get(2)?,
                    updated_at: r.get(3)?,
                    project_dir: r.get(4)?,
                    model: r.get(5)?,
                    agent: r.get::<_, Option<i64>>(6)?.map(|v| v != 0),
                    assistant: r.get(7)?,
                    read_only: r.get::<_, i64>(8)? != 0,
                    pinned_at: r.get(9)?,
                    parent_id: r.get(10)?,
                    parent_call_id: r.get(11)?,
                    forked: r.get::<_, i64>(12)? != 0,
                    autonomous: r.get::<_, i64>(13)? != 0,
                    extra_dirs: extra_dirs(r.get(14)?),
                    knowledge: json_list(r.get(15)?),
                    profile: r.get(16)?,
                    lean_tools: r.get::<_, i64>(17)? != 0,
                    mcp_off: json_list(r.get(18)?),
                    tools_off: json_list(r.get(19)?),
                    in_project: r.get::<_, i64>(20)? != 0,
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
            .execute("UPDATE sessions SET title = ?2, updated_at = ?3 WHERE id = ?1", params![id, title, now_ms()])
            .map_err(|e| RusqliteError(e.to_string()))?;
        Ok(())
    }

    /// Deletes a session and its subtasks (they belong to it); returns the ids removed, the
    /// session first.
    pub fn delete_session(&self, id: &str) -> Result<Vec<String>, RusqliteError> {
        let mut conn = self.conn();
        let tx = conn.transaction().map_err(|e| RusqliteError(e.to_string()))?;
        let mut ids = vec![id.to_string()];
        {
            let mut stmt = tx
                .prepare("SELECT id FROM sessions WHERE parent_id = ?1 ORDER BY created_at")
                .map_err(|e| RusqliteError(e.to_string()))?;
            let children = stmt
                .query_map(params![id], |r| r.get::<_, String>(0))
                .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
                .map_err(|e| RusqliteError(e.to_string()))?;
            ids.extend(children);
        }
        for sid in &ids {
            tx.execute("DELETE FROM sessions WHERE id = ?1", params![sid]).map_err(|e| RusqliteError(e.to_string()))?;
        }
        tx.commit().map_err(|e| RusqliteError(e.to_string()))?;
        Ok(ids)
    }

    #[allow(clippy::too_many_arguments)] // one row of `messages`; a `NewMessage` struct is planned (DEVELOPMENT: utrzymanie)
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
        insert_message(&self.conn(), session_id, role, content, tool_calls, tool_call_id, tool_name, is_error)
    }

    /// A model's reply with its model, reasoning, stats and stop flag: all stored, or nothing.
    pub fn add_reply(&self, session_id: &str, reply: &NewReply<'_>) -> Result<i64, RusqliteError> {
        let err = |e: rusqlite::Error| RusqliteError(e.to_string());
        let mut conn = self.conn();
        let tx = conn.transaction().map_err(err)?;
        let id = insert_message(&tx, session_id, "assistant", reply.content, None, None, None, false)?.id;
        let s = &reply.stats;
        tx.execute(
            "UPDATE messages SET model = ?2, reasoning = ?3, reasoning_ms = ?4, cancelled = ?5, prompt_tokens = ?6,
                 completion_tokens = ?7, first_token_ms = ?8, gen_ms = ?9, hit_limit = ?10 WHERE id = ?1",
            params![
                id,
                reply.model,
                reply.reasoning.filter(|r| !r.is_empty()),
                reply.reasoning_ms,
                reply.cancelled as i64,
                s.prompt_tokens,
                s.completion_tokens,
                s.first_token_ms,
                s.gen_ms,
                s.hit_limit,
            ],
        )
        .map_err(err)?;
        tx.commit().map_err(err)?;
        Ok(id)
    }

    /// The id of the session's last question.
    pub fn last_question_id(&self, session_id: &str) -> Option<i64> {
        self.conn()
            .query_row(
                "SELECT MAX(id) FROM messages WHERE session_id = ?1 AND role = 'user'",
                params![session_id],
                |r| r.get(0),
            )
            .ok()
            .flatten()
    }

    /// The user's question with its files: both stored, or neither.
    pub fn add_question(&self, session_id: &str, content: &str, files: &[Prepared]) -> Result<Message, RusqliteError> {
        let mut conn = self.conn();
        let tx = conn.transaction().map_err(|e| RusqliteError(e.to_string()))?;
        let mut m = insert_message(&tx, session_id, "user", content, None, None, None, false)?;
        m.attachments = insert_attachments(&tx, m.id, files)?;
        tx.commit().map_err(|e| RusqliteError(e.to_string()))?;
        Ok(m)
    }
}

#[allow(clippy::too_many_arguments, reason = "one column each, as in add_message")]
fn insert_message(
    conn: &Connection,
    session_id: &str,
    role: &str,
    content: &str,
    tool_calls: Option<&str>,
    tool_call_id: Option<&str>,
    tool_name: Option<&str>,
    is_error: bool,
) -> Result<Message, RusqliteError> {
    let ts = now_ms();
    conn.execute(
        "INSERT INTO messages (session_id, role, content, tool_calls, tool_call_id, tool_name, is_error, timestamp)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
        params![session_id, role, content, tool_calls, tool_call_id, tool_name, is_error as i64, ts],
    )
    .map_err(|e| RusqliteError(e.to_string()))?;
    let id = conn.last_insert_rowid();
    conn.execute("UPDATE sessions SET updated_at = ?2 WHERE id = ?1", params![session_id, ts])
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
        attachments: Vec::new(),
        stats: None,
        checkpoint: None,
        context: None,
        context_files: Vec::new(),
    })
}

impl Db {
    /// The Ctrl+K search: sessions whose title matches (most recently active first), then every
    /// user/assistant message and attachment name that matches, newest first. Matching is done
    /// here (`search::find`: case and Polish letters ignored), not with SQL `LIKE`.
    pub fn search_messages(&self, query: &str) -> Result<crate::search::MessageSearch, RusqliteError> {
        use crate::search::{excerpt, excerpt_with, Excerpt, MessageHit, MessageSearch, Needle, MAX_HITS};
        let mut found = MessageSearch { hits: Vec::new(), total: 0 };
        if query.trim().is_empty() {
            return Ok(found);
        }
        let needle = Needle::new(query);
        // Every match counts; only the ones shown get an excerpt.
        let mut push = |text: &str, whole: bool, hit: &dyn Fn(Excerpt) -> MessageHit| {
            if !needle.is_in(text) {
                return;
            }
            found.total += 1;
            if found.hits.len() < MAX_HITS {
                let around =
                    if whole { excerpt_with(text, query, usize::MAX, usize::MAX) } else { excerpt(text, query) };
                found.hits.extend(around.map(hit));
            }
        };
        let guard = self.reader();
        let err = |e: rusqlite::Error| RusqliteError(e.to_string());
        let mut titles = std::collections::HashMap::new();
        let mut stmt =
            guard.prepare("SELECT id, title, updated_at FROM sessions ORDER BY updated_at DESC").map_err(err)?;
        let mut rows = stmt.query([]).map_err(err)?;
        while let Some(r) = rows.next().map_err(err)? {
            let (session_id, title, at): (String, String, i64) =
                (r.get(0).map_err(err)?, r.get(1).map_err(err)?, r.get(2).map_err(err)?);
            push(&title, true, &|e| MessageHit {
                session_id: session_id.clone(),
                title: title.clone(),
                message_id: None,
                role: String::new(),
                before: e.before,
                matched: e.matched,
                after: e.after,
                at,
            });
            titles.insert(session_id, title);
        }
        let mut check = |session_id: &str, id: i64, role: &str, text: &str, at: i64| {
            push(text, false, &|e| MessageHit {
                session_id: session_id.to_string(),
                title: titles.get(session_id).cloned().unwrap_or_default(),
                message_id: Some(id),
                role: role.to_string(),
                before: e.before,
                matched: e.matched,
                after: e.after,
                at,
            })
        };
        let mut stmt = guard
            .prepare(
                "SELECT m.id, m.session_id, a.name, m.timestamp FROM attachments a
                   JOIN messages m ON m.id = a.message_id ORDER BY m.id DESC, a.id",
            )
            .map_err(err)?;
        let files: Vec<(i64, String, String, i64)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .map_err(err)?
            .collect::<Result<_, _>>()
            .map_err(err)?;
        let mut files = files.into_iter().peekable();
        // Newest first straight from the table: sorting would copy every text. File names join
        // in at the place of their message.
        let mut stmt = guard
            .prepare(
                "SELECT id, session_id, role, content, timestamp FROM messages
                 WHERE role IN ('user','assistant') ORDER BY id DESC",
            )
            .map_err(err)?;
        let mut rows = stmt.query([]).map_err(err)?;
        while let Some(r) = rows.next().map_err(err)? {
            let text = |i: usize| r.get_ref(i).and_then(|v| v.as_str().map_err(rusqlite::Error::from)).map_err(err);
            let id: i64 = r.get(0).map_err(err)?;
            while let Some((id, session_id, name, at)) = files.next_if(|f| f.0 > id) {
                check(&session_id, id, "file", &name, at);
            }
            check(text(1)?, id, text(2)?, text(3)?, r.get(4).map_err(err)?);
        }
        for (id, session_id, name, at) in files {
            check(&session_id, id, "file", &name, at);
        }
        Ok(found)
    }

    /// Removes every message of the session after `message_id` (regenerate / edit).
    pub fn truncate_after(&self, session_id: &str, message_id: i64) -> Result<(), RusqliteError> {
        truncate_in(&self.conn(), session_id, message_id)
    }

    /// Saves (replaces) the session's summary of the messages up to `upto`.
    pub fn set_summary(&self, session_id: &str, text: &str, upto: i64) -> Result<SessionSummary, RusqliteError> {
        let created_at = now_ms();
        self.conn()
            .execute(
                "INSERT INTO session_summaries (session_id, upto, summary, created_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(session_id) DO UPDATE SET upto = ?2, summary = ?3, created_at = ?4",
                params![session_id, upto, text, created_at],
            )
            .map_err(|e| RusqliteError(e.to_string()))?;
        Ok(SessionSummary { upto, text: text.to_string(), created_at })
    }

    pub fn summary_of(&self, session_id: &str) -> Result<Option<SessionSummary>, RusqliteError> {
        let conn = self.conn();
        let mut stmt = conn
            .prepare("SELECT upto, summary, created_at FROM session_summaries WHERE session_id = ?1")
            .map_err(|e| RusqliteError(e.to_string()))?;
        let mut rows = stmt
            .query_map(params![session_id], |r| {
                Ok(SessionSummary { upto: r.get(0)?, text: r.get(1)?, created_at: r.get(2)? })
            })
            .map_err(|e| RusqliteError(e.to_string()))?;
        rows.next().transpose().map_err(|e| RusqliteError(e.to_string()))
    }

    /// Appends text to a stored message ("Kontynuuj" after a reply cut off by max_tokens).
    pub fn append_content(&self, session_id: &str, message_id: i64, more: &str) -> Result<(), RusqliteError> {
        let changed = self
            .conn()
            .execute(
                "UPDATE messages SET content = content || ?3 WHERE session_id = ?1 AND id = ?2",
                params![session_id, message_id, more],
            )
            .map_err(|e| RusqliteError(e.to_string()))?;
        if changed == 0 {
            return Err(RusqliteError(format!("no message {message_id} in session")));
        }
        Ok(())
    }

    /// Replaces the text of a stored message (an edited user message).
    pub fn set_content(&self, session_id: &str, message_id: i64, content: &str) -> Result<(), RusqliteError> {
        let changed = self
            .conn()
            .execute(
                "UPDATE messages SET content = ?3 WHERE session_id = ?1 AND id = ?2",
                params![session_id, message_id, content],
            )
            .map_err(|e| RusqliteError(e.to_string()))?;
        if changed == 0 {
            return Err(RusqliteError(format!("no message {message_id} in session")));
        }
        Ok(())
    }

    /// User and assistant messages written at or after `since_ms` (`None` = all), oldest first,
    /// with what the statistics need (`stats::summarize`).
    pub fn usage_rows(&self, since_ms: Option<i64>) -> Result<Vec<crate::stats::UsageRow>, RusqliteError> {
        let err = |e: rusqlite::Error| RusqliteError(e.to_string());
        let guard = self.reader();
        let mut stmt = guard
            .prepare(
                "SELECT session_id, role, timestamp, model, COALESCE(tool_calls, '') <> '',                         prompt_tokens, completion_tokens, first_token_ms, gen_ms                  FROM messages WHERE role IN ('user', 'assistant') AND timestamp >= ?1 ORDER BY timestamp",
            )
            .map_err(err)?;
        let rows = stmt
            .query_map(params![since_ms.unwrap_or(i64::MIN)], |r| {
                let ts: i64 = r.get(2)?;
                let day = chrono::DateTime::from_timestamp_millis(ts)
                    .map(|t| t.with_timezone(&chrono::Local).date_naive())
                    .unwrap_or_default();
                Ok(crate::stats::UsageRow {
                    session_id: r.get(0)?,
                    role: r.get(1)?,
                    day,
                    model: r.get::<_, Option<String>>(3)?.filter(|m| !m.trim().is_empty()),
                    tool_step: r.get(4)?,
                    prompt_tokens: r.get(5)?,
                    completion_tokens: r.get(6)?,
                    first_token_ms: r.get(7)?,
                    gen_ms: r.get(8)?,
                })
            })
            .map_err(err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(err)
    }

    /// Token counts and timing of a stored reply.
    pub fn set_stats(&self, message_id: i64, s: &crate::stream::ReplyStats) -> Result<(), RusqliteError> {
        self.conn()
            .execute(
                "UPDATE messages SET prompt_tokens = ?2, completion_tokens = ?3, first_token_ms = ?4, gen_ms = ?5, hit_limit = ?6 WHERE id = ?1",
                params![message_id, s.prompt_tokens, s.completion_tokens, s.first_token_ms, s.gen_ms, s.hit_limit],
            )
            .map_err(|e| RusqliteError(e.to_string()))?;
        Ok(())
    }

    /// Stores files attached to a message (in the order given).
    pub fn add_attachments(&self, message_id: i64, files: &[Prepared]) -> Result<Vec<AttachmentInfo>, RusqliteError> {
        insert_attachments(&self.conn(), message_id, files)
    }
}

fn insert_attachments(
    conn: &Connection,
    message_id: i64,
    files: &[Prepared],
) -> Result<Vec<AttachmentInfo>, RusqliteError> {
    let mut out = Vec::with_capacity(files.len());
    for f in files {
        conn.execute(
            "INSERT INTO attachments (message_id, name, mime, kind, size, truncated, text, data, excerpted)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![
                message_id,
                f.name,
                f.mime,
                f.kind.as_str(),
                f.size as i64,
                f.truncated as i64,
                f.text,
                (f.kind == Kind::Image).then_some(&f.data),
                f.excerpted as i64,
            ],
        )
        .map_err(|e| RusqliteError(e.to_string()))?;
        out.push(AttachmentInfo {
            id: conn.last_insert_rowid(),
            name: f.name.clone(),
            mime: f.mime.clone(),
            kind: f.kind.as_str().into(),
            size: f.size as i64,
            chars: f.text.chars().count() as i64,
            truncated: f.truncated,
            excerpted: f.excerpted,
        });
    }
    Ok(out)
}

impl Db {
    /// Full attachments of a session's messages (with text and image bytes), by message id.
    /// Files of the session's messages newer than `after` (a summary's `upto`; 0 = all): what a
    /// summary covers is never sent again, so its files are not read.
    pub fn attachment_contents(
        &self,
        session_id: &str,
        after: i64,
    ) -> Result<std::collections::HashMap<i64, Vec<Prepared>>, RusqliteError> {
        let guard = self.conn();
        let mut stmt = guard
            .prepare(
                "SELECT a.message_id, a.name, a.mime, a.kind, a.size, a.truncated, a.text, a.data, a.excerpted
                 FROM attachments a JOIN messages m ON m.id = a.message_id
                 WHERE m.session_id = ?1 AND m.id > ?2 ORDER BY a.id",
            )
            .map_err(|e| RusqliteError(e.to_string()))?;
        let rows = stmt
            .query_map(params![session_id, after], |r| {
                let kind: String = r.get(3)?;
                Ok((
                    r.get::<_, i64>(0)?,
                    Prepared {
                        name: r.get(1)?,
                        mime: r.get(2)?,
                        kind: if kind == "image" { Kind::Image } else { Kind::Text },
                        size: r.get::<_, i64>(4)? as usize,
                        truncated: r.get::<_, i64>(5)? != 0,
                        excerpted: r.get::<_, i64>(8)? != 0,
                        text: r.get(6)?,
                        data: r.get::<_, Option<Vec<u8>>>(7)?.unwrap_or_default(),
                    },
                ))
            })
            .map_err(|e| RusqliteError(e.to_string()))?;
        let mut out: std::collections::HashMap<i64, Vec<Prepared>> = Default::default();
        for row in rows {
            let (id, p) = row.map_err(|e| RusqliteError(e.to_string()))?;
            out.entry(id).or_default().push(p);
        }
        Ok(out)
    }

    /// An image attachment as a `data:` URL (thumbnails in the chat history).
    pub fn attachment_image(&self, id: i64) -> Result<Option<String>, RusqliteError> {
        self.conn()
            .query_row("SELECT mime, data FROM attachments WHERE id = ?1 AND kind = 'image'", params![id], |r| {
                Ok(crate::attachments::image_data_url(&r.get::<_, String>(0)?, &r.get::<_, Vec<u8>>(1)?))
            })
            .map(Some)
            .or_else(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                e => Err(RusqliteError(e.to_string())),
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
            .execute("UPDATE messages SET cancelled = 1 WHERE id = ?1", params![message_id])
            .map_err(|e| RusqliteError(e.to_string()))?;
        Ok(())
    }

    pub fn messages_of(&self, session_id: &str) -> Result<Vec<Message>, RusqliteError> {
        let guard = self.conn();
        let mut stmt = guard
            .prepare(
                "SELECT id, role, content, tool_calls, tool_call_id, tool_name, is_error, timestamp, cancelled, reasoning, reasoning_ms, model,
                        prompt_tokens, completion_tokens, first_token_ms, gen_ms, hit_limit, context, context_files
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
                    attachments: Vec::new(),
                    stats: Some(crate::stream::ReplyStats {
                        prompt_tokens: r.get(12)?,
                        completion_tokens: r.get(13)?,
                        first_token_ms: r.get(14)?,
                        gen_ms: r.get(15)?,
                        hit_limit: r.get(16)?,
                    })
                    .filter(|s| !s.is_empty()),
                    checkpoint: None,
                    context: r.get(17)?,
                    context_files: json_list(r.get(18)?),
                })
            })
            .map_err(|e| RusqliteError(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| RusqliteError(e.to_string()))?);
        }
        let mut stmt = guard
            .prepare(
                "SELECT a.message_id, a.id, a.name, a.mime, a.kind, a.size, length(a.text), a.truncated, a.excerpted
                 FROM attachments a JOIN messages m ON m.id = a.message_id
                 WHERE m.session_id = ?1 ORDER BY a.id",
            )
            .map_err(|e| RusqliteError(e.to_string()))?;
        let infos = stmt
            .query_map(params![session_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    AttachmentInfo {
                        id: r.get(1)?,
                        name: r.get(2)?,
                        mime: r.get(3)?,
                        kind: r.get(4)?,
                        size: r.get(5)?,
                        chars: r.get(6)?,
                        truncated: r.get::<_, i64>(7)? != 0,
                        excerpted: r.get::<_, i64>(8)? != 0,
                    },
                ))
            })
            .map_err(|e| RusqliteError(e.to_string()))?;
        for info in infos {
            let (message_id, info) = info.map_err(|e| RusqliteError(e.to_string()))?;
            if let Some(m) = out.iter_mut().find(|m| m.id == message_id) {
                m.attachments.push(info);
            }
        }
        let mut stmt = guard
            .prepare(
                "SELECT m.id, c.id, c.restored, f.path FROM messages m
                 JOIN checkpoints c ON c.id = m.checkpoint_id
                 JOIN checkpoint_files f ON f.checkpoint_id = c.id
                 WHERE m.session_id = ?1 ORDER BY f.path",
            )
            .map_err(|e| RusqliteError(e.to_string()))?;
        let files = stmt
            .query_map(params![session_id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)? != 0, r.get::<_, String>(3)?))
            })
            .map_err(|e| RusqliteError(e.to_string()))?;
        for row in files {
            let (message_id, id, restored, path) = row.map_err(|e| RusqliteError(e.to_string()))?;
            if let Some(m) = out.iter_mut().find(|m| m.id == message_id) {
                m.checkpoint.get_or_insert_with(|| CheckpointInfo { id, files: Vec::new(), restored }).files.push(path);
            }
        }
        Ok(out)
    }

    /// Keeps a file's content (or that it did not exist) before the agent changes it — once per
    /// checkpoint, so restoring brings back the state from before the whole reply.
    pub fn backup_file(&self, session_id: &str, checkpoint_id: &str, path: &Path) -> Result<(), String> {
        let key = path.display().to_string();
        let conn = self.conn();
        let known = conn
            .prepare("SELECT 1 FROM checkpoint_files WHERE checkpoint_id = ?1 AND path = ?2")
            .and_then(|mut s| s.exists(params![checkpoint_id, key]))
            .map_err(|e| e.to_string())?;
        if known {
            return Ok(());
        }
        let content = match std::fs::metadata(path) {
            Ok(meta) if meta.len() > MAX_BACKUP_BYTES => {
                return Err(tr!("db.too-large-to-back-up", key, mb = MAX_BACKUP_BYTES / 1024 / 1024))
            }
            Ok(_) => Some(std::fs::read(path).map_err(|e| tr!("db.cannot-read", key, e))?),
            Err(_) => None,
        };
        conn.execute(
            "INSERT OR IGNORE INTO checkpoints (id, session_id, created_at) VALUES (?1, ?2, ?3)",
            params![checkpoint_id, session_id, now_ms()],
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO checkpoint_files (checkpoint_id, path, existed, content) VALUES (?1, ?2, ?3, ?4)",
            params![checkpoint_id, key, content.is_some(), content],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Whether the checkpoint holds any file (the agent tried to change something).
    pub fn checkpoint_exists(&self, checkpoint_id: &str) -> bool {
        self.conn()
            .prepare("SELECT 1 FROM checkpoint_files WHERE checkpoint_id = ?1")
            .and_then(|mut s| s.exists(params![checkpoint_id]))
            .unwrap_or(false)
    }

    pub fn set_message_checkpoint(&self, message_id: i64, checkpoint_id: &str) -> Result<(), RusqliteError> {
        self.conn()
            .execute("UPDATE messages SET checkpoint_id = ?2 WHERE id = ?1", params![message_id, checkpoint_id])
            .map_err(|e| RusqliteError(e.to_string()))?;
        Ok(())
    }

    /// Housekeeping in the background (`commands::data::backup_scheduler`): old file backups go
    /// (`prune_checkpoints`) and room left by deleted data goes back to the disk.
    pub fn tidy(&self, now: i64) -> Result<Tidied, String> {
        let checkpoints = self.prune_checkpoints(now, CHECKPOINT_DAYS, CHECKPOINT_BUDGET)?;
        let freed_bytes = self.give_room_back(now)?;
        Ok(Tidied { checkpoints, freed_bytes })
    }

    /// Removes file backups older than `days`, then the oldest beyond `budget` bytes; replies that
    /// pointed at them no longer offer to undo. Returns how many were removed.
    pub fn prune_checkpoints(&self, now: i64, days: i64, budget: i64) -> Result<usize, String> {
        let mut conn = self.conn();
        let tx = conn.transaction().map_err(sql_err)?;
        let sizes: Vec<(String, i64, i64)> = {
            let mut st = tx
                .prepare(
                    "SELECT c.id, c.created_at, COALESCE(SUM(COALESCE(LENGTH(f.content), 0) + COALESCE(LENGTH(f.after_content), 0)), 0) FROM checkpoints c
                     LEFT JOIN checkpoint_files f ON f.checkpoint_id = c.id
                     GROUP BY c.id ORDER BY c.created_at DESC",
                )
                .map_err(sql_err)?;
            let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(sql_err)?;
            rows.collect::<Result<_, _>>().map_err(sql_err)?
        };
        let oldest_kept = now - days * 86_400_000;
        let mut used = 0i64;
        let mut gone = 0;
        for (id, created_at, size) in sizes {
            used += size;
            if created_at < oldest_kept || used > budget {
                tx.execute("DELETE FROM checkpoints WHERE id = ?1", params![id]).map_err(sql_err)?;
                gone += 1;
            }
        }
        if gone > 0 {
            tx.execute(
                "UPDATE messages SET checkpoint_id = NULL
                 WHERE checkpoint_id IS NOT NULL AND checkpoint_id NOT IN (SELECT id FROM checkpoints)",
                [],
            )
            .map_err(sql_err)?;
        }
        tx.commit().map_err(sql_err)?;
        Ok(gone)
    }

    /// Gives the room of deleted rows back to the disk. A database made before `auto_vacuum` was
    /// set is rewritten once (`VACUUM`) when enough room is free, and gives room back by itself after.
    /// A rewrite that fails is not tried again before `REWRITE_RETRY_MS`.
    pub fn give_room_back(&self, now: i64) -> Result<i64, String> {
        use std::sync::atomic::Ordering;
        let conn = self.conn();
        let pragma = |name: &str| conn.query_row(&format!("PRAGMA {name}"), [], |r| r.get::<_, i64>(0));
        let free = || -> rusqlite::Result<i64> { Ok(pragma("freelist_count")? * pragma("page_size")?) };
        let before = free().map_err(sql_err)?;
        if before == 0 {
            return Ok(0);
        }
        if pragma("auto_vacuum").map_err(sql_err)? == 2 {
            // One page per step: run it to the end.
            let mut st = conn.prepare("PRAGMA incremental_vacuum").map_err(sql_err)?;
            let mut rows = st.query([]).map_err(sql_err)?;
            while rows.next().map_err(sql_err)?.is_some() {}
        } else if before >= REWRITE_AT_BYTES && now >= self.rewrite_after.load(Ordering::Relaxed) {
            if let Err(e) = conn.execute_batch("PRAGMA auto_vacuum=INCREMENTAL; VACUUM;") {
                self.rewrite_after.store(now + REWRITE_RETRY_MS, Ordering::Relaxed);
                return Err(sql_err(e));
            }
        } else {
            return Ok(0);
        }
        // In WAL mode the file shrinks once the log is written back.
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);").map_err(sql_err)?;
        Ok(before - free().map_err(sql_err)?)
    }
}

/// What `Db::add_reply` stores.
#[derive(Default)]
pub struct NewReply<'a> {
    pub content: &'a str,
    pub model: &'a str,
    pub reasoning: Option<&'a str>,
    pub reasoning_ms: Option<i64>,
    pub stats: crate::stream::ReplyStats,
    pub cancelled: bool,
}

/// Removes every message of the session after `message_id`, with what no longer matches.
pub(crate) fn truncate_in(conn: &Connection, session_id: &str, message_id: i64) -> Result<(), RusqliteError> {
    conn.execute("DELETE FROM messages WHERE session_id = ?1 AND id > ?2", params![session_id, message_id])
        .map_err(|e| RusqliteError(e.to_string()))?;
    // A summary that covers removed messages no longer matches the conversation.
    conn.execute("DELETE FROM session_summaries WHERE session_id = ?1 AND upto > ?2", params![session_id, message_id])
        .map_err(|e| RusqliteError(e.to_string()))?;
    // Versions of questions that are gone go with them.
    conn.execute(
        "DELETE FROM reply_versions WHERE session_id = ?1 AND user_message_id > ?2",
        params![session_id, message_id],
    )
    .map_err(|e| RusqliteError(e.to_string()))?;
    Ok(())
}

/// A list stored as JSON (NULL = empty).
fn json_list<T: serde::de::DeserializeOwned>(stored: Option<String>) -> Vec<T> {
    stored.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// `sessions.extra_dirs` (a JSON list; NULL = none).
fn extra_dirs(stored: Option<String>) -> Vec<String> {
    stored.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Brings databases created by older versions up to the current schema.
fn migrate(conn: &Connection) -> rusqlite::Result<()> {
    add_column_to(conn, "knowledge_bases", "checked_at", "INTEGER")?;
    add_column_to(conn, "knowledge_bases", "refresh_error", "TEXT")?;
    add_column_to(conn, "sessions", "project_dir", "TEXT")?;
    add_column_to(conn, "sessions", "extra_dirs", "TEXT")?;
    add_column_to(conn, "sessions", "model", "TEXT")?;
    add_column_to(conn, "sessions", "agent", "INTEGER")?;
    add_column_to(conn, "sessions", "assistant", "TEXT")?;
    add_column_to(conn, "sessions", "profile", "TEXT")?;
    add_column_to(conn, "scheduled_tasks", "profile", "TEXT")?;
    add_column_to(conn, "sessions", "read_only", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_to(conn, "sessions", "autonomous", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_to(conn, "sessions", "in_project", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_to(conn, "sessions", "lean_tools", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_to(conn, "sessions", "pinned_at", "INTEGER")?;
    add_column_to(conn, "sessions", "parent_id", "TEXT")?;
    add_column_to(conn, "sessions", "parent_call_id", "TEXT")?;
    if add_column_to(conn, "sessions", "forked", "INTEGER NOT NULL DEFAULT 0")? {
        // Branches made before the column were recognised by their (then Polish) title.
        conn.execute("UPDATE sessions SET forked = 1 WHERE title LIKE '% · gałąź'", [])?;
    }
    add_column_to(conn, "sessions", "knowledge", "TEXT")?;
    add_column_to(conn, "sessions", "mcp_off", "TEXT")?;
    add_column_to(conn, "sessions", "tools_off", "TEXT")?;
    add_column_to(conn, "attachments", "excerpted", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_to(conn, "checkpoint_files", "after_state", "INTEGER")?;
    add_column_to(conn, "checkpoint_files", "after_content", "BLOB")?;
    add_column_if_missing(conn, "context", "TEXT")?;
    add_column_if_missing(conn, "context_files", "TEXT")?;
    add_column_if_missing(conn, "checkpoint_id", "TEXT")?;
    add_column_if_missing(conn, "cancelled", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_if_missing(conn, "reasoning", "TEXT")?;
    add_column_if_missing(conn, "reasoning_ms", "INTEGER")?;
    add_column_if_missing(conn, "model", "TEXT")?;
    for column in ["prompt_tokens", "completion_tokens", "first_token_ms", "gen_ms"] {
        add_column_if_missing(conn, column, "INTEGER")?;
    }
    add_column_if_missing(conn, "hit_limit", "INTEGER NOT NULL DEFAULT 0")?;
    Ok(())
}

fn add_column_if_missing(conn: &Connection, column: &str, decl: &str) -> rusqlite::Result<()> {
    add_column_to(conn, "messages", column, decl).map(|_| ())
}

/// Adds the column when the table lacks it; `true` = it was added now.
fn add_column_to(conn: &Connection, table: &str, column: &str, decl: &str) -> rusqlite::Result<bool> {
    let exists =
        conn.prepare(&format!("SELECT 1 FROM pragma_table_info('{table}') WHERE name = ?1"))?.exists([column])?;
    if !exists {
        conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {decl};"))?;
    }
    Ok(!exists)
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
    fn attachments_are_stored_with_their_message_and_go_with_the_session() {
        use crate::attachments::{prepare, tests::PNG_1PX};
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("x").unwrap();
        let m = db.add_message(&s.id, "user", "co tu jest?", None, None, None, false).unwrap();
        let files = vec![prepare("foto.png", PNG_1PX).unwrap(), prepare("notatka.txt", "zażółć".as_bytes()).unwrap()];
        let infos = db.add_attachments(m.id, &files).unwrap();

        let listed = db.messages_of(&s.id).unwrap();
        assert_eq!(listed[0].attachments, infos);
        assert_eq!(infos[0].kind, "image");
        assert_eq!(infos[1].chars, 6);

        let full = db.attachment_contents(&s.id, 0).unwrap();
        assert_eq!(full[&m.id], files);
        // Messages a summary already covers do not load their files again.
        let later = db.add_message(&s.id, "user", "a to?", None, None, None, false).unwrap();
        db.add_attachments(later.id, &files[1..]).unwrap();
        let after = db.attachment_contents(&s.id, m.id).unwrap();
        assert_eq!(after.keys().copied().collect::<Vec<_>>(), vec![later.id]);
        assert!(db.attachment_image(infos[0].id).unwrap().unwrap().starts_with("data:image/png;base64,"));
        assert_eq!(db.attachment_image(infos[1].id).unwrap(), None, "text files have no image");

        db.delete_session(&s.id).unwrap();
        assert!(db.attachment_contents(&s.id, 0).unwrap().is_empty());
        assert_eq!(db.attachment_image(infos[0].id).unwrap(), None, "deleted with the session");
    }

    #[test]
    fn messages_are_found_by_text_and_file_names_but_not_tool_output() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let a = db.create_session("A").unwrap();
        let b = db.create_session("B").unwrap();
        let c = db.create_session("C").unwrap();
        db.add_message(&a.id, "user", "Jak działa INDEKS w SQLite?", None, None, None, false).unwrap();
        db.add_message(&b.id, "tool", "indeks w wyniku narzędzia", None, None, None, false).unwrap();
        let m = db.add_message(&c.id, "user", "zobacz", None, None, None, false).unwrap();
        db.add_attachments(m.id, &[crate::attachments::prepare("raport_100%.txt", b"x").unwrap()]).unwrap();

        let ids = |q: &str| db.search_messages(q).unwrap().hits.into_iter().map(|h| h.session_id).collect::<Vec<_>>();
        assert_eq!(ids("indeks"), vec![a.id.clone()], "tool output is not searched");
        assert_eq!(ids("100%"), vec![c.id.clone()], "% is literal");
        assert!(ids("_").contains(&c.id), "_ is literal");
        assert!(ids("  ").is_empty());
        let file = db.search_messages("raport").unwrap().hits.remove(0);
        assert_eq!((file.message_id, file.role.as_str(), file.matched.as_str()), (Some(m.id), "file", "raport"));
    }

    #[test]
    fn the_search_lists_title_matches_first_then_every_matching_message_newest_first() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let a = db.create_session("Serwer w Łodzi").unwrap();
        let b = db.create_session("Inna").unwrap();
        let q1 = db.add_message(&a.id, "user", "Jak postawić serwer w Łodzi?", None, None, None, false).unwrap();
        let r1 = db
            .add_message(&a.id, "assistant", "W ŁODZI uruchom przez docker compose.", None, None, None, false)
            .unwrap();
        db.add_message(&a.id, "user", "dzięki", None, None, None, false).unwrap();
        let q2 = db.add_message(&b.id, "user", "byłem w lodzi", None, None, None, false).unwrap();

        let found = db.search_messages("łódzi").unwrap();
        let rows: Vec<_> = found.hits.iter().map(|h| (h.session_id.as_str(), h.message_id, h.role.as_str())).collect();
        assert_eq!(
            rows,
            vec![
                (a.id.as_str(), None, ""),
                (b.id.as_str(), Some(q2.id), "user"),
                (a.id.as_str(), Some(r1.id), "assistant"),
                (a.id.as_str(), Some(q1.id), "user")
            ],
            "the title hit, then messages newest first; case and Polish letters ignored"
        );
        assert_eq!(found.total, 4);
        let title = &found.hits[0];
        assert_eq!(
            (title.title.as_str(), title.before.as_str(), title.matched.as_str()),
            ("Serwer w Łodzi", "Serwer w ", "Łodzi")
        );
        let reply = &found.hits[2];
        assert_eq!(
            (reply.title.as_str(), reply.before.as_str(), reply.matched.as_str()),
            ("Serwer w Łodzi", "W ", "ŁODZI")
        );
        assert!(reply.after.starts_with(" uruchom"), "{reply:?}");
        assert!(reply.at > 0);
    }

    /// Reading the whole history must not stop the rest of the app (the chat stores messages,
    /// the window asks for settings of a session): it has its own connection.
    #[test]
    fn the_search_and_statistics_do_not_wait_for_the_main_connection() {
        let dir = tempfile::TempDir::new().unwrap();
        let db = std::sync::Arc::new(Db::open(&dir.path().join("a.db")).unwrap());
        let s = db.create_session("Rozmowa").unwrap();
        db.add_message(&s.id, "user", "szukane słowo", None, None, None, false).unwrap();
        let busy = db.conn();
        let (tx, rx) = std::sync::mpsc::channel();
        let other = db.clone();
        std::thread::spawn(move || {
            let found = other.search_messages("slowo").unwrap().total;
            let rows = other.usage_rows(None).unwrap().len();
            let _ = tx.send((found, rows));
        });
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(5)), Ok((1, 1)));
        drop(busy);
    }

    #[test]
    fn the_search_returns_at_most_max_hits_but_counts_all() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("x").unwrap();
        for i in 0..crate::search::MAX_HITS + 5 {
            db.add_message(&s.id, "user", &format!("kontener {i}"), None, None, None, false).unwrap();
        }
        let found = db.search_messages("kontener").unwrap();
        assert_eq!(found.hits.len(), crate::search::MAX_HITS);
        assert_eq!(found.total as usize, crate::search::MAX_HITS + 5);
    }

    #[test]
    fn a_checkpoint_restores_changed_files_and_removes_created_ones() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("x").unwrap();
        let work = tmp.path().join("repo");
        std::fs::create_dir_all(&work).unwrap();
        let existing = work.join("main.rs");
        let created = work.join("nowy").join("plik.txt");
        std::fs::write(&existing, "oryginał").unwrap();

        db.backup_file(&s.id, "cp1", &existing).unwrap();
        db.backup_file(&s.id, "cp1", &created).unwrap();
        // the agent changes things, then edits the same file again
        std::fs::write(&existing, "zmiana 1").unwrap();
        db.backup_file(&s.id, "cp1", &existing).unwrap(); // keeps the first copy
        std::fs::write(&existing, "zmiana 2").unwrap();
        std::fs::create_dir_all(created.parent().unwrap()).unwrap();
        std::fs::write(&created, "nowy").unwrap();
        db.record_after("cp1", &existing).unwrap();
        db.record_after("cp1", &created).unwrap();

        let m = db.add_message(&s.id, "assistant", "gotowe", None, None, None, false).unwrap();
        db.set_message_checkpoint(m.id, "cp1").unwrap();
        let info = db.messages_of(&s.id).unwrap()[0].checkpoint.clone().unwrap();
        assert_eq!(info.files.len(), 2);
        assert!(!info.restored);

        // "Pokaż zmiany": the first backup against the file now.
        let changes = db.checkpoint_changes(&s.id, "cp1").unwrap();
        let summary: Vec<(&str, u32, u32)> = changes.iter().map(|c| (c.status.as_str(), c.added, c.removed)).collect();
        assert_eq!(summary, [("modified", 1, 1), ("created", 1, 0)]);
        assert!(changes[0].diff.as_deref().unwrap().contains("-oryginał"));
        assert!(changes[0].path.ends_with("main.rs"));
        assert!(db.checkpoint_changes("inna", "cp1").is_err(), "belongs to its session");

        let restored = db.restore_checkpoint(&s.id, "cp1", &[]).unwrap();
        assert_eq!(restored.restored.len(), 2);
        assert_eq!(std::fs::read_to_string(&existing).unwrap(), "oryginał");
        assert!(!created.exists(), "a file the agent created is removed");
        assert!(db.messages_of(&s.id).unwrap()[0].checkpoint.clone().unwrap().restored);
        assert!(db.restore_checkpoint(&s.id, "cp1", &[]).is_err(), "only once");
        assert!(db.restore_checkpoint("inna", "cp1", &[]).is_err(), "belongs to its session");
    }

    #[test]
    fn single_hunks_and_single_files_of_a_reply_can_be_reverted() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("x").unwrap();
        let file = tmp.path().join("a.txt");
        let created = tmp.path().join("nowy.txt");
        std::fs::write(&file, "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\n").unwrap();
        db.backup_file(&s.id, "cp1", &file).unwrap();
        db.backup_file(&s.id, "cp1", &created).unwrap();
        std::fs::write(&file, "a\nB\nc\nd\ne\nf\ng\nh\ni\nJ\nk\n").unwrap();
        std::fs::write(&created, "x\n").unwrap();
        db.record_after("cp1", &file).unwrap();
        db.record_after("cp1", &created).unwrap();
        let path = file.display().to_string();

        let before = db.checkpoint_changes(&s.id, "cp1").unwrap();
        let hunks = &before.iter().find(|c| c.path == path).unwrap().hunks;
        assert_eq!(hunks.len(), 2);
        let after = db.revert_hunk(&s.id, "cp1", &path, &hunks[1].header, false).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "a\nB\nc\nd\ne\nf\ng\nh\ni\nj\nk\n");
        assert_eq!(after.hunks.len(), 1, "the other hunk stays");
        let err = db.revert_hunk(&s.id, "cp1", &path, &hunks[1].header, false).unwrap_err();
        assert!(err.contains("zmienił się"), "{err}");
        assert!(db.revert_hunk("inna", "cp1", &path, &hunks[0].header, false).is_err(), "belongs to its session");
        assert!(
            db.revert_hunk(&s.id, "cp1", "C:/obcy.txt", &hunks[0].header, false).is_err(),
            "only files of the checkpoint"
        );

        let after = db.revert_file(&s.id, "cp1", &path, false).unwrap();
        assert_eq!(after.status, "unchanged");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\n");

        // the only hunk of a file the agent created: the file goes away
        let created_path = created.display().to_string();
        let h =
            db.checkpoint_changes(&s.id, "cp1").unwrap().into_iter().find(|c| c.path == created_path).unwrap().hunks;
        db.revert_hunk(&s.id, "cp1", &created_path, &h[0].header, false).unwrap();
        assert!(!created.exists());
    }

    #[test]
    fn huge_files_are_not_backed_up_so_they_are_not_changed() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("x").unwrap();
        let big = tmp.path().join("big.bin");
        let f = std::fs::File::create(&big).unwrap();
        f.set_len(MAX_BACKUP_BYTES + 1).unwrap();
        let err = db.backup_file(&s.id, "cp", &big).unwrap_err();
        assert!(err.contains("za duży"), "{err}");
    }

    fn contents(db: &Db, s: &str) -> Vec<String> {
        db.messages_of(s).unwrap().into_iter().map(|m| m.content).collect()
    }

    #[test]
    fn regenerating_keeps_the_previous_reply_as_a_version_to_switch_back_to() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("x").unwrap();
        let u = db.add_message(&s.id, "user", "pytanie", None, None, None, false).unwrap();
        db.add_message(&s.id, "assistant", "", Some("[{\"id\":\"c1\"}]"), None, None, false).unwrap();
        db.add_message(&s.id, "tool", "wynik", None, Some("c1"), Some("read_file"), false).unwrap();
        db.add_message(&s.id, "assistant", "odpowiedź A", None, None, None, false).unwrap();
        assert_eq!(db.reply_versions(&s.id).unwrap(), None, "a single reply has no versions");

        db.keep_reply_as_version(&s.id, u.id).unwrap();
        db.truncate_after(&s.id, u.id).unwrap();
        db.add_message(&s.id, "assistant", "odpowiedź B", None, None, None, false).unwrap();
        let v = db.reply_versions(&s.id).unwrap().unwrap();
        assert_eq!((v.index, v.count), (2, 2));

        db.switch_reply_version(&s.id, 1).unwrap();
        assert_eq!(
            contents(&db, &s.id),
            ["pytanie", "", "wynik", "odpowiedź A"],
            "the whole agent exchange comes back"
        );
        let back = db.messages_of(&s.id).unwrap();
        assert_eq!(back[2].tool_call_id.as_deref(), Some("c1"));
        let v = db.reply_versions(&s.id).unwrap().unwrap();
        assert_eq!((v.index, v.count), (1, 2), "order stays by creation time");

        db.switch_reply_version(&s.id, 2).unwrap();
        assert_eq!(contents(&db, &s.id), ["pytanie", "odpowiedź B"]);
        assert!(db.switch_reply_version(&s.id, 3).is_err());
    }

    #[test]
    fn every_version_of_the_last_reply_is_listed_with_its_model_answer_and_stats() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("x").unwrap();
        assert!(db.reply_version_list(&s.id).unwrap().is_empty());
        let u = db.add_message(&s.id, "user", "pytanie", None, None, None, false).unwrap();
        // version 1: an agent reply (a tool step, then the answer) by model A
        let step = db.add_message(&s.id, "assistant", "", Some("[{\"id\":\"c1\"}]"), None, None, false).unwrap();
        db.set_model(step.id, "model-a").unwrap();
        db.add_message(&s.id, "tool", "wynik", None, Some("c1"), Some("read_file"), false).unwrap();
        let a = db.add_message(&s.id, "assistant", "odpowiedź A", None, None, None, false).unwrap();
        db.set_model(a.id, "model-a").unwrap();
        let stats = crate::stream::ReplyStats {
            prompt_tokens: Some(50),
            completion_tokens: Some(12),
            first_token_ms: Some(300),
            gen_ms: Some(600),
            hit_limit: false,
        };
        db.set_stats(a.id, &stats).unwrap();
        assert!(db.reply_version_list(&s.id).unwrap().is_empty(), "a single reply is nothing to compare");

        db.keep_reply_as_version(&s.id, u.id).unwrap();
        db.truncate_after(&s.id, u.id).unwrap();
        let b = db.add_message(&s.id, "assistant", "odpowiedź B", None, None, None, false).unwrap();
        db.set_model(b.id, "model-b").unwrap();

        let list = db.reply_version_list(&s.id).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].index, list[0].current, list[0].model.as_deref()), (1, false, Some("model-a")));
        assert_eq!(list[0].content, "odpowiedź A");
        assert_eq!(list[0].tool_steps, 1);
        assert_eq!(list[0].stats, Some(stats));
        assert_eq!((list[1].index, list[1].current, list[1].model.as_deref()), (2, true, Some("model-b")));
        assert_eq!(list[1].content, "odpowiedź B");
        assert_eq!((list[1].tool_steps, list[1].stats), (0, None));

        assert_eq!(db.switch_reply_version(&s.id, 1).unwrap().as_deref(), Some("model-a"), "the shown version's model");
        assert_eq!(db.list_sessions().unwrap()[0].model.as_deref(), Some("model-a"), "the conversation now uses it");
        let list = db.reply_version_list(&s.id).unwrap();
        assert_eq!(list.iter().map(|v| v.current).collect::<Vec<_>>(), [true, false]);
        assert_eq!(list[1].content, "odpowiedź B");
    }

    #[test]
    fn versions_belong_to_the_last_question_only() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("x").unwrap();
        let u = db.add_message(&s.id, "user", "pierwsze", None, None, None, false).unwrap();
        db.add_message(&s.id, "assistant", "A", None, None, None, false).unwrap();
        db.keep_reply_as_version(&s.id, u.id).unwrap();
        db.truncate_after(&s.id, u.id).unwrap();
        db.add_message(&s.id, "assistant", "B", None, None, None, false).unwrap();
        db.add_message(&s.id, "user", "drugie", None, None, None, false).unwrap();
        db.add_message(&s.id, "assistant", "C", None, None, None, false).unwrap();
        assert_eq!(db.reply_versions(&s.id).unwrap(), None, "a later question hides older versions");
        // editing the first question drops its versions
        db.drop_versions_from(&s.id, u.id).unwrap();
        db.truncate_after(&s.id, u.id).unwrap();
        db.add_message(&s.id, "assistant", "D", None, None, None, false).unwrap();
        assert_eq!(db.reply_versions(&s.id).unwrap(), None);
    }

    #[test]
    fn timestamps_never_tie() {
        let stamps: Vec<i64> = (0..1000).map(|_| now_ms()).collect();
        assert!(stamps.windows(2).all(|w| w[1] > w[0]));
    }

    #[test]
    fn the_connection_is_tuned_for_many_small_writes() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let conn = db.conn();
        let pragma = |name: &str| -> i64 { conn.query_row(&format!("PRAGMA {name}"), [], |r| r.get(0)).unwrap() };
        assert_eq!(pragma("synchronous"), 1, "NORMAL: no fsync per write in WAL mode");
        assert_eq!(pragma("foreign_keys"), 1, "cascading deletes rely on it");
        assert!(pragma("busy_timeout") >= 5000);
        let mode: String = conn.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
        assert_eq!(mode, "wal");
        let indexed: bool = conn
            .prepare("SELECT 1 FROM sqlite_master WHERE type = 'index' AND name = 'idx_sessions_updated'")
            .unwrap()
            .exists([])
            .unwrap();
        assert!(indexed, "the sidebar sorts sessions by updated_at");
    }

    /// A panic while the connection was locked (release builds unwind) must not make
    /// every later database call panic until the app restarts.
    #[test]
    fn the_database_keeps_working_after_a_panic_while_locked() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = db.conn();
            panic!("parser failed");
        }));
        assert!(poisoned.is_err());
        db.create_session("po panice").unwrap();
        assert_eq!(db.list_sessions().unwrap().len(), 1);
    }

    #[test]
    fn a_session_works_in_one_or_more_folders_the_first_is_the_project() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("x").unwrap();
        assert!(db.folders(&s.id).is_empty());
        let dirs = ["D:/Repo".to_string(), "D:/Backend".into(), "E:/Dane".into()];
        db.set_folders(&s.id, &dirs).unwrap();
        assert_eq!(db.folders(&s.id), dirs);
        let listed = &db.list_sessions().unwrap()[0];
        assert_eq!(listed.project_dir.as_deref(), Some("D:/Repo"));
        assert_eq!(listed.extra_dirs, ["D:/Backend", "E:/Dane"]);
        db.set_folders(&s.id, &dirs[..1]).unwrap();
        assert_eq!(db.folders(&s.id), ["D:/Repo"]);
        db.set_folders(&s.id, &[]).unwrap();
        assert!(db.folders(&s.id).is_empty());
        assert_eq!(db.list_sessions().unwrap()[0].project_dir, None);
        assert!(db.set_folders("brak", &dirs).is_err());
    }

    #[test]
    fn a_continuation_is_appended_to_the_same_message() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("x").unwrap();
        let m = db.add_message(&s.id, "assistant", "Ala ma ", None, None, None, false).unwrap();
        db.append_content(&s.id, m.id, "kota.").unwrap();
        assert_eq!(db.messages_of(&s.id).unwrap()[0].content, "Ala ma kota.");
        let other = db.create_session("y").unwrap();
        assert!(db.append_content(&other.id, m.id, "x").is_err(), "message must belong to the session");
    }

    #[test]
    fn rewinding_keeps_the_message_and_drops_what_followed() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("x").unwrap();
        let other = db.create_session("y").unwrap();
        let u1 = db.add_message(&s.id, "user", "pierwsze", None, None, None, false).unwrap();
        db.add_message(&s.id, "assistant", "a1", None, None, None, false).unwrap();
        db.add_message(&s.id, "user", "drugie", None, None, None, false).unwrap();
        db.add_message(&other.id, "user", "inna sesja", None, None, None, false).unwrap();

        db.set_content(&s.id, u1.id, "poprawione").unwrap();
        db.truncate_after(&s.id, u1.id).unwrap();
        let left: Vec<_> = db.messages_of(&s.id).unwrap().into_iter().map(|m| m.content).collect();
        assert_eq!(left, ["poprawione"]);
        assert_eq!(db.messages_of(&other.id).unwrap().len(), 1, "other sessions untouched");
        assert!(db.set_content(&other.id, u1.id, "x").is_err(), "message must belong to the session");
    }

    #[test]
    fn reply_stats_are_stored_and_listed() {
        use crate::stream::ReplyStats;
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("x").unwrap();
        let a = db.add_message(&s.id, "assistant", "hej", None, None, None, false).unwrap();
        let b = db.add_message(&s.id, "assistant", "bez", None, None, None, false).unwrap();
        let stats = ReplyStats {
            prompt_tokens: Some(900),
            completion_tokens: Some(40),
            first_token_ms: Some(300),
            gen_ms: Some(1000),
            hit_limit: true,
        };
        db.set_stats(a.id, &stats).unwrap();
        let listed = db.messages_of(&s.id).unwrap();
        assert_eq!(listed[0].stats, Some(stats));
        assert_eq!(listed[1].stats, None, "{}", b.id);
    }

    #[test]
    fn a_healthy_database_opens_without_a_notice() {
        let tmp = TempDir::new().unwrap();
        let (db, notice) = Db::open_or_recover(&tmp.path().join("lLLM.db"));
        assert!(notice.is_none());
        db.create_session("ok").unwrap();
    }

    #[test]
    fn a_corrupt_database_is_moved_aside_and_replaced() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("lLLM.db");
        std::fs::write(&path, vec![0xAB; 8192]).unwrap();

        let (db, notice) = Db::open_or_recover(&path);
        assert!(notice.unwrap().contains("uszkodzona"));
        db.create_session("fresh").unwrap();
        let kept: Vec<_> = std::fs::read_dir(tmp.path())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".corrupt-"))
            .collect();
        assert_eq!(kept.len(), 1, "the broken file is kept for the user");
    }

    #[test]
    fn a_database_another_program_holds_is_left_where_it_is() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("lLLM.db");
        let holder = Connection::open(&path).unwrap();
        holder.execute_batch("CREATE TABLE moje (x); INSERT INTO moje VALUES (1); BEGIN EXCLUSIVE;").unwrap();

        let (db, notice) = Db::open_or_recover_with(&path, 1, std::time::Duration::ZERO);

        let notice = notice.unwrap();
        assert!(notice.contains("nie zostaną zapisane"), "{notice}");
        db.create_session("w pamięci").unwrap();
        holder.execute_batch("COMMIT").unwrap();
        let moved = std::fs::read_dir(tmp.path())
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains(".corrupt-"));
        assert!(!moved, "a busy file is not damaged: the history stays in place");
        assert_eq!(holder.query_row("SELECT x FROM moje", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    }

    #[test]
    fn a_database_freed_a_moment_later_opens_normally() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("lLLM.db");
        Db::open(&path).unwrap().create_session("moja rozmowa").unwrap();
        let holder = Connection::open(&path).unwrap();
        holder.execute_batch("BEGIN EXCLUSIVE;").unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            holder.execute_batch("COMMIT").unwrap();
        });

        let (db, notice) = Db::open_or_recover_with(&path, 5, std::time::Duration::from_millis(200));

        release.join().unwrap();
        assert!(notice.is_none(), "{notice:?}");
        assert_eq!(db.list_sessions().unwrap()[0].title, "moja rozmowa");
    }

    #[test]
    fn only_a_file_sqlite_cannot_read_counts_as_damaged() {
        let tmp = TempDir::new().unwrap();
        let good = tmp.path().join("dobra.db");
        Db::open(&good).unwrap().create_session("x").unwrap();
        assert!(!damaged(&good));
        let bad = tmp.path().join("zla.db");
        std::fs::write(&bad, vec![0xAB; 8192]).unwrap();
        assert!(damaged(&bad));
        assert!(!damaged(&tmp.path().join("brak.db")), "a missing file is not damaged");
    }

    #[test]
    fn an_unusable_path_falls_back_to_memory() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("lLLM.db");
        std::fs::create_dir(&path).unwrap(); // a folder where the file should be

        let (db, notice) = Db::open_or_recover(&path);
        assert!(notice.unwrap().contains("nie zostaną zapisane"));
        db.create_session("in memory").unwrap();
        assert_eq!(db.list_sessions().unwrap().len(), 1);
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
    fn a_summary_lasts_until_the_messages_it_covers_are_removed() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("x").unwrap();
        let ids: Vec<i64> = ["user", "assistant", "user", "assistant"]
            .iter()
            .map(|r| db.add_message(&s.id, r, "t", None, None, None, false).unwrap().id)
            .collect();
        assert_eq!(db.summary_of(&s.id).unwrap(), None);
        db.set_summary(&s.id, "stare", ids[0]).unwrap();
        let saved = db.set_summary(&s.id, "Ustalono X.", ids[1]).unwrap();
        assert_eq!(db.summary_of(&s.id).unwrap(), Some(saved.clone()), "replaced, not added");
        assert_eq!((saved.upto, saved.text.as_str()), (ids[1], "Ustalono X."));

        db.truncate_after(&s.id, ids[2]).unwrap();
        assert!(db.summary_of(&s.id).unwrap().is_some(), "editing after the summary keeps it");
        db.truncate_after(&s.id, ids[0]).unwrap();
        assert_eq!(db.summary_of(&s.id).unwrap(), None, "the summarized messages changed");

        db.set_summary(&s.id, "y", ids[0]).unwrap();
        db.delete_session(&s.id).unwrap();
        assert_eq!(db.summary_of(&s.id).unwrap(), None);
    }

    #[test]
    fn a_chat_takes_its_connection_profile_once_and_keeps_it_in_branches_and_subtasks() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("Rozmowa").unwrap();
        assert_eq!(db.session_profile(&s.id), None, "a new chat follows the active profile");
        db.claim_profile(&s.id, "pc").unwrap();
        db.claim_profile(&s.id, "laptop").unwrap();
        assert_eq!(db.session_profile(&s.id).as_deref(), Some("pc"), "only the first question picks it");
        db.set_session_profile(&s.id, Some("laptop")).unwrap();
        assert_eq!(db.session_profile(&s.id).as_deref(), Some("laptop"), "picked by hand");
        assert!(db.set_session_profile("brak", Some("pc")).is_err());
        let listed = db.list_sessions().unwrap();
        assert_eq!(listed.iter().find(|x| x.id == s.id).unwrap().profile.as_deref(), Some("laptop"));
        let a = db.add_message(&s.id, "assistant", "odp", None, None, None, false).unwrap();
        let f = db.fork_session(&s.id, a.id).unwrap();
        assert_eq!(f.profile.as_deref(), Some("laptop"), "a branch keeps the connection");
        let sub = db.create_subtask(&s.id, "c1", "Podzadanie", true, "m").unwrap();
        assert_eq!(db.session_profile(&sub.id).as_deref(), Some("laptop"), "a subtask runs where its parent does");
        db.set_session_profile(&s.id, None).unwrap();
        assert_eq!(db.session_profile(&s.id), None);
    }

    #[test]
    fn a_fork_copies_the_conversation_up_to_a_reply_with_the_session_settings() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("Indeksy").unwrap();
        db.set_folders(&s.id, &["D:/Dane".into(), "D:/Wspolne".into()]).unwrap();
        db.set_session_model(&s.id, "gemma-4-12b").unwrap();
        db.set_session_agent(&s.id, Some(false)).unwrap();
        let u1 = db.add_message(&s.id, "user", "pytanie", None, None, None, false).unwrap();
        db.add_attachments(u1.id, &[crate::attachments::prepare("notatki.txt", b"tresc").unwrap()]).unwrap();
        let a1 = db.add_message(&s.id, "assistant", "odp1", None, None, None, false).unwrap();
        db.add_message(&s.id, "user", "dalej", None, None, None, false).unwrap();
        db.add_message(&s.id, "assistant", "odp2", None, None, None, false).unwrap();
        db.set_summary(&s.id, "Ustalono X.", u1.id).unwrap();

        let f = db.fork_session(&s.id, a1.id).unwrap();
        assert_eq!(f.title, "Indeksy · gałąź");
        assert!(f.forked);
        assert!(db.list_sessions().unwrap().iter().any(|x| x.id == f.id && x.forked), "the list knows it is a branch");
        assert!(!db.list_sessions().unwrap().iter().any(|x| x.id == s.id && x.forked));
        let en = crate::i18n::with_language("en", || db.fork_session(&s.id, a1.id).unwrap());
        assert_eq!(en.title, "Indeksy · branch", "the suffix follows the interface language");
        assert_eq!(f.project_dir.as_deref(), Some("D:/Dane"));
        assert_eq!(f.extra_dirs, ["D:/Wspolne"]);
        assert_eq!(db.folders(&f.id), ["D:/Dane", "D:/Wspolne"]);
        assert_eq!(f.model.as_deref(), Some("gemma-4-12b"));
        assert_eq!(f.agent, Some(false));
        let copied = db.messages_of(&f.id).unwrap();
        assert_eq!(copied.iter().map(|m| m.content.as_str()).collect::<Vec<_>>(), ["pytanie", "odp1"]);
        assert_eq!(copied[0].attachments.len(), 1, "attachments are copied");
        let sum = db.summary_of(&f.id).unwrap().unwrap();
        assert_eq!((sum.upto, sum.text.as_str()), (copied[0].id, "Ustalono X."));
        assert_eq!(db.messages_of(&s.id).unwrap().len(), 4, "the original stays as it was");
        let listed = db.list_sessions().unwrap();
        let again = listed.iter().find(|x| x.id == f.id).unwrap();
        assert_eq!((again.model.as_deref(), again.agent), (Some("gemma-4-12b"), Some(false)));

        let other = db.create_session("inna").unwrap();
        assert!(db.fork_session(&other.id, a1.id).is_err(), "a message of another session");
        assert_eq!(db.session_agent(&s.id), Some(false));
        db.set_session_agent(&s.id, None).unwrap();
        assert_eq!(db.session_agent(&s.id), None);
        assert_eq!(db.list_sessions().unwrap().iter().find(|x| x.id == s.id).unwrap().agent, None);
    }

    #[test]
    fn a_session_remembers_its_assistant_and_a_fork_keeps_it() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("Recenzja").unwrap();
        assert_eq!(db.session_assistant(&s.id), None);
        db.set_session_assistant(&s.id, Some("rec")).unwrap();
        assert_eq!(db.session_assistant(&s.id).as_deref(), Some("rec"));
        let listed = db.list_sessions().unwrap();
        assert_eq!(listed.iter().find(|x| x.id == s.id).unwrap().assistant.as_deref(), Some("rec"));

        let a = db.add_message(&s.id, "assistant", "ok", None, None, None, false).unwrap();
        let f = db.fork_session(&s.id, a.id).unwrap();
        assert_eq!(f.assistant.as_deref(), Some("rec"));

        db.set_session_assistant(&s.id, None).unwrap();
        assert_eq!(db.session_assistant(&s.id), None);
        assert!(db.set_session_assistant("brak", Some("rec")).is_err());

        // picking an assistant switches the session's model and mode where it sets them
        db.set_session_model(&s.id, "gemma").unwrap();
        db.set_session_agent(&s.id, Some(true)).unwrap();
        let tlumacz = crate::config::Assistant {
            id: "t".into(),
            name: "Tłumacz".into(),
            agent: Some(false),
            ..Default::default()
        };
        db.apply_assistant(&s.id, Some(&tlumacz)).unwrap();
        let row = |db: &Db| db.list_sessions().unwrap().into_iter().find(|x| x.id == s.id).unwrap();
        let r = row(&db);
        assert_eq!(
            (r.assistant.as_deref(), r.model.as_deref(), r.agent),
            (Some("t"), Some("gemma"), Some(false)),
            "empty model = keep"
        );
        let rec = crate::config::Assistant {
            id: "rec".into(),
            name: "R".into(),
            model: "qwen".into(),
            agent: None,
            ..Default::default()
        };
        db.apply_assistant(&s.id, Some(&rec)).unwrap();
        let r = row(&db);
        assert_eq!(
            (r.assistant.as_deref(), r.model.as_deref(), r.agent),
            (Some("rec"), Some("qwen"), Some(false)),
            "no mode = keep"
        );
        db.apply_assistant(&s.id, None).unwrap();
        let r = row(&db);
        assert_eq!(
            (r.assistant, r.model.as_deref(), r.agent),
            (None, Some("qwen"), Some(false)),
            "no assistant: the rest stays"
        );
    }

    #[test]
    fn usage_rows_are_user_and_assistant_messages_since_a_time_with_their_numbers() {
        let dir = TempDir::new().unwrap();
        let db = db_in(&dir);
        let s = db.create_session("s").unwrap();
        db.add_message(&s.id, "user", "pytanie", None, None, None, false).unwrap();
        let step = db.add_message(&s.id, "assistant", "", Some("[{\"id\":\"c1\"}]"), None, None, false).unwrap();
        db.add_message(&s.id, "tool", "wynik", None, Some("c1"), Some("read_file"), false).unwrap();
        let answer = db.add_message(&s.id, "assistant", "odpowiedź", None, None, None, false).unwrap();
        db.set_model(answer.id, "qwen").unwrap();
        let stats = crate::stream::ReplyStats {
            prompt_tokens: Some(900),
            completion_tokens: Some(40),
            first_token_ms: Some(300),
            gen_ms: Some(1000),
            hit_limit: false,
        };
        db.set_stats(answer.id, &stats).unwrap();

        let rows = db.usage_rows(None).unwrap();
        assert_eq!(
            rows.iter().map(|r| r.role.as_str()).collect::<Vec<_>>(),
            ["user", "assistant", "assistant"],
            "tool results are left out"
        );
        assert!(rows[1].tool_step && !rows[2].tool_step);
        assert_eq!(
            (rows[2].model.as_deref(), rows[2].prompt_tokens, rows[2].completion_tokens, rows[2].gen_ms),
            (Some("qwen"), Some(900), Some(40), Some(1000))
        );
        assert_eq!(rows[2].session_id, s.id);
        assert_eq!(rows[0].day, chrono::Local::now().date_naive());
        assert!(db.usage_rows(Some(answer.timestamp + 1)).unwrap().is_empty());
        assert_eq!(db.usage_rows(Some(step.timestamp)).unwrap().len(), 2);
    }

    #[test]
    fn a_pinned_session_keeps_the_time_it_was_pinned_and_a_fork_is_not_pinned() {
        let dir = TempDir::new().unwrap();
        let db = db_in(&dir);
        let s = db.create_session("ważna").unwrap();
        assert_eq!(s.pinned_at, None);
        let before = db.list_sessions().unwrap().into_iter().find(|x| x.id == s.id).unwrap();
        let at = db.set_session_pinned(&s.id, true).unwrap();
        let listed = db.list_sessions().unwrap().into_iter().find(|x| x.id == s.id).unwrap();
        assert_eq!(listed.pinned_at, Some(at));
        assert_eq!(listed.updated_at, before.updated_at, "pinning is not activity");
        let q = db.add_message(&s.id, "user", "pytanie", None, None, None, false).unwrap();
        let f = db.fork_session(&s.id, q.id).unwrap();
        assert_eq!(f.pinned_at, None, "a branch starts unpinned");
        db.set_session_pinned(&s.id, false).unwrap();
        assert_eq!(db.list_sessions().unwrap().into_iter().find(|x| x.id == s.id).unwrap().pinned_at, None);
        assert!(db.set_session_pinned("brak", true).is_err());
    }

    #[test]
    fn a_subtask_session_belongs_to_its_parent_call_and_takes_its_project_assistant_and_model() {
        let dir = TempDir::new().unwrap();
        let db = db_in(&dir);
        let a = db.create_session("Refaktor").unwrap();
        db.set_folders(&a.id, &["D:/proj".into(), "D:/api".into()]).unwrap();
        db.set_session_model(&a.id, "qwen").unwrap();
        db.set_session_assistant(&a.id, Some("rev")).unwrap();
        let b = db.create_subtask(&a.id, "call_7", "Podzadanie: testy", true, "qwen").unwrap();
        assert_eq!(b.parent_id.as_deref(), Some(a.id.as_str()));
        assert_eq!(b.parent_call_id.as_deref(), Some("call_7"));
        assert_eq!(
            (b.project_dir.as_deref(), b.assistant.as_deref(), b.model.as_deref()),
            (Some("D:/proj"), Some("rev"), Some("qwen"))
        );
        assert_eq!(db.folders(&b.id), ["D:/proj", "D:/api"]);
        assert_eq!(b.agent, Some(true), "a subtask always runs the agent");
        assert!(b.read_only);
        let listed = db.list_sessions().unwrap().into_iter().find(|x| x.id == b.id).unwrap();
        assert_eq!(listed, b);
        assert!(db.session_read_only(&b.id));
        assert!(db.is_subtask(&b.id) && !db.is_subtask(&a.id) && !db.is_subtask("brak"));
        let plain = db.list_sessions().unwrap().into_iter().find(|x| x.id == a.id).unwrap();
        assert_eq!((plain.parent_id, plain.parent_call_id), (None, None));
        assert!(db.create_subtask("brak", "c", "x", false, "m").is_err());
    }

    #[test]
    fn fewer_tools_is_per_chat_kept_by_a_branch_and_set_by_its_assistant() {
        let db = Db::in_memory().unwrap();
        let s = db.create_session("x").unwrap();
        assert!(!s.lean_tools && !db.session_lean_tools(&s.id), "off by default");
        db.set_session_lean_tools(&s.id, true).unwrap();
        assert!(db.session_lean_tools(&s.id));
        assert!(db.list_sessions().unwrap()[0].lean_tools);
        let q = db.add_message(&s.id, "user", "a", None, None, None, false).unwrap();
        let fork = db.fork_session(&s.id, q.id).unwrap();
        assert!(db.session_lean_tools(&fork.id), "a branch keeps it");
        assert!(db.set_session_lean_tools("brak", true).is_err());

        let other = db.create_session("y").unwrap();
        let mut helper = crate::config::Assistant { id: "a1".into(), ..Default::default() };
        db.apply_assistant(&other.id, Some(&helper)).unwrap();
        assert!(!db.session_lean_tools(&other.id), "an assistant without the setting leaves it");
        helper.lean_tools = Some(true);
        db.apply_assistant(&other.id, Some(&helper)).unwrap();
        assert!(db.session_lean_tools(&other.id), "its assistant turns it on");
        helper.lean_tools = Some(false);
        db.apply_assistant(&other.id, Some(&helper)).unwrap();
        assert!(!db.session_lean_tools(&other.id));
    }

    #[test]
    fn mcp_servers_switched_off_are_per_chat_kept_by_a_branch_and_a_subtask() {
        let db = Db::in_memory().unwrap();
        let s = db.create_session("x").unwrap();
        assert!(s.mcp_off.is_empty() && db.session_mcp_off(&s.id).is_empty(), "all servers on by default");
        db.set_session_mcp_off(&s.id, &["a".into(), "b".into()]).unwrap();
        assert_eq!(db.session_mcp_off(&s.id), ["a", "b"]);
        assert_eq!(db.list_sessions().unwrap()[0].mcp_off, ["a", "b"]);
        let q = db.add_message(&s.id, "user", "a", None, None, None, false).unwrap();
        let fork = db.fork_session(&s.id, q.id).unwrap();
        assert_eq!(db.session_mcp_off(&fork.id), ["a", "b"], "a branch keeps it");
        assert_eq!(fork.mcp_off, ["a", "b"]);
        let sub = db.create_subtask(&s.id, "c", "t", false, "m").unwrap();
        assert_eq!(db.session_mcp_off(&sub.id), ["a", "b"], "a subtask offers the same tools");
        db.set_session_mcp_off(&s.id, &[]).unwrap();
        assert!(db.session_mcp_off(&s.id).is_empty());
        assert!(db.set_session_mcp_off("brak", &["a".into()]).is_err());
    }

    #[test]
    fn tool_groups_switched_off_are_per_chat_kept_by_a_branch_and_a_subtask() {
        let db = Db::in_memory().unwrap();
        let s = db.create_session("x").unwrap();
        assert!(s.tools_off.is_empty() && db.session_tools_off(&s.id).is_empty(), "everything on by default");
        db.set_session_tools_off(&s.id, &["git".into()]).unwrap();
        assert_eq!(db.list_sessions().unwrap()[0].tools_off, ["git"]);
        let q = db.add_message(&s.id, "user", "a", None, None, None, false).unwrap();
        let fork = db.fork_session(&s.id, q.id).unwrap();
        assert_eq!(fork.tools_off, ["git"], "a branch keeps it");
        assert_eq!(db.session_tools_off(&fork.id), ["git"]);
        let sub = db.create_subtask(&s.id, "c", "t", false, "m").unwrap();
        assert_eq!(sub.tools_off, ["git"], "a subtask offers the same tools");
        db.set_session_tools_off(&s.id, &[]).unwrap();
        assert!(db.session_tools_off(&s.id).is_empty());
        assert!(db.set_session_tools_off("brak", &["git".into()]).is_err());
    }

    #[test]
    fn autonomous_mode_is_per_session_excludes_read_only_a_subtask_inherits_it_a_fork_does_not() {
        let dir = TempDir::new().unwrap();
        let db = db_in(&dir);
        let s = db.create_session("Porządki").unwrap();
        assert!(!s.autonomous && !db.session_autonomous(&s.id), "off by default");
        db.set_session_read_only(&s.id, true).unwrap();
        db.set_session_autonomous(&s.id, true).unwrap();
        assert!(db.session_autonomous(&s.id));
        assert!(!db.session_read_only(&s.id), "autonomous turns read-only off");
        assert!(db.list_sessions().unwrap().iter().find(|x| x.id == s.id).unwrap().autonomous);
        db.set_session_read_only(&s.id, true).unwrap();
        assert!(!db.session_autonomous(&s.id), "read-only turns autonomous off");
        db.set_session_autonomous(&s.id, true).unwrap();

        let child = db.create_subtask(&s.id, "c1", "Podzadanie: x", false, "m").unwrap();
        assert!(child.autonomous, "a subtask of an autonomous chat does not ask either");
        let read_only_child = db.create_subtask(&s.id, "c2", "Podzadanie: y", true, "m").unwrap();
        assert!(!read_only_child.autonomous, "a read-only subtask stays read-only");
        let msg = db.add_message(&s.id, "user", "a", None, None, None, false).unwrap();
        let fork = db.fork_session(&s.id, msg.id).unwrap();
        assert!(!fork.autonomous, "a branch starts asking again");

        db.set_session_autonomous(&s.id, false).unwrap();
        assert!(!db.session_autonomous(&s.id));
        assert!(db.set_session_autonomous("brak", true).is_err());
        assert!(!db.session_autonomous("brak"));
    }

    #[test]
    fn autonomous_in_the_project_excludes_the_other_modes_and_a_subtask_inherits_it() {
        let dir = TempDir::new().unwrap();
        let db = db_in(&dir);
        let s = db.create_session("x").unwrap();
        assert!(!s.in_project && !db.session_in_project(&s.id), "off by default");
        db.set_session_autonomous(&s.id, true).unwrap();
        db.set_session_in_project(&s.id, true).unwrap();
        assert!(db.session_in_project(&s.id) && !db.session_autonomous(&s.id));
        assert!(db.create_subtask(&s.id, "c1", "a", false, "m").unwrap().in_project);
        assert!(!db.create_subtask(&s.id, "c2", "b", true, "m").unwrap().in_project, "read-only stays so");
        db.set_session_read_only(&s.id, true).unwrap();
        assert!(!db.session_in_project(&s.id));
        db.set_session_in_project(&s.id, true).unwrap();
        assert!(!db.session_read_only(&s.id));
        db.set_session_autonomous(&s.id, true).unwrap();
        assert!(!db.session_in_project(&s.id));
        assert!(db.set_session_in_project("brak", true).is_err());
    }

    #[test]
    fn a_session_can_be_read_only_and_a_fork_keeps_it() {
        let dir = TempDir::new().unwrap();
        let db = db_in(&dir);
        let s = db.create_session("przegląd").unwrap();
        assert!(!s.read_only && !db.session_read_only(&s.id));
        db.set_session_read_only(&s.id, true).unwrap();
        assert!(db.session_read_only(&s.id));
        assert!(db.list_sessions().unwrap().iter().find(|x| x.id == s.id).unwrap().read_only);
        let q = db.add_message(&s.id, "user", "pytanie", None, None, None, false).unwrap();
        let f = db.fork_session(&s.id, q.id).unwrap();
        assert!(f.read_only && db.session_read_only(&f.id), "the branch stays read-only");
        db.set_session_read_only(&s.id, false).unwrap();
        assert!(!db.session_read_only(&s.id));
        assert!(db.set_session_read_only("brak", true).is_err());
        assert!(!db.session_read_only("brak"));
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
    fn deleting_a_chat_deletes_its_subtasks_too() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let a = db.create_session("A").unwrap();
        let b = db.create_subtask(&a.id, "c1", "Podzadanie: x", true, "m").unwrap();
        db.add_message(&b.id, "user", "zadanie", None, None, None, false).unwrap();
        let other = db.create_session("inna").unwrap();

        let gone = db.delete_session(&a.id).unwrap();
        assert_eq!(gone, vec![a.id.clone(), b.id.clone()]);
        assert_eq!(db.list_sessions().unwrap().iter().map(|s| s.id.clone()).collect::<Vec<_>>(), [other.id]);
        assert!(db.messages_of(&b.id).unwrap().is_empty());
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
            project_dir: Some("D:/Repo".into()),
            extra_dirs: vec!["D:/Api".into()],
            model: Some("gemma".into()),
            agent: Some(true),
            assistant: Some("rec".into()),
            read_only: true,
            pinned_at: Some(5),
            parent_id: Some("a".into()),
            parent_call_id: None,
            forked: true,
            autonomous: true,
            in_project: false,
            knowledge: vec!["b1".into()],
            mcp_off: vec!["m1".into()],
            tools_off: vec!["git".into()],
            profile: Some("p1".into()),
            lean_tools: true,
        })
        .unwrap();
        assert_eq!(s["profile"], "p1");
        assert_eq!(s["leanTools"], true);
        assert_eq!(s["mcpOff"], serde_json::json!(["m1"]));
        assert_eq!(s["toolsOff"], serde_json::json!(["git"]));
        assert_eq!(s["readOnly"], true);
        assert_eq!(s["autonomous"], true);
        assert_eq!(s["forked"], true);
        assert_eq!(s["pinnedAt"], 5);
        assert_eq!(s["parentId"], "a", "camelCase for the UI");
        assert_eq!(s["model"], "gemma");
        assert_eq!(s["agent"], true);
        assert_eq!(s["assistant"], "rec");
        assert_eq!(s["projectDir"], "D:/Repo");
        assert_eq!(s["extraDirs"][0], "D:/Api");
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
            attachments: Vec::new(),
            stats: None,
            checkpoint: None,
            context: None,
            context_files: Vec::new(),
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
    fn branches_made_before_the_forked_column_are_marked_by_their_title() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("old.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE sessions (id TEXT PRIMARY KEY, title TEXT NOT NULL,
                    created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
                 INSERT INTO sessions VALUES ('a', 'Plan', 1, 1), ('b', 'Plan · gałąź', 2, 2);",
            )
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        let list = db.list_sessions().unwrap();
        let forked = |id: &str| list.iter().find(|s| s.id == id).unwrap().forked;
        assert!(forked("b"));
        assert!(!forked("a"));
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

    #[test]
    fn a_copy_of_a_project_takes_its_settings_and_gives_the_chats_back() {
        let db = Db::in_memory().unwrap();
        db.set_project_check("D:/a", "npm test", true).unwrap();
        db.set_kit_enabled("D:/a", ".agents/x.md", false).unwrap();
        db.copy_project_settings("D:/a", "D:/a-kopia").unwrap();
        assert_eq!(db.project_check("D:/a-kopia"), Some(("npm test".into(), true)));
        assert!(db.kit_off("D:/a-kopia").contains(".agents/x.md"));
        let s = db.create_session("x").unwrap();
        db.set_folders(&s.id, &["D:/a-kopia".into(), "D:/b".into()]).unwrap();
        db.move_project("D:/a-kopia", "D:/a").unwrap();
        assert_eq!(db.folders(&s.id), ["D:/a", "D:/b"]);
        assert_eq!(db.project_check("D:/a-kopia"), None);
    }

    #[test]
    fn each_project_has_its_own_check_command() {
        let db = Db::in_memory().unwrap();
        assert_eq!(db.project_check("D:/a"), None);
        db.set_project_check("D:/a", " npm test ", true).unwrap();
        db.set_project_check("D:/b", "cargo check", false).unwrap();
        assert_eq!(db.project_check("D:/a"), Some(("npm test".into(), true)));
        db.set_project_check("D:/a", "npm run lint", false).unwrap();
        assert_eq!(db.project_check("D:/a"), Some(("npm run lint".into(), false)));
        assert_eq!(db.project_check("D:/b"), Some(("cargo check".into(), false)));
    }

    #[test]
    fn kit_files_are_switched_off_per_project() {
        let tmp = tempfile::TempDir::new().unwrap();
        let db = Db::open(&tmp.path().join("kit.db")).unwrap();
        db.set_kit_enabled("D:/a", ".agents/x.md", false).unwrap();
        db.set_kit_enabled("D:/a", ".agents/x.md", false).unwrap();
        assert!(db.kit_off("D:/a").contains(".agents/x.md"));
        assert!(db.kit_off("D:/b").is_empty());
        db.set_kit_enabled("D:/a", ".agents/x.md", true).unwrap();
        assert!(db.kit_off("D:/a").is_empty());
    }

    /// A checkpoint of `files` backups of `size` bytes each, made `age_days` ago and tied to a reply.
    fn old_checkpoint(db: &Db, dir: &TempDir, session: &str, id: &str, age_days: i64, size: usize) -> i64 {
        let file = dir.path().join(format!("{id}.txt"));
        std::fs::write(&file, vec![b'x'; size]).unwrap();
        db.backup_file(session, id, &file).unwrap();
        let at = now_ms() - age_days * 86_400_000;
        db.conn().execute("UPDATE checkpoints SET created_at = ?2 WHERE id = ?1", params![id, at]).unwrap();
        let m = db.add_message(session, "assistant", "zmieniłem plik", None, None, None, false).unwrap();
        db.set_message_checkpoint(m.id, id).unwrap();
        m.id
    }

    fn checkpoint_ids(db: &Db) -> Vec<String> {
        let conn = db.conn();
        let mut st = conn.prepare("SELECT id FROM checkpoints ORDER BY created_at").unwrap();
        st.query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap()
    }

    #[test]
    fn old_file_backups_go_and_their_replies_no_longer_offer_undo() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("x").unwrap();
        old_checkpoint(&db, &tmp, &s.id, "stary", CHECKPOINT_DAYS + 1, 10);
        old_checkpoint(&db, &tmp, &s.id, "nowy", 1, 10);

        let done = db.tidy(now_ms()).unwrap();

        assert_eq!(done.checkpoints, 1);
        assert_eq!(checkpoint_ids(&db), ["nowy"]);
        let files: i64 = db.conn().query_row("SELECT COUNT(*) FROM checkpoint_files", [], |r| r.get(0)).unwrap();
        assert_eq!(files, 1, "its files went with it");
        let marks: Vec<Option<String>> =
            db.messages_of(&s.id).unwrap().iter().map(|m| m.checkpoint.as_ref().map(|c| c.id.clone())).collect();
        assert_eq!(marks, [None, Some("nowy".to_string())]);
        let left: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM messages WHERE checkpoint_id = 'stary'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0, "no reply points at a backup that is gone");
    }

    #[test]
    fn file_backups_over_the_budget_go_oldest_first() {
        let tmp = TempDir::new().unwrap();
        let db = db_in(&tmp);
        let s = db.create_session("x").unwrap();
        for (id, age) in [("a", 5), ("b", 4), ("c", 3), ("d", 2)] {
            old_checkpoint(&db, &tmp, &s.id, id, age, 1000);
        }
        let gone = db.prune_checkpoints(now_ms(), CHECKPOINT_DAYS, 2500).unwrap();
        assert_eq!(gone, 2);
        assert_eq!(checkpoint_ids(&db), ["c", "d"], "the newest that fit stay");
    }

    fn file_size(path: &Path) -> u64 {
        std::fs::metadata(path).unwrap().len()
    }

    /// Fills a session with `mb` megabytes of attachments and deletes it.
    fn fill_and_delete(db: &Db, mb: usize) {
        let s = db.create_session("duża").unwrap();
        for i in 0..mb {
            let m = db.add_message(&s.id, "user", "plik", None, None, None, false).unwrap();
            let mut file = crate::attachments::prepare("a.png", crate::attachments::tests::PNG_1PX).unwrap();
            file.data = vec![i as u8; 1024 * 1024];
            db.add_attachments(m.id, &[file]).unwrap();
        }
        db.delete_session(&s.id).unwrap();
    }

    #[test]
    fn the_database_file_shrinks_after_a_big_chat_is_deleted() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("test.db");
        let db = Db::open(&path).unwrap();
        fill_and_delete(&db, 40);
        db.conn().execute_batch("PRAGMA wal_checkpoint(TRUNCATE);").unwrap();
        let before = file_size(&path);
        assert!(before > 30 << 20, "the deleted data still takes room: {before}");

        let done = db.tidy(now_ms()).unwrap();

        assert!(done.freed_bytes > 30 << 20, "{done:?}");
        assert!(file_size(&path) < 5 << 20, "{}", file_size(&path));
    }

    #[test]
    fn an_older_database_is_switched_to_giving_room_back() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("test.db");
        // Made before the app set auto_vacuum: the setting is fixed when the first table is made.
        Connection::open(&path).unwrap().execute_batch("CREATE TABLE stare (x); DROP TABLE stare;").unwrap();
        let db = Db::open(&path).unwrap();
        let mode = |db: &Db| db.conn().query_row("PRAGMA auto_vacuum", [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(mode(&db), 0);
        fill_and_delete(&db, 40);

        db.tidy(now_ms()).unwrap();

        assert_eq!(mode(&db), 2, "incremental from now on");
        assert!(file_size(&path) < 5 << 20, "{}", file_size(&path));
        // Little to give back: no rewrite of the whole file.
        assert_eq!(db.tidy(now_ms()).unwrap().freed_bytes, 0);
    }

    #[test]
    fn a_rewrite_that_failed_waits_a_day_before_the_next_try() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("test.db");
        Connection::open(&path).unwrap().execute_batch("CREATE TABLE stare (x); DROP TABLE stare;").unwrap();
        let db = Db::open(&path).unwrap();
        fill_and_delete(&db, 40);
        let now = now_ms();
        // Another writer holds the file: the rewrite cannot run.
        let holder = Connection::open(&path).unwrap();
        holder.busy_timeout(std::time::Duration::ZERO).unwrap();
        holder.execute_batch("BEGIN IMMEDIATE;").unwrap();
        db.conn().busy_timeout(std::time::Duration::from_millis(50)).unwrap();
        assert!(db.give_room_back(now).is_err());
        holder.execute_batch("COMMIT").unwrap();

        assert_eq!(db.give_room_back(now + 60_000).unwrap(), 0, "not again a minute later");
        assert_eq!(db.give_room_back(now + REWRITE_RETRY_MS - 1).unwrap(), 0);
        assert!(db.give_room_back(now + REWRITE_RETRY_MS).unwrap() > 30 << 20, "the next day it does");
    }
}
