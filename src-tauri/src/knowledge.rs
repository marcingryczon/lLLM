//! Finding the parts of documents that fit a question: attachments too long for the model's
//! context and knowledge bases (permanent sets of files shared by many chats).
//!
//! Texts are cut into chunks (`chunks`) indexed by SQLite's FTS5 (`chunk_index`: folded text, so
//! case and diacritics do not matter). A question becomes a list of word beginnings — enough for
//! Polish endings without a language model — ranked with BM25. The chunks chosen for a message
//! are stored with it (`messages.context`): the conversation stays the same in later requests.

use crate::attachments::Prepared;
use crate::client::ToolSpec;
use crate::db::{Db, RusqliteError};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use ts_rs::TS;

pub const SEARCH_TOOL: &str = "search_documents";
/// Length of one chunk; it ends at the nearest paragraph, line or sentence before it.
const CHUNK_CHARS: usize = 1200;
/// Longest text of the chunks added to one message.
const MAX_CONTEXT_CHARS: usize = 24_000;
/// Chunks added when they share only one word with the question.
const WEAK_HITS: usize = 3;
/// Words of a question used in the search.
const MAX_TERMS: usize = 40;
/// Files read from one knowledge base.
const MAX_FILES: usize = 5000;
/// Plain text files above this are data dumps rather than documents.
const MAX_PLAIN_BYTES: u64 = 5 * 1024 * 1024;

pub const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS knowledge_bases (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS knowledge_sources (
    base_id TEXT NOT NULL REFERENCES knowledge_bases(id) ON DELETE CASCADE,
    path TEXT NOT NULL,
    PRIMARY KEY (base_id, path)
);
CREATE TABLE IF NOT EXISTS knowledge_docs (
    id INTEGER PRIMARY KEY,
    base_id TEXT NOT NULL REFERENCES knowledge_bases(id) ON DELETE CASCADE,
    path TEXT NOT NULL,
    size INTEGER NOT NULL,
    modified INTEGER NOT NULL,
    chars INTEGER NOT NULL DEFAULT 0,
    error TEXT,
    UNIQUE (base_id, path)
);
CREATE TABLE IF NOT EXISTS chunks (
    id INTEGER PRIMARY KEY,
    attachment_id INTEGER REFERENCES attachments(id) ON DELETE CASCADE,
    doc_id INTEGER REFERENCES knowledge_docs(id) ON DELETE CASCADE,
    pos INTEGER NOT NULL,
    text TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_chunks_attachment ON chunks(attachment_id, pos);
CREATE INDEX IF NOT EXISTS idx_chunks_doc ON chunks(doc_id, pos);
CREATE VIRTUAL TABLE IF NOT EXISTS chunk_index USING fts5(
    text, content='', contentless_delete=1, tokenize='unicode61 remove_diacritics 2'
);
CREATE TRIGGER IF NOT EXISTS chunks_deleted AFTER DELETE ON chunks BEGIN
    DELETE FROM chunk_index WHERE rowid = old.id;
END;
"#;

/// A knowledge base as the settings and the mode menu show it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct KnowledgeBase {
    pub id: String,
    pub name: String,
    /// Files and folders the user added.
    pub sources: Vec<String>,
    /// Files whose text can be searched.
    pub docs: u32,
    #[ts(type = "number")]
    pub chars: i64,
    /// Files that could not be read.
    pub problems: Vec<KnowledgeProblem>,
    /// When the files were last looked at in full (ms); `None` = never.
    #[ts(type = "number | null")]
    pub checked_at: Option<i64>,
    /// Why the last refresh failed (the files read before stay searchable).
    pub refresh_error: Option<String>,
    /// Sources that cannot be reached now (a detached disk, a moved folder): their files stay.
    pub away: Vec<String>,
    /// A refresh of this base runs now (filled in by the command, `RefreshGate`).
    pub refreshing: bool,
}

/// One refresh of a base at a time: a second one (the chat's background check, the user's
/// button) waits for the first instead of reading the same files twice.
#[derive(Default)]
pub struct RefreshGate {
    locks: std::sync::Mutex<std::collections::HashMap<String, std::sync::Arc<tokio::sync::Mutex<()>>>>,
}

impl RefreshGate {
    fn lock_of(&self, id: &str) -> std::sync::Arc<tokio::sync::Mutex<()>> {
        use crate::sync::LockExt;
        self.locks.lock_ok().entry(id.to_string()).or_default().clone()
    }

    /// Waits until no other refresh of `id` runs, then holds it until dropped.
    pub async fn hold(&self, id: &str) -> tokio::sync::OwnedMutexGuard<()> {
        self.lock_of(id).lock_owned().await
    }

    pub fn busy(&self, id: &str) -> bool {
        self.lock_of(id).try_lock().is_err()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct KnowledgeProblem {
    pub path: String,
    pub error: String,
}

/// Reading the files of a base (`knowledge/progress`).
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct KnowledgeProgress {
    pub id: String,
    pub done: u32,
    pub total: u32,
}

/// A document whose parts went to the model with a user message. A file of a knowledge base
/// carries where it is (`path`), its base and when it was read (`modified`), so two files of
/// the same name stay apart; an attachment, or an entry stored before 1.6.5, has only a name.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ContextFile {
    pub name: String,
    pub parts: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub base: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub modified: Option<i64>,
    /// The file changed (or left the base) since its parts went with the message: the model got
    /// what the message keeps, not what the file says now. Worked out when the chat is read.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub changed: bool,
}

/// One chunk found for a question.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub name: String,
    /// 1-based position and the number of chunks in the document.
    pub part: i64,
    pub parts: i64,
    pub text: String,
    /// The document in the database, for grouping: attachments positive, base files negative.
    doc: i64,
    /// A knowledge base's file: its full path, base and the time it was read.
    source: Option<(String, String, i64)>,
    /// How many words of the question it has.
    matched: usize,
}

/// Longest text of one attachment sent whole: a third of the context (3 characters ≈ a token).
/// All of them together may take half of it.
pub fn inline_limits(context: Option<u32>) -> (usize, usize) {
    match context {
        Some(c) => (c as usize, c as usize * 3 / 2),
        None => (200_000, usize::MAX),
    }
}

/// Characters of chunks that go with one message: at most an eighth of the context.
fn context_chars(context: Option<u32>) -> usize {
    context.map_or(16_000, |c| (c as usize * 3 / 8).clamp(CHUNK_CHARS, MAX_CONTEXT_CHARS))
}

/// The text cut into chunks at paragraphs, else lines, sentences or words.
pub fn split(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.trim().chars().collect();
    let mut out = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        let mut end = (start + CHUNK_CHARS).min(chars.len());
        if end < chars.len() {
            let from = start + CHUNK_CHARS / 2;
            let last = |f: &dyn Fn(usize) -> bool| (from..end).rev().find(|&i| f(i)).map(|i| i + 1);
            end = last(&|i| chars[i] == '\n' && chars[i - 1] == '\n')
                .or_else(|| last(&|i| chars[i] == '\n'))
                .or_else(|| last(&|i| chars[i] == ' ' && matches!(chars[i - 1], '.' | '!' | '?')))
                .or_else(|| last(&|i| chars[i].is_whitespace()))
                .unwrap_or(end);
        }
        let chunk: String = chars[start..end].iter().collect();
        if !chunk.trim().is_empty() {
            out.push(chunk.trim().to_string());
        }
        start = end;
    }
    out
}

/// Words that say nothing about the subject (folded; Polish and English).
const STOP_WORDS: &str = include_str!("stop-words.txt");

/// What the question looks for: beginnings of its words (folded), so other endings match too.
pub fn terms(question: &str) -> Vec<String> {
    let folded = crate::search::fold_text(question);
    let mut out: Vec<String> = Vec::new();
    for word in folded.split(|c: char| !c.is_alphanumeric()) {
        let length = word.chars().count();
        let number = length > 0 && word.chars().all(|c| c.is_ascii_digit());
        if (length < 3 && !number) || STOP_WORDS.split_whitespace().any(|s| s == word) {
            continue;
        }
        let keep = match length {
            _ if number => length,
            0..=3 => length,
            4..=5 => length - 1,
            6..=8 => length - 2,
            _ => length - 3,
        };
        let term: String = word.chars().take(keep).collect();
        if !out.contains(&term) {
            out.push(term);
        }
        if out.len() == MAX_TERMS {
            break;
        }
    }
    out
}

/// FTS5 query: any of the word beginnings (numbers whole).
fn match_query(terms: &[String]) -> String {
    let one = |t: &String| format!("\"{t}\"{}", if is_number(t) { "" } else { "*" });
    terms.iter().map(one).collect::<Vec<_>>().join(" OR ")
}

fn is_number(term: &str) -> bool {
    term.chars().all(|c| c.is_ascii_digit())
}

fn words_matched(text: &str, terms: &[String]) -> usize {
    let folded = crate::search::fold_text(text);
    let words: std::collections::HashSet<&str> = folded.split(|c: char| !c.is_alphanumeric()).collect();
    let has = |t: &String| match is_number(t) {
        true => words.contains(t.as_str()),
        false => words.iter().any(|w| w.starts_with(t.as_str())),
    };
    terms.iter().filter(|t| has(t)).count()
}

/// The chunks as the model gets them.
pub fn render(found: &[Found]) -> String {
    found
        .iter()
        .map(|f| {
            let name = f.name.replace('"', "'");
            let path =
                f.source.as_ref().map(|(p, ..)| format!(" path=\"{}\"", p.replace('"', "'"))).unwrap_or_default();
            format!("<fragment file=\"{name}\"{path} part=\"{}/{}\">\n{}\n</fragment>", f.part, f.parts, f.text)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Which documents the chunks come from, in the same order.
pub fn files_of(found: &[Found]) -> Vec<ContextFile> {
    let mut out: Vec<ContextFile> = Vec::new();
    let mut docs: Vec<i64> = Vec::new();
    for f in found {
        match docs.iter().position(|d| *d == f.doc) {
            Some(i) => out[i].parts += 1,
            None => {
                docs.push(f.doc);
                let (path, base, modified) = match &f.source {
                    Some((p, b, m)) => (Some(p.clone()), Some(b.clone()), Some(*m)),
                    None => (None, None, None),
                };
                out.push(ContextFile { name: f.name.clone(), parts: 1, path, base, modified, changed: false });
            }
        }
    }
    out
}

/// Takes chunks (best first) while they fit in `limit` characters, then puts each document's
/// chunks together in reading order.
fn select(found: Vec<Found>, limit: usize) -> Vec<Found> {
    let mut used = 0;
    let mut out: Vec<Found> = Vec::new();
    for f in found {
        let length = f.text.chars().count();
        if used + length > limit && !out.is_empty() {
            continue;
        }
        used += length;
        out.push(f);
    }
    let order: Vec<i64> = out.iter().map(|f| f.doc).collect();
    out.sort_by_key(|f| (order.iter().position(|d| *d == f.doc), f.part));
    out
}

pub fn tool_spec() -> ToolSpec {
    ToolSpec {
        r#type: "function".into(),
        function: crate::client::ToolFunctionSpec {
            name: SEARCH_TOOL.into(),
            description: Some(tr!("knowledge.d-tool")),
            parameters: serde_json::json!({
                "type": "object",
                "properties": { "query": { "type": "string", "description": tr!("knowledge.a-query") } },
                "required": ["query"]
            }),
        },
    }
}

/// Files of the sources: documents and plain text, folders with everything below them.
fn files_in(sources: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut stack: Vec<PathBuf> = sources.iter().rev().cloned().collect();
    while let Some(path) = stack.pop() {
        if out.len() >= MAX_FILES {
            break;
        }
        if path.is_dir() {
            let wanted = |p: &PathBuf| {
                let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
                let skipped = name.starts_with('.') || name.starts_with("~$");
                !skipped
                    && !crate::tools::SKIP_DIRS.contains(&name.as_str())
                    && (p.is_dir() || is_readable_kind(p))
                    && !p.is_symlink()
            };
            let entries = std::fs::read_dir(&path).into_iter().flatten().flatten().map(|e| e.path());
            let mut inside: Vec<PathBuf> = entries.filter(wanted).collect();
            inside.sort();
            stack.extend(inside.into_iter().rev());
        } else if path.is_file() && seen.insert(path.clone()) {
            out.push(path);
        }
    }
    out
}

const TEXT_KINDS: &str = "txt md markdown rst adoc org tex csv tsv json jsonl yaml yml toml xml html htm log ini cfg \
sql rs ts tsx js jsx py java kt cs c h cpp hpp go rb php swift sh ps1 bat css scss vue svelte srt vtt";

/// In a folder only files that look like text or documents count (no pictures, archives, programs).
fn is_readable_kind(path: &Path) -> bool {
    if crate::attachments::is_document(&path.to_string_lossy()) {
        return true;
    }
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    TEXT_KINDS.split_whitespace().any(|e| e == ext) && std::fs::metadata(path).is_ok_and(|m| m.len() <= MAX_PLAIN_BYTES)
}

/// Size and modification time: a file with the same ones is not read again.
fn stamp(path: &Path) -> Option<(i64, i64)> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64;
    Some((meta.len() as i64, modified))
}

fn read_text(path: &Path) -> Result<String, String> {
    let name = file_name(&path.to_string_lossy());
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > crate::attachments::MAX_FILE_BYTES as u64 {
        return Err(tr!("attachments.too-large", name, mb = crate::attachments::MAX_FILE_BYTES / 1024 / 1024));
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let prepared = crate::attachments::prepare(&name, &bytes)?;
    match prepared.kind {
        crate::attachments::Kind::Text => Ok(prepared.text),
        crate::attachments::Kind::Image => Err(tr!("knowledge.no-pictures", name)),
    }
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().map_or_else(|| path.to_string(), |n| n.to_string_lossy().to_string())
}

fn err(e: rusqlite::Error) -> RusqliteError {
    RusqliteError(e.to_string())
}

/// Stores and indexes the chunks of one document.
fn put_chunks(
    tx: &rusqlite::Transaction<'_>,
    attachment: Option<i64>,
    doc: Option<i64>,
    name: &str,
    text: &str,
) -> rusqlite::Result<()> {
    let mut chunk = tx.prepare_cached("INSERT INTO chunks (attachment_id, doc_id, pos, text) VALUES (?1,?2,?3,?4)")?;
    let mut index = tx.prepare_cached("INSERT INTO chunk_index (rowid, text) VALUES (?1, ?2)")?;
    // The file name is searched with every chunk: a question often names the document.
    let name = crate::search::fold_text(name);
    for (pos, part) in split(text).into_iter().enumerate() {
        chunk.execute(params![attachment, doc, pos as i64, part])?;
        index.execute(params![tx.last_insert_rowid(), format!("{name}\n{}", crate::search::fold_text(&part))])?;
    }
    Ok(())
}

impl Db {
    pub fn knowledge_bases(&self) -> Result<Vec<KnowledgeBase>, RusqliteError> {
        let guard = self.conn();
        let mut stmt = guard.prepare("SELECT id, name FROM knowledge_bases ORDER BY created_at, name").map_err(err)?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).map_err(err)?;
        let mut out = Vec::new();
        for row in rows {
            let (id, name) = row.map_err(err)?;
            let mut paths = guard
                .prepare_cached("SELECT path FROM knowledge_sources WHERE base_id = ?1 ORDER BY path")
                .map_err(err)?;
            let sources: Vec<String> = paths.query_map([&id], |r| r.get(0)).map_err(err)?.flatten().collect();
            let (docs, chars) = guard
                .query_row(
                    "SELECT COUNT(*), COALESCE(SUM(chars), 0) FROM knowledge_docs WHERE base_id = ?1 AND error IS NULL",
                    [&id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .map_err(err)?;
            let mut bad = guard
                .prepare_cached(
                    "SELECT path, error FROM knowledge_docs WHERE base_id = ?1 AND error IS NOT NULL ORDER BY path",
                )
                .map_err(err)?;
            let problems = bad
                .query_map([&id], |r| Ok(KnowledgeProblem { path: r.get(0)?, error: r.get(1)? }))
                .map_err(err)?
                .flatten()
                .collect();
            let (checked_at, refresh_error) = guard
                .query_row("SELECT checked_at, refresh_error FROM knowledge_bases WHERE id = ?1", [&id], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .map_err(err)?;
            let away = sources.iter().filter(|p: &&String| !Path::new(p.as_str()).exists()).cloned().collect();
            out.push(KnowledgeBase {
                id,
                name,
                sources,
                docs,
                chars,
                problems,
                checked_at,
                refresh_error,
                away,
                refreshing: false,
            });
        }
        Ok(out)
    }

    /// A new base (empty `id`) or a new name for one; returns its id.
    pub fn save_knowledge_base(&self, id: &str, name: &str) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err(tr!("knowledge.no-name"));
        }
        let conn = self.conn();
        let taken: bool = conn
            .prepare("SELECT 1 FROM knowledge_bases WHERE name = ?1 COLLATE NOCASE AND id <> ?2")
            .and_then(|mut s| s.exists(params![name, id]))
            .map_err(|e| e.to_string())?;
        if taken {
            return Err(tr!("knowledge.name-taken", name));
        }
        let id = if id.is_empty() { uuid::Uuid::new_v4().to_string() } else { id.to_string() };
        conn.execute(
            "INSERT INTO knowledge_bases (id, name, created_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET name = ?2",
            params![id, name, chrono::Utc::now().timestamp_millis()],
        )
        .map_err(|e| e.to_string())?;
        Ok(id)
    }

    pub fn delete_knowledge_base(&self, id: &str) -> Result<(), RusqliteError> {
        self.conn().execute("DELETE FROM knowledge_bases WHERE id = ?1", [id]).map(|_| ()).map_err(err)
    }

    pub fn add_knowledge_sources(&self, id: &str, paths: &[String]) -> Result<(), RusqliteError> {
        let conn = self.conn();
        for path in paths {
            conn.execute("INSERT OR IGNORE INTO knowledge_sources (base_id, path) VALUES (?1, ?2)", params![id, path])
                .map_err(err)?;
        }
        Ok(())
    }

    /// Takes a file or folder out of the base; its documents go with the next refresh.
    pub fn remove_knowledge_source(&self, id: &str, path: &str) -> Result<(), RusqliteError> {
        self.conn()
            .execute("DELETE FROM knowledge_sources WHERE base_id = ?1 AND path = ?2", params![id, path])
            .map(|_| ())
            .map_err(err)
    }

    /// Reads new and changed files of the base and forgets the ones that are gone. Files under a
    /// source that cannot be reached now (an unplugged drive) are kept.
    pub fn refresh_knowledge(&self, id: &str, progress: impl FnMut(u32, u32)) -> Result<(), RusqliteError> {
        let result = self.read_base(id, progress);
        self.record_refresh(id, result.as_ref().map(|_| ()).map_err(|e| e.0.clone()));
        result
    }

    /// Notes how a refresh ended: a good one sets `checked_at` and clears the error, a failed one
    /// keeps the last good time and names what went wrong.
    pub fn record_refresh(&self, id: &str, result: Result<(), String>) {
        let conn = self.conn();
        let done = match &result {
            Ok(()) => conn.execute(
                "UPDATE knowledge_bases SET checked_at = ?2, refresh_error = NULL WHERE id = ?1",
                params![id, crate::db::now_ms()],
            ),
            Err(e) => conn.execute("UPDATE knowledge_bases SET refresh_error = ?2 WHERE id = ?1", params![id, e]),
        };
        if let Err(e) = done {
            log::warn!("knowledge base {id}: the refresh could not be recorded: {e}");
        }
    }

    fn read_base(&self, id: &str, mut progress: impl FnMut(u32, u32)) -> Result<(), RusqliteError> {
        let Some(base) = self.knowledge_bases()?.into_iter().find(|b| b.id == id) else { return Ok(()) };
        let (here, away): (Vec<PathBuf>, Vec<PathBuf>) =
            base.sources.iter().map(PathBuf::from).partition(|p| p.exists());
        let files = files_in(&here);
        let known: std::collections::HashMap<String, (i64, i64, i64)> = {
            let guard = self.conn();
            let mut stmt =
                guard.prepare("SELECT path, id, size, modified FROM knowledge_docs WHERE base_id = ?1").map_err(err)?;
            let rows = stmt.query_map([id], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?)))).map_err(err)?;
            rows.flatten().collect()
        };
        let present: std::collections::HashSet<String> =
            files.iter().map(|f| f.to_string_lossy().to_string()).collect();
        for (path, (doc, ..)) in &known {
            if !present.contains(path) && !away.iter().any(|a| Path::new(path).starts_with(a)) {
                self.conn().execute("DELETE FROM knowledge_docs WHERE id = ?1", [doc]).map_err(err)?;
            }
        }
        let changed: Vec<(String, &PathBuf, (i64, i64))> = files
            .iter()
            .filter_map(|f| {
                let (key, stamp) = (f.to_string_lossy().to_string(), stamp(f)?);
                (known.get(&key).map(|k| (k.1, k.2)) != Some(stamp)).then_some((key, f, stamp))
            })
            .collect();
        let total = changed.len() as u32;
        for (done, (key, path, (size, modified))) in changed.iter().enumerate() {
            progress(done as u32, total);
            // Read before taking the connection: OCR of a scan may take minutes.
            let text = read_text(path);
            let mut guard = self.conn();
            let tx = guard.transaction().map_err(err)?;
            let exists = tx
                .query_row("SELECT 1 FROM knowledge_bases WHERE id = ?1", [id], |_| Ok(()))
                .optional()
                .map_err(err)?;
            if exists.is_none() {
                return Ok(()); // deleted meanwhile
            }
            tx.execute("DELETE FROM knowledge_docs WHERE base_id = ?1 AND path = ?2", params![id, key]).map_err(err)?;
            let (chars, error) = match &text {
                Ok(t) => (t.chars().count() as i64, None),
                Err(e) => (0, Some(e)),
            };
            tx.execute(
                "INSERT INTO knowledge_docs (base_id, path, size, modified, chars, error) VALUES (?1,?2,?3,?4,?5,?6)",
                params![id, key, size, modified, chars, error],
            )
            .map_err(err)?;
            if let Ok(text) = &text {
                put_chunks(&tx, None, Some(tx.last_insert_rowid()), &file_name(key), text).map_err(err)?;
            }
            tx.commit().map_err(err)?;
        }
        progress(total, total);
        Ok(())
    }

    /// Ids of the knowledge bases the session uses.
    pub fn session_knowledge(&self, id: &str) -> Vec<String> {
        let stored: Option<String> =
            self.conn().query_row("SELECT knowledge FROM sessions WHERE id = ?1", [id], |r| r.get(0)).ok().flatten();
        stored.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn set_session_knowledge(&self, id: &str, bases: &[String]) -> Result<(), RusqliteError> {
        let list = (!bases.is_empty()).then(|| serde_json::json!(bases).to_string());
        self.conn()
            .execute("UPDATE sessions SET knowledge = ?2 WHERE id = ?1", params![id, list])
            .map(|_| ())
            .map_err(err)
    }

    /// Characters of the session's documents that are sent whole.
    pub fn inlined_chars(&self, session_id: &str) -> usize {
        self.conn()
            .query_row(
                "SELECT COALESCE(SUM(length(a.text)), 0) FROM attachments a JOIN messages m ON m.id = a.message_id
                 WHERE m.session_id = ?1 AND a.excerpted = 0",
                [session_id],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0) as usize
    }

    /// Is there anything for `search_documents` in this session?
    pub fn has_documents(&self, session_id: &str) -> bool {
        let long: bool = self
            .conn()
            .prepare(
                "SELECT 1 FROM attachments a JOIN messages m ON m.id = a.message_id
                 WHERE m.session_id = ?1 AND a.excerpted = 1",
            )
            .and_then(|mut s| s.exists([session_id]))
            .unwrap_or(false);
        long || !self.session_knowledge(session_id).is_empty()
    }

    /// Long attachments are indexed when first searched (also after an import or in a branch).
    fn index_attachments(&self, session_id: &str) -> Result<(), RusqliteError> {
        let mut guard = self.conn();
        let missing: Vec<(i64, String, String)> = {
            let mut stmt = guard
                .prepare(
                    "SELECT a.id, a.name, a.text FROM attachments a JOIN messages m ON m.id = a.message_id
                     WHERE m.session_id = ?1 AND a.excerpted = 1
                       AND NOT EXISTS (SELECT 1 FROM chunks c WHERE c.attachment_id = a.id)",
                )
                .map_err(err)?;
            let rows = stmt.query_map([session_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(err)?;
            rows.flatten().collect()
        };
        for (id, name, text) in missing {
            let tx = guard.transaction().map_err(err)?;
            put_chunks(&tx, Some(id), None, &name, &text).map_err(err)?;
            tx.commit().map_err(err)?;
        }
        Ok(())
    }

    /// Chunks of the session's long attachments and knowledge bases that fit the question, the
    /// best first.
    fn find_chunks(&self, session_id: &str, terms: &[String]) -> Result<Vec<Found>, RusqliteError> {
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let bases = serde_json::json!(self.session_knowledge(session_id)).to_string();
        let guard = self.conn();
        let mut stmt = guard
            .prepare(
                "SELECT COALESCE(a.name, d.path), c.pos, c.text, COALESCE(a.id, -d.id),
                        d.path, d.base_id, d.modified,
                        CASE WHEN a.id IS NULL THEN (SELECT COUNT(*) FROM chunks x WHERE x.doc_id = d.id)
                             ELSE (SELECT COUNT(*) FROM chunks x WHERE x.attachment_id = a.id) END
                 FROM chunk_index JOIN chunks c ON c.id = chunk_index.rowid
                 LEFT JOIN attachments a ON a.id = c.attachment_id
                 LEFT JOIN messages m ON m.id = a.message_id
                 LEFT JOIN knowledge_docs d ON d.id = c.doc_id
                 WHERE chunk_index MATCH ?1
                   AND (m.session_id = ?2 OR d.base_id IN (SELECT value FROM json_each(?3)))
                 ORDER BY bm25(chunk_index) LIMIT 60",
            )
            .map_err(err)?;
        let rows = stmt
            .query_map(params![match_query(terms), session_id, bases], |r| {
                let (name, text): (String, String) = (file_name(&r.get::<_, String>(0)?), r.get(2)?);
                let matched = words_matched(&format!("{name}\n{text}"), terms);
                let source = match r.get::<_, Option<String>>(4)? {
                    Some(path) => Some((path, r.get(5)?, r.get(6)?)),
                    None => None,
                };
                let part = r.get::<_, i64>(1)? + 1;
                Ok(Found { matched, name, part, text, doc: r.get(3)?, source, parts: r.get(7)? })
            })
            .map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)
    }

    /// The beginning of an attachment and parts spread over it: for "summarize this" and other
    /// questions whose words are not in the text.
    fn spread(&self, attachment: i64, limit: usize) -> Result<Vec<Found>, RusqliteError> {
        let guard = self.conn();
        let parts: i64 = guard
            .query_row("SELECT COUNT(*) FROM chunks WHERE attachment_id = ?1", [attachment], |r| r.get(0))
            .map_err(err)?;
        let wanted = ((limit / CHUNK_CHARS) as i64).clamp(1, parts.max(1));
        let mut stmt = guard
            .prepare(
                "SELECT a.name, c.pos, c.text FROM chunks c JOIN attachments a ON a.id = c.attachment_id
                 WHERE c.attachment_id = ?1 AND c.pos = ?2",
            )
            .map_err(err)?;
        let mut out = Vec::new();
        for i in 0..wanted {
            let found = stmt
                .query_row(params![attachment, i * parts / wanted], |r| {
                    let part = r.get::<_, i64>(1)? + 1;
                    Ok(Found {
                        name: r.get(0)?,
                        part,
                        text: r.get(2)?,
                        parts,
                        doc: attachment,
                        source: None,
                        matched: 0,
                    })
                })
                .optional()
                .map_err(err)?;
            out.extend(found);
        }
        Ok(out)
    }

    /// Marks the documents of knowledge bases that changed, or left their base, since their
    /// parts went with a message (`ContextFile.changed`); attachments and older entries never.
    pub fn mark_changed_sources(&self, messages: &mut [crate::db::Message]) {
        let guard = self.conn();
        let Ok(mut stmt) = guard.prepare("SELECT modified FROM knowledge_docs WHERE base_id = ?1 AND path = ?2") else {
            return;
        };
        for file in messages.iter_mut().flat_map(|m| m.context_files.iter_mut()) {
            let (Some(path), Some(base), Some(modified)) = (&file.path, &file.base, file.modified) else { continue };
            let now: Option<i64> = stmt.query_row(params![base, path], |r| r.get(0)).optional().ok().flatten();
            file.changed = now != Some(modified);
        }
    }

    /// The fragments that went with a user message, as the model got them (`None` = none).
    pub fn message_context(&self, message_id: i64) -> Result<Option<String>, RusqliteError> {
        self.conn()
            .query_row("SELECT context FROM messages WHERE id = ?1", [message_id], |r| r.get(0))
            .optional()
            .map(Option::flatten)
            .map_err(err)
    }

    /// `search_documents`: what the agent gets for its own question.
    pub fn search_documents(&self, session_id: &str, query: &str) -> Result<String, RusqliteError> {
        self.index_attachments(session_id)?;
        let found = select(self.find_chunks(session_id, &terms(query))?, MAX_CONTEXT_CHARS / 2);
        Ok(if found.is_empty() { tr!("knowledge.nothing") } else { render(&found) })
    }

    /// Chooses the chunks for a user message and stores them with it (or clears them).
    pub fn add_context(
        &self,
        session_id: &str,
        message_id: i64,
        question: &str,
        context: Option<u32>,
    ) -> Result<(), RusqliteError> {
        let found = match self.has_documents(session_id) {
            true => self.chunks_for_message(session_id, message_id, question, context_chars(context))?,
            false => Vec::new(),
        };
        let text = (!found.is_empty()).then(|| format!("{}\n{}", tr!("knowledge.fragments"), render(&found)));
        let files = (!found.is_empty()).then(|| serde_json::json!(files_of(&found)).to_string());
        self.conn()
            .execute(
                "UPDATE messages SET context = ?2, context_files = ?3 WHERE id = ?1",
                params![message_id, text, files],
            )
            .map(|_| ())
            .map_err(err)
    }

    fn chunks_for_message(
        &self,
        session_id: &str,
        message_id: i64,
        question: &str,
        limit: usize,
    ) -> Result<Vec<Found>, RusqliteError> {
        self.index_attachments(session_id)?;
        let terms = terms(question);
        let mut found = self.find_chunks(session_id, &terms)?;
        // One common word is a weak reason: such chunks go only when there is nothing better.
        let strong = terms.len().min(2);
        if found.iter().any(|f| f.matched >= strong) {
            found.retain(|f| f.matched >= strong);
        } else {
            found.truncate(WEAK_HITS);
        }
        // Documents attached to this very message always show something.
        let attached: Vec<i64> = {
            let guard = self.conn();
            let mut stmt = guard
                .prepare("SELECT id FROM attachments WHERE message_id = ?1 AND excerpted = 1 ORDER BY id")
                .map_err(err)?;
            let rows = stmt.query_map([message_id], |r| r.get(0)).map_err(err)?;
            rows.flatten().collect()
        };
        let share = limit / attached.len().max(1);
        let mut first = Vec::new();
        for id in &attached {
            let mine = || found.iter().filter(|f| f.doc == *id);
            if mine().next().is_none() {
                first.extend(self.spread(*id, share)?);
            } else if !mine().any(|f| f.part == 1) && share > 2 * CHUNK_CHARS {
                first.extend(self.spread(*id, 1)?); // the beginning says what the document is
            }
        }
        first.extend(found);
        Ok(select(first, limit))
    }
}

/// Which of the new files are too long to send whole, given what the session already sends.
pub fn mark_long(files: &mut [Prepared], already: usize, context: Option<u32>) {
    let (one, all) = inline_limits(context);
    let mut used = already;
    for f in files {
        let chars = f.text.chars().count();
        f.excerpted = chars > 0 && (chars > one || used.saturating_add(chars) > all);
        if !f.excerpted {
            used += chars;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attachments::prepare;

    /// A long contract: section n speaks about its own subject.
    fn contract() -> String {
        (0..200)
            .map(|n| match n {
                120 => {
                    "§ 120. Kara umowna za opóźnienie wynosi 0,5% wartości zamówienia za każdy dzień.\n\n".to_string()
                }
                _ => format!("§ {n}. Postanowienie numer {n} dotyczy spraw porządkowych i zwykłych formalności.\n\n"),
            })
            .collect()
    }

    #[test]
    fn text_is_cut_at_paragraphs_and_nothing_is_lost() {
        let text = contract();
        let parts = split(&text);
        assert!(parts.len() > 8);
        assert!(parts.iter().all(|p| p.chars().count() <= CHUNK_CHARS && p.starts_with('§')));
        let words = |s: &str| s.split_whitespace().map(str::to_string).collect::<Vec<_>>();
        assert_eq!(words(&parts.join("\n")), words(&text));
        assert_eq!(split(&"x".repeat(CHUNK_CHARS * 2)).len(), 2, "a text without any break");
        assert!(split("  \n ").is_empty());
    }

    #[test]
    fn a_question_becomes_word_beginnings_without_filler() {
        assert_eq!(terms("Jaka jest kara za opóźnienie w umowie?"), ["kar", "opoznie", "umow"]);
        assert_eq!(terms("What is the penalty in § 7, 2024?"), ["penal", "7", "2024"]);
        assert!(terms("co to jest?").is_empty());
    }

    #[test]
    fn only_documents_that_do_not_fit_are_searched() {
        let file = |chars: usize| prepare("a.txt", "x".repeat(chars).as_bytes()).unwrap();
        let mut files = vec![file(500), file(900), file(900), file(1100)];
        mark_long(&mut files, 0, Some(1000));
        let long: Vec<bool> = files.iter().map(|f| f.excerpted).collect();
        assert_eq!(long, [false, false, true, true], "one over a third, all together over a half");
        let mut files = vec![file(200_001), file(150_000)];
        mark_long(&mut files, 0, None);
        assert!(files[0].excerpted && !files[1].excerpted);
    }

    const CONTEXT: Option<u32> = Some(12_000);

    fn long_attachment(db: &Db, session: &str, question: &str) {
        let m = db.add_message(session, "user", question, None, None, None, false).unwrap();
        let mut files = [prepare("umowa.txt", contract().as_bytes()).unwrap()];
        mark_long(&mut files, 0, CONTEXT);
        db.add_attachments(m.id, &files).unwrap();
        db.add_context(session, m.id, question, CONTEXT).unwrap();
    }

    #[test]
    fn a_long_attachment_gives_the_parts_that_fit_each_question() {
        let db = Db::in_memory().unwrap();
        let s = db.create_session("x").unwrap();
        long_attachment(&db, &s.id, "Jakie kary umowne grożą za opóźnienia?");
        let m = &db.messages_of(&s.id).unwrap()[0];
        let context = m.context.as_deref().unwrap();
        assert!(context.contains("0,5% wartości"), "other word endings match: {context}");
        assert!(context.contains("§ 0."), "the beginning says what it is");
        assert!(context.chars().count() < 5 * CHUNK_CHARS, "bounded by the context");
        assert_eq!(m.context_files[0].name, "umowa.txt");
        assert!(m.attachments[0].excerpted);

        // The next question gets its own parts of the same file.
        let question = "Co mówi postanowienie 77?";
        let next = db.add_message(&s.id, "user", question, None, None, None, false).unwrap();
        db.add_context(&s.id, next.id, question, CONTEXT).unwrap();
        let msgs = db.messages_of(&s.id).unwrap();
        assert!(msgs[1].context.as_deref().unwrap().contains("§ 77."));
        assert!(db.search_documents(&s.id, "kara").unwrap().contains("0,5%"));
        assert_eq!(db.search_documents(&s.id, "hipopotam").unwrap(), tr!("knowledge.nothing"));
    }

    #[test]
    fn documents_of_the_same_name_stay_apart_and_a_later_change_is_noticed() {
        let db = Db::in_memory().unwrap();
        let s = db.create_session("x").unwrap().id;
        let root = tempfile::tempdir().unwrap();
        for name in ["Alpha", "Beta"] {
            let dir = root.path().join(name);
            std::fs::create_dir(&dir).unwrap();
            std::fs::write(dir.join("README.md"), format!("Kod produktu: {name}")).unwrap();
        }
        let id = db.save_knowledge_base("", "test").unwrap();
        db.add_knowledge_sources(&id, &[root.path().display().to_string()]).unwrap();
        db.refresh_knowledge(&id, |_, _| {}).unwrap();
        db.set_session_knowledge(&s, std::slice::from_ref(&id)).unwrap();
        let q = db.add_message(&s, "user", "Kod produktu", None, None, None, false).unwrap();
        db.add_context(&s, q.id, "Kod produktu", None).unwrap();
        let m = db.messages_of(&s).unwrap().pop().unwrap();
        assert_eq!(m.context_files.len(), 2, "{:?}", m.context_files);
        let paths: Vec<&str> = m.context_files.iter().filter_map(|f| f.path.as_deref()).collect();
        assert!(paths.iter().any(|p| p.contains("Alpha")) && paths.iter().any(|p| p.contains("Beta")), "{paths:?}");
        assert!(m.context_files.iter().all(|f| f.name == "README.md" && f.base.as_deref() == Some(id.as_str())));
        // The model can tell them apart too.
        let context = m.context.as_deref().unwrap();
        assert_eq!(context.matches("path=\"").count(), 2, "{context}");
        assert!(context.contains("Alpha") && context.contains("Beta"));
        let mut msgs = db.messages_of(&s).unwrap();
        db.mark_changed_sources(&mut msgs);
        assert!(msgs[0].context_files.iter().all(|f| !f.changed), "nothing changed yet");

        // One of them changes on disk and is read again: only that one is marked.
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(root.path().join("Beta").join("README.md"), "Kod produktu: Gamma, wersja 2").unwrap();
        db.refresh_knowledge(&id, |_, _| {}).unwrap();
        let mut msgs = db.messages_of(&s).unwrap();
        db.mark_changed_sources(&mut msgs);
        let changed: Vec<bool> = msgs[0].context_files.iter().map(|f| f.changed).collect();
        let beta = msgs[0].context_files.iter().position(|f| f.path.as_deref().unwrap().contains("Beta")).unwrap();
        assert_eq!(changed.iter().filter(|c| **c).count(), 1);
        assert!(changed[beta]);
        // What went with the question stays as it was, and the chat can show it.
        assert!(msgs[0].context.as_deref().unwrap().contains("Kod produktu: Beta"));
        let used = db.message_context(q.id).unwrap().unwrap();
        assert!(used.contains("Kod produktu: Beta") && !used.contains("Gamma"), "{used}");
        assert_eq!(db.message_context(-1).unwrap(), None);
    }

    #[test]
    fn a_base_says_when_it_was_checked_and_what_went_wrong() {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::write(tmp.path().join("a.md"), "Tekst o urlopach.").unwrap();
        let db = Db::in_memory().unwrap();
        let id = db.save_knowledge_base("", "Kadry").unwrap();
        db.add_knowledge_sources(&id, &[tmp.path().to_string_lossy().to_string()]).unwrap();
        let base = |db: &Db| db.knowledge_bases().unwrap().into_iter().find(|b| b.id == id).unwrap();
        assert_eq!((base(&db).checked_at, base(&db).refresh_error), (None, None), "never read yet");

        let before = crate::db::now_ms();
        db.refresh_knowledge(&id, |_, _| {}).unwrap();
        assert!(base(&db).checked_at.unwrap() >= before);

        db.record_refresh(&id, Err("dysk niedostępny".into()));
        let failed = base(&db);
        assert_eq!(failed.refresh_error.as_deref(), Some("dysk niedostępny"));
        assert!(failed.checked_at.is_some(), "the last good check stays");
        db.refresh_knowledge(&id, |_, _| {}).unwrap();
        assert_eq!(base(&db).refresh_error, None, "a good refresh clears it");
    }

    #[test]
    fn a_detached_folder_keeps_its_files_and_they_are_not_read_again_when_it_is_back() {
        let root = tempfile::TempDir::new().unwrap();
        let folder = root.path().join("dysk");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("urlopy.md"), "Pracownik ma 26 dni urlopu.").unwrap();
        let db = Db::in_memory().unwrap();
        let id = db.save_knowledge_base("", "Kadry").unwrap();
        db.add_knowledge_sources(&id, &[folder.to_string_lossy().to_string()]).unwrap();
        db.refresh_knowledge(&id, |_, _| {}).unwrap();
        let s = db.create_session("x").unwrap().id;
        db.set_session_knowledge(&s, std::slice::from_ref(&id)).unwrap();

        // Detached: the files stay searchable and the base names what it cannot reach now.
        let away = root.path().join("gdzie-indziej");
        std::fs::rename(&folder, &away).unwrap();
        db.refresh_knowledge(&id, |_, _| {}).unwrap();
        let base = db.knowledge_bases().unwrap().pop().unwrap();
        assert_eq!(base.docs, 1);
        assert_eq!(base.away, [folder.to_string_lossy().to_string()]);
        assert!(db.search_documents(&s, "urlopu").unwrap().contains("26 dni"));

        // Back unchanged: nothing is read again.
        std::fs::rename(&away, &folder).unwrap();
        let mut seen = Vec::new();
        db.refresh_knowledge(&id, |done, total| seen.push((done, total))).unwrap();
        assert_eq!(seen, [(0, 0)]);
        assert!(db.knowledge_bases().unwrap().pop().unwrap().away.is_empty());
    }

    #[test]
    fn one_refresh_of_a_base_at_a_time_and_the_next_one_waits() {
        tauri::async_runtime::block_on(async {
            let gate = std::sync::Arc::new(RefreshGate::default());
            assert!(!gate.busy("kb"));
            let first = gate.hold("kb").await;
            assert!(gate.busy("kb") && !gate.busy("inna"));
            let order = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let (g, o) = (gate.clone(), order.clone());
            let waiting = tauri::async_runtime::spawn(async move {
                let _second = g.hold("kb").await;
                o.lock().unwrap().push("second");
            });
            let _other = gate.hold("inna").await; // another base does not wait
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            order.lock().unwrap().push("first done");
            drop(first);
            waiting.await.unwrap();
            assert_eq!(*order.lock().unwrap(), ["first done", "second"]);
            assert!(!gate.busy("kb"));
        });
    }

    #[test]
    fn older_entries_without_a_source_read_as_before() {
        let old: Vec<ContextFile> = serde_json::from_str(r#"[{"name":"umowa.txt","parts":2}]"#).unwrap();
        assert_eq!(old, [ContextFile { name: "umowa.txt".into(), parts: 2, ..Default::default() }]);
        let json = serde_json::to_string(&old).unwrap();
        assert_eq!(json, r#"[{"name":"umowa.txt","parts":2}]"#, "nothing new is written for them");
    }

    #[test]
    fn a_question_without_matching_words_gets_parts_from_the_whole_document() {
        let db = Db::in_memory().unwrap();
        let s = db.create_session("x").unwrap();
        long_attachment(&db, &s.id, "Streść");
        let msgs = db.messages_of(&s.id).unwrap();
        let context = msgs[0].context.as_deref().unwrap();
        assert!(context.contains("§ 0.") && context.matches("<fragment ").count() == 3, "{context}");
        db.delete_session(&s.id).unwrap();
        let left: i64 = db.conn().query_row("SELECT COUNT(*) FROM chunks", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0, "the index goes with the conversation");
    }

    #[test]
    fn a_knowledge_base_reads_files_follows_changes_and_serves_the_chats_that_use_it() {
        let tmp = tempfile::TempDir::new().unwrap();
        let write = |name: &str, text: &str| std::fs::write(tmp.path().join(name), text).unwrap();
        write("urlopy.md", "Pracownik ma prawo do 26 dni urlopu wypoczynkowego.");
        write("foto.png", "nie tekst");
        std::fs::create_dir(tmp.path().join("node_modules")).unwrap();
        write("node_modules/x.md", "urlop w zależnościach");
        let db = Db::in_memory().unwrap();
        let id = db.save_knowledge_base("", " Kadry ").unwrap();
        assert!(db.save_knowledge_base("", "kadry").is_err(), "names are unique");
        db.add_knowledge_sources(&id, &[tmp.path().to_string_lossy().to_string()]).unwrap();
        let mut seen = Vec::new();
        db.refresh_knowledge(&id, |done, total| seen.push((done, total))).unwrap();
        assert_eq!(seen, [(0, 1), (1, 1)]);
        let base = &db.knowledge_bases().unwrap()[0];
        assert_eq!((base.name.as_str(), base.docs, base.problems.len()), ("Kadry", 1, 0));

        let s = db.create_session("x").unwrap();
        let ask = |q: &str| {
            let m = db.add_message(&s.id, "user", q, None, None, None, false).unwrap();
            db.add_context(&s.id, m.id, q, None).unwrap();
            db.messages_of(&s.id).unwrap().pop().unwrap()
        };
        assert_eq!(ask("Ile dni urlopu mi przysługuje?").context, None, "not chosen in this chat");
        db.set_session_knowledge(&s.id, std::slice::from_ref(&id)).unwrap();
        assert!(db.has_documents(&s.id));
        let m = ask("Ile dni urlopu mi przysługuje?");
        assert!(m.context.unwrap().contains("26 dni"));
        assert_eq!((m.context_files[0].name.as_str(), m.context_files[0].parts), ("urlopy.md", 1));
        assert_eq!(ask("Cześć!").context, None, "nothing about the subject");

        write("urlopy.md", "Teraz urlop to 30 dni w roku.");
        write("delegacje.md", "Dieta za dzień delegacji wynosi 45 zł.");
        db.refresh_knowledge(&id, |_, _| ()).unwrap();
        assert!(ask("Ile dni urlopu?").context.unwrap().contains("30 dni"));
        assert!(ask("Ile wynosi dieta w delegacjach?").context.unwrap().contains("45 zł"));
        std::fs::remove_file(tmp.path().join("delegacje.md")).unwrap();
        db.refresh_knowledge(&id, |_, _| ()).unwrap();
        assert_eq!(db.knowledge_bases().unwrap()[0].docs, 1);
        db.delete_knowledge_base(&id).unwrap();
        assert_eq!(ask("Ile dni urlopu?").context, None);
    }

    #[test]
    fn files_of_an_unplugged_drive_are_kept() {
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = tmp.path().join("dysk");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "treść").unwrap();
        let db = Db::in_memory().unwrap();
        let id = db.save_knowledge_base("", "x").unwrap();
        let source = dir.to_string_lossy().to_string();
        db.add_knowledge_sources(&id, std::slice::from_ref(&source)).unwrap();
        db.refresh_knowledge(&id, |_, _| ()).unwrap();
        std::fs::rename(&dir, tmp.path().join("odłączony")).unwrap();
        db.refresh_knowledge(&id, |_, _| ()).unwrap();
        assert_eq!(db.knowledge_bases().unwrap()[0].docs, 1);
        db.remove_knowledge_source(&id, &source).unwrap();
        db.refresh_knowledge(&id, |_, _| ()).unwrap();
        assert_eq!(db.knowledge_bases().unwrap()[0].docs, 0, "taken out by the user");
    }
}
