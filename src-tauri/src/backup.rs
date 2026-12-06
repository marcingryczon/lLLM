//! Settings tab "Dane": export to / import from one JSON file (conversations with attachments
//! and summaries, settings, memory — never API keys) and the daily copy of `lLLM.db`.
//!
//! Rows are copied column by column (`PRAGMA table_info`), so a file from an older or newer
//! version still imports: unknown columns are skipped, missing ones take their defaults.

use crate::config::AppSettings;
use crate::db::Db;
use crate::memory::{MemoryEntry, MemoryStore};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use ts_rs::TS;

pub const FORMAT: &str = "lllm-backup";
pub const VERSION: u32 = 1;
/// Folder of the daily copies, next to `config.json`.
pub const BACKUP_DIR: &str = "backups";

type Row = Map<String, Value>;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupFile {
    pub format: String,
    pub version: u32,
    pub exported_at: i64,
    pub app_version: String,
    #[serde(default)]
    pub settings: Option<AppSettings>,
    #[serde(default)]
    pub memory: Vec<MemoryNote>,
    #[serde(default)]
    pub sessions: Vec<SessionDump>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MemoryNote {
    pub title: String,
    pub content: String,
}

/// One conversation: rows of `sessions`, `messages`, `attachments` (by the old message id)
/// and `session_summaries`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionDump {
    pub session: Row,
    pub messages: Vec<Row>,
    pub attachments: Vec<Row>,
    pub summary: Option<Row>,
}

/// What the user picked to import.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct ImportParts {
    pub sessions: bool,
    pub settings: bool,
    pub memory: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ImportReport {
    pub sessions: u32,
    /// Conversations already in the database (same id) — left as they are.
    pub sessions_skipped: u32,
    pub messages: u32,
    pub memory: u32,
    /// Memory entries with a title that is already there.
    pub memory_skipped: u32,
    pub settings: bool,
}

/// State of the daily copies (Ustawienia → Dane).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BackupInfo {
    pub dir: String,
    pub count: u32,
    #[ts(type = "number")]
    pub bytes: u64,
    /// When the newest copy was written (ms since the epoch).
    #[ts(type = "number | null")]
    pub last_ms: Option<i64>,
}

/// The settings as they go into the file: API keys, the admin key, profile keys and the values
/// of MCP servers' environment variables (often tokens) are blanked.
pub fn without_secrets(s: &AppSettings) -> AppSettings {
    let mut out = s.clone();
    out.api_key.clear();
    out.admin_key.clear();
    out.profiles.iter_mut().for_each(|p| p.api_key.clear());
    for server in &mut out.mcp_servers {
        server.env.values_mut().for_each(String::clear);
    }
    out
}

/// Imported settings with this computer's keys put back where the file has none: the main and
/// admin key, a profile's key by profile name, an MCP variable by server id and variable name.
pub fn keep_secrets(mut imported: AppSettings, current: &AppSettings) -> AppSettings {
    if imported.api_key.is_empty() {
        imported.api_key = current.api_key.clone();
    }
    if imported.admin_key.is_empty() {
        imported.admin_key = current.admin_key.clone();
    }
    for p in imported.profiles.iter_mut().filter(|p| p.api_key.is_empty()) {
        if let Some(old) = current.profiles.iter().find(|o| o.name == p.name) {
            p.api_key = old.api_key.clone();
        }
    }
    for server in &mut imported.mcp_servers {
        let Some(old) = current.mcp_servers.iter().find(|o| o.id == server.id) else { continue };
        for (name, value) in server.env.iter_mut().filter(|(_, v)| v.is_empty()) {
            if let Some(v) = old.env.get(name) {
                *value = v.clone();
            }
        }
    }
    imported
}

fn sql_err(e: rusqlite::Error) -> String {
    format!("Błąd bazy: {e}")
}

fn to_json(v: rusqlite::types::ValueRef<'_>) -> Value {
    use base64::Engine;
    use rusqlite::types::ValueRef;
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => Value::from(i),
        ValueRef::Real(f) => Value::from(f),
        ValueRef::Text(t) => Value::from(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(b) => serde_json::json!({ "base64": base64::engine::general_purpose::STANDARD.encode(b) }),
    }
}

fn to_sql(v: &Value) -> rusqlite::types::Value {
    use base64::Engine;
    use rusqlite::types::Value as Sql;
    match v {
        Value::Null => Sql::Null,
        Value::Bool(b) => Sql::Integer(*b as i64),
        Value::Number(n) => n.as_i64().map(Sql::Integer).unwrap_or_else(|| Sql::Real(n.as_f64().unwrap_or(0.0))),
        Value::String(s) => Sql::Text(s.clone()),
        Value::Object(o) if o.len() == 1 && o.get("base64").is_some_and(Value::is_string) => {
            let text = o["base64"].as_str().unwrap_or_default();
            base64::engine::general_purpose::STANDARD.decode(text).map(Sql::Blob).unwrap_or(Sql::Null)
        }
        other => Sql::Text(other.to_string()),
    }
}

fn rows(conn: &rusqlite::Connection, sql: &str, key: &str) -> Result<Vec<Row>, String> {
    let mut stmt = conn.prepare(sql).map_err(sql_err)?;
    let names: Vec<String> = stmt.column_names().into_iter().map(String::from).collect();
    let mut out = Vec::new();
    let mut q = stmt.query([key]).map_err(sql_err)?;
    while let Some(r) = q.next().map_err(sql_err)? {
        let mut row = Row::new();
        for (i, name) in names.iter().enumerate() {
            row.insert(name.clone(), to_json(r.get_ref(i).map_err(sql_err)?));
        }
        out.push(row);
    }
    Ok(out)
}

fn columns(conn: &rusqlite::Connection, table: &str) -> Result<Vec<String>, String> {
    let mut stmt = conn.prepare(&format!("SELECT name FROM pragma_table_info('{table}')")).map_err(sql_err)?;
    let names = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(sql_err)?;
    names.collect::<Result<_, _>>().map_err(sql_err)
}

/// Inserts the columns of `row` the table knows (minus `skip`), with `set` on top; the new rowid.
fn insert(conn: &rusqlite::Connection, table: &str, row: &Row, skip: &[&str], set: &[(&str, Value)]) -> Result<i64, String> {
    let known = columns(conn, table)?;
    let mut names = Vec::new();
    let mut values = Vec::new();
    for (name, value) in row {
        if known.contains(name) && !skip.contains(&name.as_str()) && !set.iter().any(|(n, _)| n == name) {
            names.push(name.clone());
            values.push(to_sql(value));
        }
    }
    for (name, value) in set {
        names.push(name.to_string());
        values.push(to_sql(value));
    }
    let marks: Vec<String> = (1..=names.len()).map(|i| format!("?{i}")).collect();
    let sql = format!("INSERT INTO {table} ({}) VALUES ({})", names.join(", "), marks.join(", "));
    conn.execute(&sql, rusqlite::params_from_iter(values)).map_err(sql_err)?;
    Ok(conn.last_insert_rowid())
}

/// Everything for the file: all conversations (oldest first), the settings without keys and the memory.
pub fn export(db: &Db, settings: &AppSettings, memory: &[MemoryEntry], app_version: &str, now_ms: i64) -> Result<BackupFile, String> {
    let conn = db.conn();
    let mut stmt = conn.prepare("SELECT id FROM sessions ORDER BY created_at, id").map_err(sql_err)?;
    let ids: Vec<String> = stmt.query_map([], |r| r.get(0)).map_err(sql_err)?.collect::<Result<_, _>>().map_err(sql_err)?;
    let mut sessions = Vec::new();
    for id in ids {
        sessions.push(SessionDump {
            session: rows(&conn, "SELECT * FROM sessions WHERE id = ?1", &id)?.into_iter().next().unwrap_or_default(),
            messages: rows(&conn, "SELECT * FROM messages WHERE session_id = ?1 ORDER BY id", &id)?,
            attachments: rows(
                &conn,
                "SELECT a.* FROM attachments a JOIN messages m ON m.id = a.message_id WHERE m.session_id = ?1 ORDER BY a.id",
                &id,
            )?,
            summary: rows(&conn, "SELECT * FROM session_summaries WHERE session_id = ?1", &id)?.into_iter().next(),
        });
    }
    Ok(BackupFile {
        format: FORMAT.into(),
        version: VERSION,
        exported_at: now_ms,
        app_version: app_version.into(),
        settings: Some(without_secrets(settings)),
        memory: memory.iter().map(|e| MemoryNote { title: e.title.clone(), content: e.content.clone() }).collect(),
        sessions,
    })
}

/// Reads a file written by `export` (refuses anything else and files of a newer format).
pub fn parse(text: &str) -> Result<BackupFile, String> {
    let value: Value = serde_json::from_str(text).map_err(|_| "Plik nie jest kopią lLLM (to nie JSON).".to_string())?;
    if value.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err("Ten plik nie jest kopią lLLM.".into());
    }
    if value.get("version").and_then(Value::as_u64).unwrap_or(0) > VERSION as u64 {
        return Err("Plik pochodzi z nowszej wersji lLLM — zaktualizuj aplikację.".into());
    }
    serde_json::from_value(value).map_err(|e| format!("Uszkodzony plik kopii: {e}"))
}

/// Adds the conversations whose id is not in the database yet (in one transaction).
/// Returns (imported, skipped, messages). Message ids are new; attachments and the summary
/// follow them. Checkpoints (file backups of agent replies) are not part of the file.
pub fn import_sessions(db: &Db, sessions: &[SessionDump]) -> Result<(u32, u32, u32), String> {
    let conn = db.conn();
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    let (mut imported, mut skipped, mut messages) = (0, 0, 0);
    for dump in sessions {
        let Some(id) = dump.session.get("id").and_then(Value::as_str) else { continue };
        let exists = tx.prepare("SELECT 1 FROM sessions WHERE id = ?1").and_then(|mut s| s.exists([id])).map_err(sql_err)?;
        if exists {
            skipped += 1;
            continue;
        }
        insert(&tx, "sessions", &dump.session, &[], &[])?;
        let mut new_ids: Vec<(i64, i64)> = Vec::new();
        for m in &dump.messages {
            let new = insert(&tx, "messages", m, &["id", "checkpoint_id"], &[("session_id", Value::from(id))])?;
            if let Some(old) = m.get("id").and_then(Value::as_i64) {
                new_ids.push((old, new));
            }
            messages += 1;
        }
        new_ids.sort();
        let new_id = |old: i64| new_ids.iter().find(|(o, _)| *o == old).map(|(_, n)| *n);
        for a in &dump.attachments {
            let Some(message) = a.get("message_id").and_then(Value::as_i64).and_then(new_id) else { continue };
            insert(&tx, "attachments", a, &["id"], &[("message_id", Value::from(message))])?;
        }
        if let Some(summary) = &dump.summary {
            let upto = summary.get("upto").and_then(Value::as_i64).unwrap_or(0);
            if let Some((_, new)) = new_ids.iter().rev().find(|(old, _)| *old <= upto) {
                insert(&tx, "session_summaries", summary, &[], &[("session_id", Value::from(id)), ("upto", Value::from(*new))])?;
            }
        }
        imported += 1;
    }
    tx.commit().map_err(sql_err)?;
    Ok((imported, skipped, messages))
}

/// Adds the notes whose title is not in memory yet. Returns (added, skipped).
pub fn import_memory(store: &MemoryStore, notes: &[MemoryNote]) -> (u32, u32) {
    let existing: Vec<String> = store.list().into_iter().map(|e| e.id).collect();
    let (mut added, mut skipped) = (0, 0);
    for note in notes {
        if existing.contains(&crate::memory::slug(&note.title)) || store.remember(&note.title, &note.content).is_err() {
            skipped += 1;
        } else {
            added += 1;
        }
    }
    (added, skipped)
}

/// File name of the copy made on `day`.
pub fn copy_name(day: NaiveDate) -> String {
    format!("lLLM-{}.db", day.format("%Y-%m-%d"))
}

/// The copies in `dir` (files named like `copy_name`), newest first.
fn copies(dir: &Path) -> Vec<(NaiveDate, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<_> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let date = name.strip_prefix("lLLM-")?.strip_suffix(".db")?;
            Some((NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?, e.path()))
        })
        .collect();
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out
}

/// Writes a consistent copy of the database (`VACUUM INTO`, safe while the app runs) as
/// `day`'s copy and removes all but the newest `keep`.
fn write_copy(db: &Db, dir: &Path, day: NaiveDate, keep: u32) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("Nie można utworzyć folderu kopii: {e}"))?;
    let path = dir.join(copy_name(day));
    let tmp = path.with_extension("db.tmp");
    let _ = std::fs::remove_file(&tmp);
    db.conn().execute("VACUUM INTO ?1", [tmp.to_string_lossy()]).map_err(sql_err)?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("Nie można zapisać kopii: {e}"))?;
    for (_, old) in copies(dir).into_iter().skip(keep.max(1) as usize) {
        let _ = std::fs::remove_file(old);
    }
    Ok(path)
}

/// The copy at start: made only when there is none from `today` yet.
pub fn daily_backup(db: &Db, dir: &Path, today: NaiveDate, keep: u32) -> Result<Option<PathBuf>, String> {
    if copies(dir).iter().any(|(d, _)| *d == today) {
        return Ok(None);
    }
    write_copy(db, dir, today, keep).map(Some)
}

/// "Utwórz kopię teraz": today's copy, replaced when there is one.
pub fn backup_now(db: &Db, dir: &Path, today: NaiveDate, keep: u32) -> Result<PathBuf, String> {
    write_copy(db, dir, today, keep)
}

pub fn info(dir: &Path) -> BackupInfo {
    let list = copies(dir);
    let meta: Vec<_> = list.iter().filter_map(|(_, p)| std::fs::metadata(p).ok()).collect();
    let modified_ms = |m: &std::fs::Metadata| {
        m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_millis() as i64)
    };
    BackupInfo {
        dir: dir.to_string_lossy().into_owned(),
        count: list.len() as u32,
        bytes: meta.iter().map(|m| m.len()).sum(),
        last_ms: meta.first().and_then(modified_ms),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attachments::{Kind, Prepared};
    use crate::config::{ConnectionProfile, McpServer};
    use serde_json::json;
    use tempfile::TempDir;

    fn day(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn db_in(dir: &TempDir, name: &str) -> Db {
        Db::open(&dir.path().join(name)).unwrap()
    }

    fn secret_settings() -> AppSettings {
        let mut s = AppSettings::default();
        s.api_key = "klucz-api".into();
        s.admin_key = "klucz-admina".into();
        s.system_prompt = "Odpowiadaj krótko.".into();
        s.profiles = vec![ConnectionProfile { name: "PC".into(), api_base: "http://pc:5000/v1".into(), api_key: "klucz-profilu".into(), ..Default::default() }];
        s.mcp_servers = vec![McpServer {
            id: "gh".into(),
            name: "GitHub".into(),
            transport: "stdio".into(),
            env: [("GITHUB_TOKEN".to_string(), "ghp_tajne".to_string())].into(),
            ..Default::default()
        }];
        s
    }

    /// A conversation with a user message carrying an image, an answer, a tool turn and a summary.
    fn sample(db: &Db) -> String {
        let s = db.create_session("Zakupy").unwrap();
        db.set_session_model(&s.id, "qwen").unwrap();
        let u = db.add_message(&s.id, "user", "Co na zdjęciu?", None, None, None, false).unwrap();
        db.add_attachments(u.id, &[Prepared { name: "a.png".into(), mime: "image/png".into(), kind: Kind::Image, text: String::new(), data: vec![1, 2, 3, 250], size: 4, truncated: false }]).unwrap();
        let a = db.add_message(&s.id, "assistant", "Kot.", None, None, None, false).unwrap();
        db.set_reasoning(a.id, "myślę", Some(120)).unwrap();
        db.add_message(&s.id, "user", "A teraz?", None, None, None, false).unwrap();
        db.set_summary(&s.id, "Pytanie o kota.", a.id).unwrap();
        s.id
    }

    #[test]
    fn export_leaves_every_key_out_of_the_file() {
        let dir = TempDir::new().unwrap();
        let db = db_in(&dir, "a.db");
        sample(&db);
        let file = export(&db, &secret_settings(), &[], "0.9.0", 1_000).unwrap();
        let text = serde_json::to_string(&file).unwrap();
        for secret in ["klucz-api", "klucz-admina", "klucz-profilu", "ghp_tajne"] {
            assert!(!text.contains(secret), "{secret} leaked into the file");
        }
        assert!(text.contains("GITHUB_TOKEN"), "the variable stays, only its value is blank");
        assert!(text.contains("Odpowiadaj krótko."));
        assert_eq!((file.format.as_str(), file.version, file.app_version.as_str(), file.exported_at), (FORMAT, VERSION, "0.9.0", 1_000));
    }

    #[test]
    fn import_restores_messages_attachments_reasoning_and_summary_in_another_database() {
        let dir = TempDir::new().unwrap();
        let (from, to) = (db_in(&dir, "a.db"), db_in(&dir, "b.db"));
        to.create_session("Stara").unwrap();
        let other = to.list_sessions().unwrap()[0].id.clone();
        to.add_message(&other, "user", "zajmuje id 1", None, None, None, false).unwrap();
        let id = sample(&from);

        let text = serde_json::to_string(&export(&from, &AppSettings::default(), &[], "0.9.0", 1).unwrap()).unwrap();
        let file = parse(&text).unwrap();
        assert_eq!(import_sessions(&to, &file.sessions).unwrap(), (1, 0, 3));

        let session = to.list_sessions().unwrap().into_iter().find(|s| s.id == id).unwrap();
        assert_eq!((session.title.as_str(), session.model.as_deref()), ("Zakupy", Some("qwen")));
        let msgs = to.messages_of(&id).unwrap();
        assert_eq!(msgs.iter().map(|m| m.content.as_str()).collect::<Vec<_>>(), ["Co na zdjęciu?", "Kot.", "A teraz?"]);
        assert_eq!(msgs[1].reasoning.as_deref(), Some("myślę"));
        let att = &msgs[0].attachments[0];
        assert_eq!(att.name, "a.png");
        assert_eq!(to.attachment_image(att.id).unwrap(), from.attachment_image(from.messages_of(&id).unwrap()[0].attachments[0].id).unwrap());
        let summary = to.summary_of(&id).unwrap().unwrap();
        assert_eq!((summary.text.as_str(), summary.upto), ("Pytanie o kota.", msgs[1].id), "upto follows the new message ids");
        assert_eq!(to.messages_of(&other).unwrap().len(), 1, "the conversation already there is untouched");
    }

    #[test]
    fn a_conversation_that_is_already_there_is_skipped() {
        let dir = TempDir::new().unwrap();
        let db = db_in(&dir, "a.db");
        let id = sample(&db);
        let file = export(&db, &AppSettings::default(), &[], "0.9.0", 1).unwrap();
        assert_eq!(import_sessions(&db, &file.sessions).unwrap(), (0, 1, 0));
        assert_eq!(db.messages_of(&id).unwrap().len(), 3);
    }

    #[test]
    fn rows_from_another_version_import_with_unknown_columns_skipped() {
        let dir = TempDir::new().unwrap();
        let db = db_in(&dir, "a.db");
        let dump: SessionDump = serde_json::from_value(json!({
            "session": {"id": "s1", "title": "Z przyszłości", "created_at": 5, "updated_at": 6, "pinned": 1},
            "messages": [{"id": 40, "role": "user", "content": "hej", "timestamp": 5, "mood": "ok"}],
        }))
        .unwrap();
        assert_eq!(import_sessions(&db, &[dump]).unwrap(), (1, 0, 1));
        assert_eq!(db.messages_of("s1").unwrap()[0].content, "hej");
    }

    #[test]
    fn a_file_that_is_not_an_lllm_backup_is_refused() {
        assert!(parse("{\"format\":\"cos-innego\",\"version\":1}").unwrap_err().contains("nie jest kopią lLLM"));
        assert!(parse("nie json").is_err());
        assert!(parse(&json!({"format": FORMAT, "version": 99}).to_string()).unwrap_err().contains("nowszej wersji"));
        assert!(parse(&json!({"format": FORMAT, "version": 1, "exportedAt": 1, "appVersion": "0.9.0"}).to_string()).is_ok());
    }

    #[test]
    fn imported_settings_keep_the_keys_of_this_computer() {
        let current = secret_settings();
        let mut imported = without_secrets(&current);
        imported.system_prompt = "Nowy prompt.".into();
        imported.profiles.push(ConnectionProfile { name: "Nowy".into(), ..Default::default() });
        let merged = keep_secrets(imported, &current);
        assert_eq!((merged.api_key.as_str(), merged.admin_key.as_str()), ("klucz-api", "klucz-admina"));
        assert_eq!(merged.profiles[0].api_key, "klucz-profilu", "same profile name");
        assert_eq!(merged.profiles[1].api_key, "");
        assert_eq!(merged.mcp_servers[0].env["GITHUB_TOKEN"], "ghp_tajne");
        assert_eq!(merged.system_prompt, "Nowy prompt.");
    }

    #[test]
    fn memory_import_adds_new_entries_and_skips_titles_already_there() {
        let dir = TempDir::new().unwrap();
        let store = MemoryStore::new(dir.path().join("memory"));
        store.create("Imię", "Marek").unwrap();
        let notes = vec![
            MemoryNote { title: "Imię".into(), content: "Inne".into() },
            MemoryNote { title: "Projekt".into(), content: "lLLM".into() },
        ];
        assert_eq!(import_memory(&store, &notes), (1, 1));
        let mut titles: Vec<_> = store.list().into_iter().map(|e| (e.title, e.content)).collect();
        titles.sort();
        assert_eq!(titles, [("Imię".to_string(), "Marek".to_string()), ("Projekt".into(), "lLLM".into())]);
    }

    #[test]
    fn export_carries_memory_entries() {
        let dir = TempDir::new().unwrap();
        let db = db_in(&dir, "a.db");
        let entry = MemoryEntry { id: "imie".into(), title: "Imię".into(), content: "Marek".into(), updated_ms: 1 };
        let file = export(&db, &AppSettings::default(), &[entry], "0.9.0", 1).unwrap();
        assert_eq!(file.memory, [MemoryNote { title: "Imię".into(), content: "Marek".into() }]);
    }

    #[test]
    fn the_daily_copy_is_made_once_a_day_and_old_copies_are_removed() {
        let dir = TempDir::new().unwrap();
        let db = db_in(&dir, "lLLM.db");
        let id = sample(&db);
        let backups = dir.path().join(BACKUP_DIR);
        assert_eq!(copy_name(day("2026-12-06")), "lLLM-2026-12-06.db");

        let first = daily_backup(&db, &backups, day("2026-12-01"), 3).unwrap().unwrap();
        assert!(daily_backup(&db, &backups, day("2026-12-01"), 3).unwrap().is_none(), "one copy a day");
        let copy = Db::open(&first).unwrap();
        assert_eq!(copy.messages_of(&id).unwrap().len(), 3, "the copy is a working database");
        drop(copy);

        for d in ["2026-12-02", "2026-12-03", "2026-12-04"] {
            daily_backup(&db, &backups, day(d), 3).unwrap();
        }
        let mut names: Vec<_> = std::fs::read_dir(&backups).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names, ["lLLM-2026-12-02.db", "lLLM-2026-12-03.db", "lLLM-2026-12-04.db"]);

        std::fs::write(backups.join("notatka.txt"), "nie kopia").unwrap();
        let i = info(&backups);
        assert_eq!(i.count, 3, "other files are not copies");
        assert!(i.bytes > 0 && i.last_ms.is_some());
        assert_eq!(info(&dir.path().join("brak")).count, 0);
    }

    #[test]
    fn backup_now_replaces_todays_copy() {
        let dir = TempDir::new().unwrap();
        let db = db_in(&dir, "lLLM.db");
        let backups = dir.path().join(BACKUP_DIR);
        daily_backup(&db, &backups, day("2026-12-06"), 7).unwrap();
        let id = sample(&db);
        let path = backup_now(&db, &backups, day("2026-12-06"), 7).unwrap();
        assert_eq!(path.file_name().unwrap(), "lLLM-2026-12-06.db");
        assert_eq!(Db::open(&path).unwrap().messages_of(&id).unwrap().len(), 3);
        assert_eq!(info(&backups).count, 1);
    }
}
