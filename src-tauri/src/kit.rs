//! The project's `.agents` folder: Markdown files in the layout other agents use (Claude Code, Codex).
//! Found on every request, so a new or edited file works at once; the user can switch each one off.
//!
//! - `rules/*.md` and `*.md` right in the folder: always in the system prompt,
//! - `skills/<name>/SKILL.md` or `skills/<name>.md`: the agent sees name + description and reads
//!   the file when the task fits,
//! - `commands/*.md` (or `prompts/*.md`): the "/" list in the composer,
//! - `agents/*.md`: roles for subtasks (`delegate_task`).

use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use ts_rs::TS;

pub const KIT_DIR: &str = ".agents";
/// Most files taken from one kit.
const MAX_ITEMS: usize = 200;
/// Larger files are not instructions.
const MAX_FILE_BYTES: u64 = 256 * 1024;
/// Longest text of all rules together taken into the prompt.
const MAX_RULES_CHARS: usize = 20_000;
const MAX_DESCRIPTION_CHARS: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum KitKind {
    Rule,
    Skill,
    Command,
    Agent,
}

/// One file of the project's `.agents` folder, as the composer's menu shows it.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct KitItem {
    pub kind: KitKind,
    pub name: String,
    pub description: String,
    /// Relative to the project, with `/` — also its id for switching it off.
    pub path: String,
    /// Without the front matter; only for commands (the composer inserts it).
    pub text: String,
    pub enabled: bool,
}

/// Every usable file of the kit, switched off when its path is in `off`.
pub fn items(project: &Path, off: &HashSet<String>) -> Vec<KitItem> {
    scan(project, off)
        .into_iter()
        .map(|mut i| {
            if i.kind != KitKind::Command {
                i.text.clear();
            }
            i
        })
        .collect()
}

/// The empty folders to put files in.
pub fn create(project: &Path) -> std::io::Result<()> {
    if project.join(KIT_DIR).is_dir() {
        return Ok(()); // the user's own layout stays as it is
    }
    for sub in ["rules", "skills", "commands", "agents"] {
        std::fs::create_dir_all(project.join(KIT_DIR).join(sub))?;
    }
    Ok(())
}

/// The kit's part of the system prompt ("" = nothing to add). Skills and roles need the agent's
/// tools; a subtask cannot delegate further.
pub fn system_note(project: &Path, off: &HashSet<String>, agent: bool, subtask: bool) -> String {
    let on: Vec<KitItem> = scan(project, off).into_iter().filter(|i| i.enabled).collect();
    let mut parts = Vec::new();
    let mut left = MAX_RULES_CHARS;
    for rule in on.iter().filter(|i| i.kind == KitKind::Rule && !i.text.is_empty()) {
        if left == 0 {
            break;
        }
        let text: String = rule.text.chars().take(left).collect();
        left -= text.chars().count();
        parts.push(format!("{}\n{text}", tr!("kit.rule", path = rule.path)));
    }
    let list = |kind: KitKind| {
        let lines: Vec<String> = on
            .iter()
            .filter(|i| i.kind == kind)
            .map(|i| format!("- {} ({}): {}", i.name, i.path, i.description))
            .collect();
        lines.join("\n")
    };
    let (skills, agents) = (list(KitKind::Skill), list(KitKind::Agent));
    if agent && !skills.is_empty() {
        parts.push(format!("{}\n{skills}", tr!("kit.skills")));
    }
    if agent && !subtask && !agents.is_empty() {
        parts.push(format!("{}\n{agents}", tr!("kit.agents")));
    }
    parts.join("\n\n")
}

fn scan(project: &Path, off: &HashSet<String>) -> Vec<KitItem> {
    let kit = project.join(KIT_DIR);
    let Ok(root) = kit.canonicalize() else { return Vec::new() };
    let mut files: Vec<(KitKind, PathBuf)> = Vec::new();
    let mut add = |kind, found: Vec<PathBuf>| files.extend(found.into_iter().map(|p| (kind, p)));
    add(KitKind::Rule, markdown_in(&kit));
    add(KitKind::Rule, markdown_in(&kit.join("rules")));
    add(KitKind::Skill, skills_in(&kit.join("skills")));
    add(KitKind::Command, markdown_in(&kit.join("commands")));
    add(KitKind::Command, markdown_in(&kit.join("prompts")));
    add(KitKind::Agent, markdown_in(&kit.join("agents")));
    files
        .into_iter()
        // A link must not pull files from outside the folder into the prompt.
        .filter(|(_, p)| p.canonicalize().is_ok_and(|full| full.starts_with(&root)))
        .filter_map(|(kind, p)| read_item(project, kind, &p, off))
        .take(MAX_ITEMS)
        .collect()
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> =
        std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    found.sort();
    found
}

/// `*.md` files right in `dir`, without a README (it describes the folder to people).
fn markdown_in(dir: &Path) -> Vec<PathBuf> {
    let is_md = |p: &PathBuf| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("md"));
    let is_readme = |p: &PathBuf| p.file_stem().is_some_and(|s| s.eq_ignore_ascii_case("readme"));
    entries(dir).into_iter().filter(|p| p.is_file() && is_md(p) && !is_readme(p)).collect()
}

fn skills_in(dir: &Path) -> Vec<PathBuf> {
    let mut found = markdown_in(dir);
    found.extend(entries(dir).into_iter().map(|p| p.join("SKILL.md")).filter(|p| p.is_file()));
    found.sort();
    found
}

fn read_item(project: &Path, kind: KitKind, file: &Path, off: &HashSet<String>) -> Option<KitItem> {
    if file.metadata().ok()?.len() > MAX_FILE_BYTES {
        return None;
    }
    let raw = String::from_utf8_lossy(&std::fs::read(file).ok()?).replace("\r\n", "\n");
    let (head, body) = split_front_matter(raw.trim_start_matches('\u{feff}'));
    let path = file.strip_prefix(project).ok()?.to_string_lossy().replace('\\', "/");
    let in_folder = file.file_name().is_some_and(|n| n.eq_ignore_ascii_case("SKILL.md"));
    let own = if in_folder { file.parent()?.file_name()? } else { file.file_stem()? };
    let own = own.to_string_lossy().to_string();
    // A command is called by its file name, like in other agents.
    let name = field(head, "name").filter(|_| kind != KitKind::Command).unwrap_or(own);
    let description = field(head, "description").unwrap_or_else(|| first_line(body));
    Some(KitItem {
        kind,
        name,
        description: description.chars().take(MAX_DESCRIPTION_CHARS).collect(),
        enabled: !off.contains(&path),
        path,
        text: body.trim().to_string(),
    })
}

/// (front matter between `---` lines, the rest); no front matter = ("", everything).
fn split_front_matter(text: &str) -> (&str, &str) {
    let Some(rest) = text.strip_prefix("---\n") else { return ("", text) };
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            return (&rest[..at], &rest[at + line.len()..]);
        }
        at += line.len();
    }
    ("", text)
}

/// A top-level text field of the front matter: plain, quoted, or continued in indented lines
/// (`>` and `|` blocks), joined into one line.
fn field(head: &str, key: &str) -> Option<String> {
    let mut lines = head.lines();
    let first = lines.find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))?.trim();
    let first = if first.starts_with(['>', '|']) { "" } else { first };
    let more = lines.take_while(|l| l.trim().is_empty() || l.starts_with([' ', '\t']));
    let words: Vec<&str> = std::iter::once(first).chain(more).flat_map(str::split_whitespace).collect();
    let text = words.join(" ");
    let quoted = ['"', '\''].into_iter().find_map(|q| text.strip_prefix(q)?.strip_suffix(q));
    Some(quoted.unwrap_or(&text).to_string()).filter(|t| !t.is_empty())
}

fn first_line(body: &str) -> String {
    let text = body.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#'));
    text.unwrap_or_default().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn put(dir: &Path, path: &str, text: &str) {
        let file = dir.join(KIT_DIR).join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn sample() -> TempDir {
        let tmp = TempDir::new().unwrap();
        let d = tmp.path();
        put(d, "styl.md", "Pisz po polsku.");
        put(d, "README.md", "Opis dla ludzi.");
        put(d, "rules/testy.md", "# Testy\n\nNajpierw test.");
        put(d, "skills/pdf/SKILL.md", "---\r\nname: pdf-forms\r\ndescription: \"Wypełnia PDF\"\r\n---\r\nTajna treść.");
        put(d, "skills/pdf/reference.md", "Plik pomocniczy.");
        put(d, "skills/sql.md", "Zapytania do bazy.");
        put(d, "commands/wydanie.md", "---\ndescription: Nowa wersja\n---\nWydaj $ARGUMENTS.");
        put(d, "agents/recenzent.md", "---\nname: recenzent\ndescription: Szuka błędów\n---\nJesteś recenzentem.");
        tmp
    }

    #[test]
    fn files_are_found_by_folder_with_names_and_descriptions() {
        let tmp = sample();
        let off = HashSet::from([".agents/skills/sql.md".to_string()]);
        let got = items(tmp.path(), &off);
        let short: Vec<_> =
            got.iter().map(|i| (i.kind, i.name.as_str(), i.description.as_str(), i.path.as_str(), i.enabled)).collect();
        assert_eq!(
            short,
            [
                (KitKind::Rule, "styl", "Pisz po polsku.", ".agents/styl.md", true),
                (KitKind::Rule, "testy", "Najpierw test.", ".agents/rules/testy.md", true),
                (KitKind::Skill, "pdf-forms", "Wypełnia PDF", ".agents/skills/pdf/SKILL.md", true),
                (KitKind::Skill, "sql", "Zapytania do bazy.", ".agents/skills/sql.md", false),
                (KitKind::Command, "wydanie", "Nowa wersja", ".agents/commands/wydanie.md", true),
                (KitKind::Agent, "recenzent", "Szuka błędów", ".agents/agents/recenzent.md", true),
            ]
        );
        assert_eq!(got[4].text, "Wydaj $ARGUMENTS.");
        assert_eq!(got[0].text, "", "only commands carry their text to the UI");
        assert!(items(&tmp.path().join("nie-ma"), &off).is_empty());
    }

    #[test]
    fn the_prompt_gets_rules_in_full_and_only_names_of_skills_and_roles() {
        let tmp = sample();
        let off = HashSet::from([".agents/skills/sql.md".to_string(), ".agents/styl.md".to_string()]);
        let p = system_note(tmp.path(), &off, true, false);
        assert!(p.contains("Najpierw test."), "{p}");
        assert!(p.contains("- pdf-forms (.agents/skills/pdf/SKILL.md): Wypełnia PDF"), "{p}");
        assert!(p.contains("- recenzent (.agents/agents/recenzent.md): Szuka błędów"), "{p}");
        for absent in ["Tajna treść", "sql", "Pisz po polsku", "Nowa wersja", "Jesteś recenzentem"] {
            assert!(!p.contains(absent), "{absent}: {p}");
        }
        assert!(!system_note(tmp.path(), &off, true, true).contains("recenzent"), "subtasks do not delegate");
        let plain = system_note(tmp.path(), &off, false, false);
        assert!(plain.contains("Najpierw test.") && !plain.contains("pdf-forms"), "no tools, no skills: {plain}");
        assert_eq!(system_note(&tmp.path().join("nie-ma"), &off, true, false), "");
    }

    #[test]
    fn long_rules_are_cut() {
        let tmp = TempDir::new().unwrap();
        put(tmp.path(), "a.md", &"ą".repeat(MAX_RULES_CHARS + 5));
        put(tmp.path(), "b.md", "druga");
        let p = system_note(tmp.path(), &HashSet::new(), false, false);
        assert_eq!(p.matches('ą').count(), MAX_RULES_CHARS);
        assert!(!p.contains("druga"));
    }

    #[test]
    fn front_matter_fields_in_the_usual_forms() {
        let head = "name: 'x: y'\ndescription: >-\n  pierwsza\n  druga\nlicense: MIT\nempty:\n";
        assert_eq!(field(head, "name").as_deref(), Some("x: y"));
        assert_eq!(field(head, "description").as_deref(), Some("pierwsza druga"));
        assert_eq!(field(head, "license").as_deref(), Some("MIT"));
        assert_eq!(field(head, "empty"), None);
        assert_eq!(split_front_matter("---\nbez końca"), ("", "---\nbez końca"));
    }

    #[test]
    fn create_makes_the_folders_and_keeps_existing_files() {
        let tmp = sample();
        create(tmp.path()).unwrap();
        assert_eq!(items(tmp.path(), &HashSet::new()).len(), 6);
        let empty = TempDir::new().unwrap();
        create(empty.path()).unwrap();
        assert!(empty.path().join(".agents/skills").is_dir());
    }

    #[test]
    fn items_cross_the_bridge_in_camel_case() {
        let tmp = sample();
        let json = serde_json::to_value(&items(tmp.path(), &HashSet::new())[0]).unwrap();
        assert_eq!(json["kind"], "rule");
        assert_eq!(json["enabled"], true);
    }
}
