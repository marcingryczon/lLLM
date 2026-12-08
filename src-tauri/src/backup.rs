//! Settings tab "Dane": export to / import from one JSON file (conversations with attachments
//! and summaries, settings, memory — never API keys) and ZIP copies of `lLLM.db` (on demand or every n hours).
//!
//! Rows are copied column by column (`PRAGMA table_info`), so a file from an older or newer
//! version still imports: unknown columns are skipped, missing ones take their defaults.

use crate::config::AppSettings;
use crate::db::Db;
use crate::memory::{MemoryEntry, MemoryStore};
use chrono::NaiveDateTime;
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
fn insert(
    conn: &rusqlite::Connection,
    table: &str,
    row: &Row,
    skip: &[&str],
    set: &[(&str, Value)],
) -> Result<i64, String> {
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
pub fn export(
    db: &Db,
    settings: &AppSettings,
    memory: &[MemoryEntry],
    app_version: &str,
    now_ms: i64,
) -> Result<BackupFile, String> {
    let conn = db.conn();
    let mut stmt = conn.prepare("SELECT id FROM sessions ORDER BY created_at, id").map_err(sql_err)?;
    let ids: Vec<String> =
        stmt.query_map([], |r| r.get(0)).map_err(sql_err)?.collect::<Result<_, _>>().map_err(sql_err)?;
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
        let exists =
            tx.prepare("SELECT 1 FROM sessions WHERE id = ?1").and_then(|mut s| s.exists([id])).map_err(sql_err)?;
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
                insert(
                    &tx,
                    "session_summaries",
                    summary,
                    &[],
                    &[("session_id", Value::from(id)), ("upto", Value::from(*new))],
                )?;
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

/// Name of the database inside a ZIP copy.
pub const DB_ENTRY: &str = "lLLM.db";

const NAME_TIME: &str = "%Y-%m-%d-%H%M";

/// File name of the copy made at `at`: `lLLM-YYYY-MM-DD-HHMM.zip`.
pub fn copy_name(at: NaiveDateTime) -> String {
    format!("lLLM-{}.zip", at.format(NAME_TIME))
}

/// Where copies go: the chosen folder, else `backups/` in the data folder.
pub fn copy_dir(settings: &AppSettings, data_dir: &Path) -> PathBuf {
    match settings.backup_dir.trim() {
        "" => data_dir.join(BACKUP_DIR),
        dir => PathBuf::from(dir),
    }
}

/// Whether the background check should make a copy now: backups on, cyclic mode, and no copy
/// yet (the first one comes at start) or the last one is at least `backup_every_hours` old.
pub fn is_due(settings: &AppSettings, last_ms: Option<i64>, now_ms: i64) -> bool {
    if !settings.db_backup || settings.backup_mode == crate::config::BACKUP_ONCE {
        return false;
    }
    let every = i64::from(settings.backup_every_hours.max(1)) * 3_600_000;
    last_ms.is_none_or(|last| now_ms - last >= every)
}

/// The copies in `dir` (files named like `copy_name`), newest first.
fn copies(dir: &Path) -> Vec<(NaiveDateTime, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<_> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let stamp = name.strip_prefix("lLLM-")?.strip_suffix(".zip")?;
            Some((NaiveDateTime::parse_from_str(stamp, NAME_TIME).ok()?, e.path()))
        })
        .collect();
    out.sort_by_key(|e| std::cmp::Reverse(e.0));
    out
}

/// Writes a consistent copy of the database (`VACUUM INTO`, safe while the app runs), packs it
/// into `copy_name(at)` (replacing a copy of the same minute) and removes all but the newest `keep`.
pub fn backup_now(db: &Db, dir: &Path, at: NaiveDateTime, keep: u32) -> Result<PathBuf, String> {
    use std::io::Write;
    std::fs::create_dir_all(dir).map_err(|e| format!("Nie można utworzyć folderu kopii: {e}"))?;
    let path = dir.join(copy_name(at));
    let raw = path.with_extension("db.tmp");
    let packed = path.with_extension("zip.tmp");
    let _ = std::fs::remove_file(&raw);
    let result = (|| {
        db.conn().execute("VACUUM INTO ?1", [raw.to_string_lossy()]).map_err(sql_err)?;
        let fail = |e: &dyn std::fmt::Display| format!("Nie można zapisać kopii: {e}");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&packed).map_err(|e| fail(&e))?);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .large_file(true);
        zip.start_file(DB_ENTRY, options).map_err(|e| fail(&e))?;
        std::io::copy(&mut std::fs::File::open(&raw).map_err(|e| fail(&e))?, &mut zip).map_err(|e| fail(&e))?;
        zip.finish().map_err(|e| fail(&e))?.flush().map_err(|e| fail(&e))?;
        std::fs::rename(&packed, &path).map_err(|e| fail(&e))
    })();
    let _ = std::fs::remove_file(&raw);
    if result.is_err() {
        let _ = std::fs::remove_file(&packed);
    }
    result?;
    for (_, old) in copies(dir).into_iter().skip(keep.max(1) as usize) {
        let _ = std::fs::remove_file(old);
    }
    Ok(path)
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

    fn db_in(dir: &TempDir, name: &str) -> Db {
        Db::open(&dir.path().join(name)).unwrap()
    }

    fn secret_settings() -> AppSettings {
        let mut s = AppSettings::default();
        s.api_key = "klucz-api".into();
        s.admin_key = "klucz-admina".into();
        s.system_prompt = "Odpowiadaj krótko.".into();
        s.profiles = vec![ConnectionProfile {
            name: "PC".into(),
            api_base: "http://pc:5000/v1".into(),
            api_key: "klucz-profilu".into(),
            ..Default::default()
        }];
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
        db.add_attachments(
            u.id,
            &[Prepared {
                name: "a.png".into(),
                mime: "image/png".into(),
                kind: Kind::Image,
                text: String::new(),
                data: vec![1, 2, 3, 250],
                size: 4,
                truncated: false,
            }],
        )
        .unwrap();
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
        assert_eq!(
            (file.format.as_str(), file.version, file.app_version.as_str(), file.exported_at),
            (FORMAT, VERSION, "0.9.0", 1_000)
        );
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
        assert_eq!(
            to.attachment_image(att.id).unwrap(),
            from.attachment_image(from.messages_of(&id).unwrap()[0].attachments[0].id).unwrap()
        );
        let summary = to.summary_of(&id).unwrap().unwrap();
        assert_eq!(
            (summary.text.as_str(), summary.upto),
            ("Pytanie o kota.", msgs[1].id),
            "upto follows the new message ids"
        );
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
        assert!(
            parse(&json!({"format": FORMAT, "version": 1, "exportedAt": 1, "appVersion": "0.9.0"}).to_string()).is_ok()
        );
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

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut n: Vec<_> =
            std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        n.sort();
        n
    }

    /// Unpacks the database from a ZIP copy and opens it.
    fn open_copy(zip_path: &Path, into: &TempDir) -> Db {
        let mut archive = zip::ZipArchive::new(std::fs::File::open(zip_path).unwrap()).unwrap();
        assert_eq!(archive.len(), 1);
        let mut entry = archive.by_name(DB_ENTRY).unwrap();
        let out = into.path().join("restored.db");
        std::io::copy(&mut entry, &mut std::fs::File::create(&out).unwrap()).unwrap();
        Db::open(&out).unwrap()
    }

    #[test]
    fn a_copy_is_a_zip_with_a_working_database_and_old_copies_are_removed() {
        let dir = TempDir::new().unwrap();
        let db = db_in(&dir, "lLLM.db");
        let id = sample(&db);
        let backups = dir.path().join("Kopie");
        assert_eq!(copy_name(at("2026-12-07 09:14")), "lLLM-2026-12-07-0914.zip");

        let first = backup_now(&db, &backups, at("2026-12-01 08:00"), 3).unwrap();
        let tmp = TempDir::new().unwrap();
        assert_eq!(open_copy(&first, &tmp).messages_of(&id).unwrap().len(), 3, "the copy holds the conversations");

        for t in ["2026-12-02 08:00", "2026-12-03 08:00", "2026-12-04 08:00"] {
            backup_now(&db, &backups, at(t), 3).unwrap();
        }
        assert_eq!(
            names(&backups),
            ["lLLM-2026-12-02-0800.zip", "lLLM-2026-12-03-0800.zip", "lLLM-2026-12-04-0800.zip"]
        );

        std::fs::write(backups.join("notatka.txt"), "nie kopia").unwrap();
        std::fs::write(backups.join("lLLM-2026-11-01.db"), "stara kopia z 0.9").unwrap();
        let i = info(&backups);
        assert_eq!(i.count, 3, "other files are not copies (and are never removed)");
        assert!(i.bytes > 0 && i.last_ms.is_some());
        assert_eq!(i.dir, backups.to_string_lossy());
        assert_eq!(info(&dir.path().join("brak")).count, 0);
        assert!(backups.join("lLLM-2026-11-01.db").exists());
    }

    #[test]
    fn a_copy_in_the_same_minute_replaces_the_previous_one() {
        let dir = TempDir::new().unwrap();
        let db = db_in(&dir, "lLLM.db");
        let backups = dir.path().join(BACKUP_DIR);
        backup_now(&db, &backups, at("2026-12-06 10:00"), 7).unwrap();
        let id = sample(&db);
        let path = backup_now(&db, &backups, at("2026-12-06 10:00"), 7).unwrap();
        let tmp = TempDir::new().unwrap();
        assert_eq!(open_copy(&path, &tmp).messages_of(&id).unwrap().len(), 3);
        assert_eq!(names(&backups), ["lLLM-2026-12-06-1000.zip"], "no temporary files are left");
    }

    #[test]
    fn an_automatic_copy_is_due_only_when_on_cyclic_and_the_interval_has_passed() {
        let mut s = AppSettings::default();
        let hour = 3_600_000;
        let now = 1_000 * hour;
        assert!(!is_due(&s, None, now), "off by default");
        s.db_backup = true;
        assert!(is_due(&s, None, now), "no copy yet: the first one at start");
        assert!(!is_due(&s, Some(now - 23 * hour), now));
        assert!(is_due(&s, Some(now - 24 * hour), now));
        s.backup_every_hours = 2;
        assert!(is_due(&s, Some(now - 3 * hour), now));
        s.backup_mode = crate::config::BACKUP_ONCE.into();
        assert!(!is_due(&s, None, now), "once = only from the button");
    }

    #[test]
    fn the_copy_folder_is_the_chosen_one_or_backups_next_to_the_config() {
        let mut s = AppSettings::default();
        let base = Path::new("C:/dane");
        assert_eq!(copy_dir(&s, base), base.join(BACKUP_DIR));
        s.backup_dir = "D:/Kopie/lLLM".into();
        assert_eq!(copy_dir(&s, base), PathBuf::from("D:/Kopie/lLLM"));
    }
}
