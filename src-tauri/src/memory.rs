//! Memory shared by all conversations: one Markdown file per entry (`# Title` + text) in the
//! `memory` folder next to the config. The model adds entries with the `remember` tool when the
//! user asks it to; the "Pamięć" view lists, edits and deletes them; every request gets them in
//! the system prompt (`system_note`).

use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use ts_rs::TS;

use crate::client::ToolSpec;

/// One remembered note.
#[derive(Debug, Clone, Serialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MemoryEntry {
    /// File name without `.md` (a slug of the title).
    pub id: String,
    pub title: String,
    pub content: String,
    /// Last change, ms since the epoch.
    #[ts(type = "number")]
    pub updated_ms: u64,
}

/// How much memory goes into the system prompt (characters); the newest entries win.
pub const PROMPT_LIMIT: usize = 6000;
const MAX_TITLE: usize = 80;
const MAX_CONTENT: usize = 4000;

/// File name for a title: ASCII lowercase, Polish letters without diacritics, `-` between words.
pub fn slug(title: &str) -> String {
    let mut out = String::new();
    for c in title.trim().to_lowercase().chars() {
        let c = match c {
            'ą' => 'a',
            'ć' => 'c',
            'ę' => 'e',
            'ł' => 'l',
            'ń' => 'n',
            'ó' => 'o',
            'ś' => 's',
            'ź' | 'ż' => 'z',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let s: String = out.trim_end_matches('-').chars().take(60).collect();
    let s = s.trim_end_matches('-').to_string();
    if s.is_empty() {
        "wpis".into()
    } else {
        s
    }
}

/// Only ids made by `slug` are accepted (no path tricks).
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn render(title: &str, content: &str) -> String {
    format!("# {}\n\n{}\n", title.trim(), content.trim())
}

/// A file's title (first `# ` line, else the id) and text.
fn parse(id: &str, text: &str) -> (String, String) {
    let text = text.replace("\r\n", "\n");
    match text.strip_prefix("# ") {
        Some(rest) => {
            let (title, body) = rest.split_once('\n').unwrap_or((rest, ""));
            (title.trim().to_string(), body.trim().to_string())
        }
        None => (id.to_string(), text.trim().to_string()),
    }
}

fn check(title: &str, content: &str) -> Result<(), String> {
    if title.trim().is_empty() {
        return Err(tr!("memory.no-title"));
    }
    if content.trim().is_empty() {
        return Err(tr!("memory.empty"));
    }
    if title.trim().chars().count() > MAX_TITLE {
        return Err(tr!("memory.title-too-long", max = MAX_TITLE));
    }
    if content.trim().chars().count() > MAX_CONTENT {
        return Err(tr!("memory.too-long", max = MAX_CONTENT));
    }
    Ok(())
}

/// The memory folder.
#[derive(Debug, Clone)]
pub struct MemoryStore {
    dir: PathBuf,
}

impl MemoryStore {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path(&self, id: &str) -> Result<PathBuf, String> {
        if valid_id(id) {
            Ok(self.dir.join(format!("{id}.md")))
        } else {
            Err(tr!("memory.invalid-id", id))
        }
    }

    fn read(&self, id: &str) -> Option<MemoryEntry> {
        let path = self.path(id).ok()?;
        let text = std::fs::read_to_string(&path).ok()?;
        let updated_ms = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_millis() as u64);
        let (title, content) = parse(id, &text);
        Some(MemoryEntry { id: id.into(), title, content, updated_ms })
    }

    /// All entries, newest first (a missing folder = no memory).
    pub fn list(&self) -> Vec<MemoryEntry> {
        let Ok(rd) = std::fs::read_dir(&self.dir) else { return Vec::new() };
        let mut out: Vec<MemoryEntry> = rd
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                self.read(name.strip_suffix(".md")?)
            })
            .collect();
        out.sort_by(|a, b| b.updated_ms.cmp(&a.updated_ms).then_with(|| a.title.cmp(&b.title)));
        out
    }

    fn write(&self, id: &str, title: &str, content: &str) -> Result<MemoryEntry, String> {
        check(title, content)?;
        std::fs::create_dir_all(&self.dir).map_err(|e| tr!("memory.no-folder", e))?;
        std::fs::write(self.path(id)?, render(title, content)).map_err(|e| tr!("memory.not-saved", e))?;
        self.read(id).ok_or_else(|| tr!("memory.not-read"))
    }

    /// The model's `remember`: the same title replaces that entry, a new one adds a file.
    pub fn remember(&self, title: &str, content: &str) -> Result<MemoryEntry, String> {
        self.write(&slug(title), title, content)
    }

    /// A new entry from the "Pamięć" view (never overwrites: `-2`, `-3`… for a taken name).
    pub fn create(&self, title: &str, content: &str) -> Result<MemoryEntry, String> {
        check(title, content)?;
        let base = slug(title);
        let id = (1..)
            .map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") })
            .find(|id| !self.dir.join(format!("{id}.md")).exists())
            .unwrap_or(base);
        self.write(&id, title, content)
    }

    /// Edits an entry in place (the file name stays even when the title changes).
    pub fn update(&self, id: &str, title: &str, content: &str) -> Result<MemoryEntry, String> {
        if !self.path(id)?.exists() {
            return Err(tr!("memory.gone"));
        }
        self.write(id, title, content)
    }

    pub fn delete(&self, id: &str) -> Result<(), String> {
        match std::fs::remove_file(self.path(id)?) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(tr!("memory.not-deleted", e)),
        }
    }
}

/// The memory part of the system prompt (empty when nothing is remembered). Newest entries
/// first; what does not fit in `limit` characters is only counted.
pub fn system_note(entries: &[MemoryEntry], limit: usize) -> String {
    if entries.is_empty() {
        return String::new();
    }
    let mut body = String::new();
    let mut left_out = 0;
    for e in entries {
        let block = format!("\n\n### {}\n{}", e.title, e.content);
        if left_out == 0 && body.chars().count() + block.chars().count() <= limit {
            body.push_str(&block);
        } else {
            left_out += 1;
        }
    }
    let mut note = format!("{}{body}", tr!("memory.system-note"));
    if left_out > 0 {
        note.push_str(&format!("\n\n({})", tr!("memory.left-out", count = left_out)));
    }
    note
}

/// Saves a note (auto-approved: the user sees and edits memory in its view).
pub const REMEMBER_TOOL: &str = "remember";
/// Reads memory — every note, also the ones that did not fit in the prompt (auto-approved).
pub const RECALL_TOOL: &str = "recall";
/// Deletes a note (asks: it cannot be undone).
pub const FORGET_TOOL: &str = "forget";
/// Most characters `recall` returns.
const RECALL_LIMIT: usize = 20_000;

pub fn is_memory_tool(name: &str) -> bool {
    matches!(name, REMEMBER_TOOL | RECALL_TOOL | FORGET_TOOL)
}

fn spec(name: &str, description: String, parameters: Value) -> ToolSpec {
    ToolSpec {
        r#type: "function".into(),
        function: crate::client::ToolFunctionSpec { name: name.into(), description: Some(description), parameters },
    }
}

pub fn tool_specs() -> Vec<ToolSpec> {
    vec![
        spec(
            REMEMBER_TOOL,
            tr!("memory.tool-description"),
            json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": tr!("memory.arg-title") },
                    "content": { "type": "string", "description": tr!("memory.arg-content") }
                },
                "required": ["title", "content"]
            }),
        ),
        spec(
            RECALL_TOOL,
            tr!("memory.recall-description"),
            json!({
                "type": "object",
                "properties": { "query": { "type": "string", "description": tr!("memory.arg-query") } }
            }),
        ),
        spec(
            FORGET_TOOL,
            tr!("memory.forget-description"),
            json!({
                "type": "object",
                "properties": { "title": { "type": "string", "description": tr!("memory.arg-forget-title") } },
                "required": ["title"]
            }),
        ),
    ]
}

/// The entry a title names: its slug (file name) or the same title, case ignored.
fn find_entry(store: &MemoryStore, title: &str) -> Option<MemoryEntry> {
    let wanted = title.trim();
    let id = slug(wanted);
    store.list().into_iter().find(|e| e.id == id || e.title.trim().to_lowercase() == wanted.to_lowercase())
}

/// Runs a memory tool (the result goes back to the model).
pub fn execute(store: &MemoryStore, name: &str, args: &Value) -> Result<String, String> {
    match name {
        RECALL_TOOL => Ok(recall(store, args["query"].as_str().unwrap_or_default())),
        FORGET_TOOL => {
            let title = args["title"].as_str().unwrap_or_default();
            let entry = find_entry(store, title).ok_or_else(|| tr!("memory.not-found", title))?;
            store.delete(&entry.id)?;
            Ok(tr!("memory.forgotten", title = entry.title))
        }
        _ => {
            let title = args["title"].as_str().unwrap_or_default();
            let content = args["content"].as_str().unwrap_or_default();
            let e = store.remember(title, content)?;
            Ok(tr!("memory.saved", title = e.title))
        }
    }
}

/// Whole notes, newest first: all of them, or those whose title or text contains `query`
/// (case and Polish diacritics ignored).
fn recall(store: &MemoryStore, query: &str) -> String {
    let query = query.trim();
    let entries: Vec<MemoryEntry> = store
        .list()
        .into_iter()
        .filter(|e| {
            query.is_empty()
                || crate::search::find(&e.title, query).is_some()
                || crate::search::find(&e.content, query).is_some()
        })
        .collect();
    if entries.is_empty() {
        return if query.is_empty() { tr!("memory.recall-empty") } else { tr!("memory.recall-none", query) };
    }
    let mut out = tr!("memory.recall-found", count = entries.len());
    for e in &entries {
        let block = format!("\n\n### {}\n{}", e.title, e.content);
        if out.chars().count() + block.chars().count() > RECALL_LIMIT {
            out.push_str(&format!("\n\n({})", tr!("memory.recall-cut")));
            break;
        }
        out.push_str(&block);
    }
    out
}

/// Why `forget` asks (the approval card).
pub fn approval_reason(args: &Value) -> String {
    tr!("memory.ask-forget", title = args["title"].as_str().unwrap_or("?"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, MemoryStore) {
        let dir = tempfile::tempdir().unwrap();
        let s = MemoryStore::new(dir.path().join("memory"));
        (dir, s)
    }

    #[test]
    fn the_model_recalls_every_note_or_matching_ones_and_forgets_one_by_title() {
        let (_d, s) = store();
        assert!(recall(&s, "").contains("pusta"), "{}", recall(&s, ""));
        s.remember("Preferencje kodu", "- Rust, testy najpierw").unwrap();
        s.remember("Kot", "Ma na imię Filemon").unwrap();
        let all = execute(&s, RECALL_TOOL, &json!({})).unwrap();
        assert!(all.contains("### Kot") && all.contains("- Rust, testy najpierw"), "{all}");
        let cat = execute(&s, RECALL_TOOL, &json!({"query": "FILEMON"})).unwrap();
        assert!(cat.contains("### Kot") && !cat.contains("Preferencje"), "{cat}");
        let pl = execute(&s, RECALL_TOOL, &json!({"query": "preferencje"})).unwrap();
        assert!(pl.contains("Preferencje kodu"), "{pl}");
        assert!(execute(&s, RECALL_TOOL, &json!({"query": "pies"})).unwrap().contains("pies"));

        let gone = execute(&s, FORGET_TOOL, &json!({"title": "kot"})).unwrap();
        assert!(gone.contains("Kot"), "{gone}");
        assert_eq!(s.list().len(), 1);
        assert!(execute(&s, FORGET_TOOL, &json!({"title": "Kot"})).is_err(), "nothing left to forget");
        assert!(approval_reason(&json!({"title": "Kot"})).contains("Kot"));
        let names: Vec<String> = tool_specs().into_iter().map(|t| t.function.name).collect();
        assert_eq!(names, [REMEMBER_TOOL, RECALL_TOOL, FORGET_TOOL]);
    }

    #[test]
    fn titles_become_safe_file_names() {
        assert_eq!(slug("Preferencje kodu"), "preferencje-kodu");
        assert_eq!(slug("  Żółta łódź — ŚĆ!  "), "zolta-lodz-sc");
        assert_eq!(slug("../../Windows"), "windows");
        assert_eq!(slug("!!!"), "wpis");
        assert!(slug(&"a".repeat(200)).len() <= 60);
    }

    #[test]
    fn the_model_remembers_and_the_same_title_replaces_the_entry() {
        let (_d, s) = store();
        assert!(s.list().is_empty(), "no folder yet = no memory");
        s.remember("Preferencje kodu", "- Rust, testy najpierw").unwrap();
        s.remember("Projekt", "lLLM Desktop").unwrap();
        s.remember("Preferencje kodu", "- Rust, TDD\n- Prettier 100").unwrap();
        let all = s.list();
        assert_eq!(all.len(), 2);
        let code = all.iter().find(|e| e.id == "preferencje-kodu").unwrap();
        assert_eq!(code.title, "Preferencje kodu");
        assert_eq!(code.content, "- Rust, TDD\n- Prettier 100");
        let file = std::fs::read_to_string(s.dir().join("preferencje-kodu.md")).unwrap();
        assert_eq!(file, "# Preferencje kodu\n\n- Rust, TDD\n- Prettier 100\n", "plain Markdown on disk");
    }

    #[test]
    fn the_view_creates_edits_and_deletes_entries() {
        let (_d, s) = store();
        let a = s.create("Notatka", "pierwsza").unwrap();
        let b = s.create("Notatka", "druga").unwrap();
        assert_eq!((a.id.as_str(), b.id.as_str()), ("notatka", "notatka-2"), "create never overwrites");
        let edited = s.update("notatka", "Nowy tytuł", "zmieniona").unwrap();
        assert_eq!(
            (edited.id.as_str(), edited.title.as_str(), edited.content.as_str()),
            ("notatka", "Nowy tytuł", "zmieniona")
        );
        s.delete("notatka").unwrap();
        s.delete("notatka").unwrap();
        assert_eq!(s.list().iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["notatka-2"]);
        assert!(s.update("notatka", "x", "y").is_err(), "a deleted entry cannot be edited");
    }

    #[test]
    fn bad_ids_and_empty_entries_are_refused() {
        let (_d, s) = store();
        for bad in ["../config", "a/b", "C:\\x", "", "Duże"] {
            assert!(s.update(bad, "t", "c").is_err(), "{bad}");
            assert!(s.delete(bad).is_err(), "{bad}");
        }
        assert!(s.remember("", "treść").is_err());
        assert!(s.remember("Tytuł", "   ").is_err());
        assert!(s.remember("Tytuł", &"x".repeat(MAX_CONTENT + 1)).unwrap_err().contains("najwyżej"));
    }

    #[test]
    fn a_file_written_by_hand_still_shows_up() {
        let (_d, s) = store();
        std::fs::create_dir_all(s.dir()).unwrap();
        std::fs::write(s.dir().join("reczna.md"), "bez nagłówka\r\ndruga linia").unwrap();
        std::fs::write(s.dir().join("notatki.txt"), "nie .md").unwrap();
        let all = s.list();
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].title.as_str(), all[0].content.as_str()), ("reczna", "bez nagłówka\ndruga linia"));
    }

    #[test]
    fn memory_goes_into_the_system_prompt_newest_first_within_the_limit() {
        assert_eq!(system_note(&[], PROMPT_LIMIT), "");
        let e = |id: &str, content: &str, t: u64| MemoryEntry {
            id: id.into(),
            title: id.to_uppercase(),
            content: content.into(),
            updated_ms: t,
        };
        let entries = [e("nowy", "krótko", 3), e("stary", &"x".repeat(300), 1)];
        let note = system_note(&entries, PROMPT_LIMIT);
        assert!(note.starts_with("## Pamięć"), "{note}");
        assert!(note.contains("### NOWY\nkrótko") && note.contains("### STARY"), "{note}");
        let short = system_note(&entries, 100);
        assert!(short.contains("### NOWY") && !short.contains("### STARY"), "{short}");
        assert!(short.contains("+1 starszy wpis nie zmieścił się"), "{short}");
        let en = crate::i18n::with_language("en", || system_note(&entries, 100));
        assert!(en.starts_with("## Memory") && en.contains("+1 older entry did not fit"), "{en}");
    }

    #[test]
    fn remember_tool_saves_and_answers_the_model() {
        let (_d, s) = store();
        assert_eq!(tool_specs()[0].function.parameters["type"], "object");
        let out = execute(&s, REMEMBER_TOOL, &json!({"title": "Kot", "content": "Ma na imię Filemon"})).unwrap();
        assert!(out.contains("Kot"), "{out}");
        assert_eq!(s.list()[0].content, "Ma na imię Filemon");
        assert!(execute(&s, REMEMBER_TOOL, &json!({"title": "Kot"})).is_err());
    }

    #[test]
    fn memory_entries_use_camel_case() {
        let v =
            serde_json::to_value(MemoryEntry { id: "a".into(), title: "A".into(), content: "c".into(), updated_ms: 5 })
                .unwrap();
        assert_eq!(v["updatedMs"], 5);
    }
}
