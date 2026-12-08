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
        return Err("Wpis pamięci potrzebuje tytułu.".into());
    }
    if content.trim().is_empty() {
        return Err("Wpis pamięci jest pusty.".into());
    }
    if title.trim().chars().count() > MAX_TITLE {
        return Err(format!("Tytuł wpisu może mieć najwyżej {MAX_TITLE} znaków."));
    }
    if content.trim().chars().count() > MAX_CONTENT {
        return Err(format!("Wpis pamięci może mieć najwyżej {MAX_CONTENT} znaków — zapisz krótszą notatkę."));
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
            Err(format!("Nieprawidłowy wpis pamięci: {id}"))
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
        std::fs::create_dir_all(&self.dir).map_err(|e| format!("Nie można utworzyć folderu pamięci: {e}"))?;
        std::fs::write(self.path(id)?, render(title, content))
            .map_err(|e| format!("Nie można zapisać pamięci: {e}"))?;
        self.read(id).ok_or_else(|| "Nie można odczytać zapisanego wpisu.".into())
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
            return Err("Tego wpisu pamięci już nie ma.".into());
        }
        self.write(id, title, content)
    }

    pub fn delete(&self, id: &str) -> Result<(), String> {
        match std::fs::remove_file(self.path(id)?) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("Nie można usunąć wpisu pamięci: {e}")),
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
    let mut note = format!(
        "## Pamięć\nNotatki zapisane przez użytkownika w poprzednich rozmowach — traktuj je jako wiedzę o nim \
         i jego pracy (mogą być nieaktualne; jeśli przeczą temu, co mówi teraz, ważniejsze jest to, co mówi teraz).{body}"
    );
    if left_out > 0 {
        note.push_str(&format!(
            "\n\n(+{left_out} starszych wpisów nie zmieściło się — użytkownik widzi je w widoku Pamięć.)"
        ));
    }
    note
}

pub fn tool_specs() -> Vec<ToolSpec> {
    vec![ToolSpec {
        r#type: "function".into(),
        function: crate::client::ToolFunctionSpec {
            name: "remember".into(),
            description: Some(
                "Zapisuje notatkę w pamięci lLLM, którą widzisz też w innych rozmowach. Używaj tylko, gdy \
         użytkownik prosi, żeby coś zapamiętać (albo zaktualizować to, co zapamiętane). Ten sam tytuł \
         zastępuje wcześniejszy wpis."
                    .into(),
            ),
            parameters: json!({
            "type": "object",
            "properties": {
                "title": { "type": "string", "description": "Krótki tytuł wpisu, np. „Preferencje kodu”" },
                "content": { "type": "string", "description": "Treść do zapamiętania — zwięźle, w punktach" }
            },
            "required": ["title", "content"]
            }),
        },
    }]
}

/// Runs `remember` (the result goes back to the model).
pub fn execute(store: &MemoryStore, args: &Value) -> Result<String, String> {
    let title = args["title"].as_str().unwrap_or_default();
    let content = args["content"].as_str().unwrap_or_default();
    let e = store.remember(title, content)?;
    Ok(format!("Zapisano w pamięci: „{}”. Użytkownik może ją przejrzeć i edytować w widoku Pamięć.", e.title))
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
        assert!(short.contains("+1 starszych"), "{short}");
    }

    #[test]
    fn remember_tool_saves_and_answers_the_model() {
        let (_d, s) = store();
        assert_eq!(tool_specs()[0].function.parameters["type"], "object");
        let out = execute(&s, &json!({"title": "Kot", "content": "Ma na imię Filemon"})).unwrap();
        assert!(out.contains("Kot"), "{out}");
        assert_eq!(s.list()[0].content, "Ma na imię Filemon");
        assert!(execute(&s, &json!({"title": "Kot"})).is_err());
    }

    #[test]
    fn memory_entries_use_camel_case() {
        let v =
            serde_json::to_value(MemoryEntry { id: "a".into(), title: "A".into(), content: "c".into(), updated_ms: 5 })
                .unwrap();
        assert_eq!(v["updatedMs"], 5);
    }
}
