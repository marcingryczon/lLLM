//! Projects: a session pinned to a folder. The agent works there (reads without asking,
//! relative paths and shell commands start there) and the folder's instruction file
//! (`AGENTS.md` / `CLAUDE.md`) joins the system prompt. More folders can be added to the session:
//! functions take `dirs`, the project first; files of the others are written `<name>/path`.

use crate::sync::LockExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Instruction files looked for in the project folder, in this order.
pub const INSTRUCTION_FILES: [&str; 2] = ["AGENTS.md", "CLAUDE.md"];
/// Longest instruction text taken into the prompt.
pub const MAX_INSTRUCTION_CHARS: usize = 20_000;

/// Tools whose `path` argument may be relative to the project.
const PATH_TOOLS: [&str; 9] = [
    "read_file",
    "list_directory",
    "search_files",
    "write_file",
    "edit_file",
    "git_status",
    "git_diff",
    "git_log",
    "git_commit",
];

/// Most entries walked when listing a project's files (huge folders stay responsive).
const MAX_WALK: usize = 20_000;

/// How long the "@" list works from memory while the user types (a new "@" reads the folder again).
const INDEX_TTL: Duration = Duration::from_secs(15);

/// Files under `dir` as paths relative to it with `/`, skipping dependency/build folders, and how
/// many entries were read (at most `limit`; level by level, so the nearest files come first).
fn walk(dir: &Path, limit: usize) -> (Vec<String>, usize) {
    let mut files = Vec::new();
    let mut folders = std::collections::VecDeque::from([dir.to_path_buf()]);
    let mut read = 0;
    while let Some(folder) = folders.pop_front() {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for entry in entries.flatten() {
            if read == limit {
                return (files, read);
            }
            read += 1;
            let path = entry.path();
            // The type comes with the listing; only a link has to be followed.
            let is_dir = entry.file_type().is_ok_and(|t| t.is_dir() || (t.is_symlink() && path.is_dir()));
            if is_dir {
                if !crate::tools::SKIP_DIRS.contains(&entry.file_name().to_string_lossy().as_ref()) {
                    folders.push_back(path);
                }
            } else if let Ok(rel) = path.strip_prefix(dir) {
                files.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    (files, read)
}

/// Those containing `query` (case-insensitive; file-name matches first), at most `limit`.
fn matching(files: &[String], query: &str, limit: usize) -> Vec<String> {
    let q = query.trim().to_lowercase();
    let mut found: Vec<(bool, &String)> = files
        .iter()
        .filter_map(|rel| {
            let lower = rel.to_lowercase();
            let name = lower.rsplit('/').next().unwrap_or(&lower);
            lower.contains(&q).then(|| (!name.contains(&q), rel))
        })
        .collect();
    found.sort();
    found.into_iter().take(limit).map(|(_, rel)| rel.clone()).collect()
}

/// How each folder is called in relative paths: "" for the project (the first one), the folder's
/// name for the others (`name-2` when the name is taken).
fn labels(dirs: &[String]) -> Vec<(String, &Path)> {
    let mut out: Vec<(String, &Path)> = Vec::new();
    for (i, dir) in dirs.iter().map(Path::new).enumerate() {
        let name = dir.file_name().unwrap_or(dir.as_os_str()).to_string_lossy();
        let name = name.trim_end_matches(['/', '\\', ':']);
        let label = match i {
            0 => String::new(),
            _ => std::iter::once(name.to_string())
                .chain((2..).map(|n| format!("{name}-{n}")))
                .find(|l| !out.iter().any(|(taken, _)| taken == l))
                .unwrap_or_default(),
        };
        out.push((label, dir));
    }
    out
}

/// The folder a relative path belongs to and the rest of the path: an added folder when the path
/// starts with its name and the project itself has nothing called that.
fn locate<'a>(dirs: &'a [String], path: &str) -> Option<(&'a Path, PathBuf)> {
    let main = Path::new(dirs.first()?);
    let mut parts = Path::new(path).components().filter(|c| !matches!(c, std::path::Component::CurDir));
    let first = parts.next().map(|c| c.as_os_str().to_string_lossy().to_string()).unwrap_or_default();
    if !first.is_empty() && !main.join(&first).exists() {
        if let Some((_, dir)) = labels(dirs).into_iter().skip(1).find(|(label, _)| *label == first) {
            return Some((dir, parts.collect()));
        }
    }
    Some((main, PathBuf::from(path)))
}

/// Folders, when they were read and their files.
type Listing = (Vec<String>, Instant, Vec<String>);

/// Files of the folders last used in the "@" list (`AppState.project_files`).
#[derive(Default)]
pub struct FileIndex(Mutex<Option<Listing>>);

impl FileIndex {
    /// Files of the session's folders for the "@" list. They are read when the list opens (an empty
    /// query), for other folders and after [`INDEX_TTL`].
    pub fn search(&self, dirs: &[String], query: &str, limit: usize, now: Instant) -> Vec<String> {
        let mut known = self.0.lock_ok();
        let fresh = |(of, at, _): &Listing| of == dirs && now.duration_since(*at) < INDEX_TTL;
        if query.trim().is_empty() || !known.as_ref().is_some_and(fresh) {
            let files = labels(dirs).into_iter().flat_map(|(label, dir)| {
                let files = walk(dir, MAX_WALK).0.into_iter();
                files.map(move |f| if label.is_empty() { f } else { format!("{label}/{f}") })
            });
            *known = Some((dirs.to_vec(), now, files.collect()));
        }
        known.as_ref().map(|(_, _, files)| matching(files, query, limit)).unwrap_or_default()
    }
}

/// `@path` words of a message (trailing punctuation dropped).
pub fn mentions(text: &str) -> Vec<String> {
    text.split_whitespace()
        .filter_map(|w| w.strip_prefix('@'))
        .map(|w| w.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '"', '\'']).to_string())
        .filter(|w| !w.is_empty())
        .collect()
}

/// The mentioned files that exist inside the session's folders: (path as written, full path).
/// Anything resolving outside its folder (`..`, absolute paths, links) is ignored.
pub fn mentioned_files(dirs: &[String], text: &str) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    for m in mentions(text) {
        let Some((dir, rest)) = locate(dirs, &m) else { break };
        let Ok(root) = dir.canonicalize() else { continue };
        let Ok(full) = root.join(rest).canonicalize() else { continue };
        if full.starts_with(&root) && full.is_file() && !out.iter().any(|(r, _)| *r == m) {
            out.push((m, full));
        }
    }
    out
}

/// The first instruction file found in `dir`: (file name, text — cut to the limit).
pub fn instructions(dir: &Path) -> Option<(String, String)> {
    INSTRUCTION_FILES.iter().find_map(|name| {
        let text = std::fs::read_to_string(dir.join(name)).ok()?;
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        let cut: String = text.chars().take(MAX_INSTRUCTION_CHARS).collect();
        Some((name.to_string(), cut))
    })
}

/// What the model is told about the project (appended to the user's system prompt).
pub fn project_prompt(dir: &Path) -> String {
    let mut out = tr!("project.prompt", dir = dir.display());
    if let Some((name, text)) = instructions(dir) {
        out.push_str(&format!("\n\n{}\n{text}", tr!("project.instructions", name)));
    }
    out
}

/// The user's system prompt followed by the project's part and the added folders.
pub fn system_prompt(user_prompt: &str, dirs: &[String]) -> String {
    let Some(dir) = dirs.first() else {
        return user_prompt.to_string();
    };
    let mut project = project_prompt(Path::new(dir));
    let added: Vec<String> =
        labels(dirs).iter().skip(1).map(|(label, dir)| format!("- {label}: {}", dir.display())).collect();
    if !added.is_empty() {
        project.push_str(&format!("\n\n{}\n{}", tr!("project.folders"), added.join("\n")));
    }
    if user_prompt.trim().is_empty() {
        project
    } else {
        format!("{}\n\n{project}", user_prompt.trim())
    }
}

/// Tool arguments as they run in the session's folders: a relative `path` (or `cwd`) becomes
/// absolute and a shell command without `cwd` starts in the project folder.
pub fn resolve_args(name: &str, args: &serde_json::Value, dirs: &[String]) -> serde_json::Value {
    let mut out = args.clone();
    let Some(main) = dirs.first() else { return out };
    let absolute = |p: &str| {
        let (dir, rest) = locate(dirs, p.trim())?;
        // `.` components would stay in the path shown to the user.
        let path = rest.components().filter(|c| !matches!(c, std::path::Component::CurDir));
        Some(serde_json::Value::String(path.fold(dir.to_path_buf(), |at, c| at.join(c)).display().to_string()))
    };
    let relative = |key: &str| args[key].as_str().filter(|p| !Path::new(p).is_absolute());
    if PATH_TOOLS.contains(&name) {
        if let Some(path) = relative("path").and_then(absolute) {
            out["path"] = path;
        }
    }
    if matches!(name, "run_command" | "start_process") {
        if args["cwd"].as_str().is_none_or(|c| c.trim().is_empty()) {
            out["cwd"] = serde_json::Value::String(main.clone());
        } else if let Some(cwd) = relative("cwd").and_then(absolute) {
            out["cwd"] = cwd;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list_files(dir: &Path, query: &str, limit: usize) -> Vec<String> {
        FileIndex::default().search(&one(dir), query, limit, Instant::now())
    }

    fn one(dir: &Path) -> Vec<String> {
        vec![dir.display().to_string()]
    }
    use serde_json::json;
    use tempfile::TempDir;

    #[test]
    fn project_files_are_listed_relative_and_filtered_skipping_build_folders() {
        let tmp = TempDir::new().unwrap();
        let d = tmp.path();
        for f in
            ["src/agent.rs", "src/approval.rs", "README.md", "node_modules/x/agent.js", "target/agent.o", ".git/agent"]
        {
            std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
            std::fs::write(d.join(f), "x").unwrap();
        }
        assert_eq!(list_files(d, "AG", 10), ["src/agent.rs"]);
        let all = list_files(d, "", 10);
        assert_eq!(all, ["README.md", "src/agent.rs", "src/approval.rs"]);
        assert_eq!(list_files(d, "", 2).len(), 2, "capped");
        assert!(list_files(&d.join("nie-ma"), "", 10).is_empty());
    }

    #[test]
    fn a_huge_folder_is_read_only_up_to_the_limit_nearest_files_first() {
        let tmp = TempDir::new().unwrap();
        for d in 0..20 {
            let sub = tmp.path().join(format!("d{d}")).join("gleboko");
            std::fs::create_dir_all(&sub).unwrap();
            for f in 0..10 {
                std::fs::write(sub.join(format!("{f}.txt")), "x").unwrap();
            }
        }
        std::fs::write(tmp.path().join("blisko.txt"), "x").unwrap();
        let (files, read) = walk(tmp.path(), 60);
        assert!(read <= 60, "read {read} entries");
        assert!(files.contains(&"blisko.txt".to_string()));
        assert_eq!(walk(tmp.path(), MAX_WALK).0.len(), 201);
    }

    #[test]
    fn the_file_list_is_read_once_while_the_user_types() {
        let tmp = TempDir::new().unwrap();
        let d = tmp.path();
        std::fs::write(d.join("agent.rs"), "x").unwrap();
        let index = FileIndex::default();
        let now = std::time::Instant::now();
        assert_eq!(index.search(&one(d), "", 10, now), ["agent.rs"]);
        std::fs::write(d.join("agenda.md"), "x").unwrap();
        assert_eq!(index.search(&one(d), "age", 10, now), ["agent.rs"], "from memory");
        assert_eq!(index.search(&one(d), "age", 10, now + INDEX_TTL), ["agenda.md", "agent.rs"], "old list read again");
        std::fs::write(d.join("age.txt"), "x").unwrap();
        assert_eq!(index.search(&one(d), "", 10, now + INDEX_TTL).len(), 3, "a fresh \"@\" reads the folder");
        let other = TempDir::new().unwrap();
        assert!(index.search(&one(other.path()), "age", 10, now + INDEX_TTL).is_empty(), "another project");
    }

    #[test]
    fn mentions_are_at_words_and_only_files_inside_the_project_count() {
        assert_eq!(
            mentions("Sprawdź @src/agent.rs, potem @README.md. mail a@b.pl i samo @"),
            ["src/agent.rs", "README.md"]
        );
        let tmp = TempDir::new().unwrap();
        let d = tmp.path().join("repo");
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("src/agent.rs"), "fn main() {}").unwrap();
        std::fs::write(tmp.path().join("sekret.txt"), "x").unwrap();
        let found = mentioned_files(&one(&d), "@src/agent.rs @../sekret.txt @src @brak.rs @src/agent.rs");
        assert_eq!(found.len(), 1, "outside, folders, missing and duplicates are skipped: {found:?}");
        assert_eq!(found[0].0, "src/agent.rs");
    }

    #[test]
    fn agents_md_wins_over_claude_md_and_long_files_are_cut() {
        let dir = TempDir::new().unwrap();
        assert_eq!(instructions(dir.path()), None);
        std::fs::write(dir.path().join("CLAUDE.md"), "Używaj TDD.").unwrap();
        assert_eq!(instructions(dir.path()), Some(("CLAUDE.md".into(), "Używaj TDD.".into())));
        std::fs::write(dir.path().join("AGENTS.md"), "ą".repeat(MAX_INSTRUCTION_CHARS + 5)).unwrap();
        let (name, text) = instructions(dir.path()).unwrap();
        assert_eq!(name, "AGENTS.md");
        assert_eq!(text.chars().count(), MAX_INSTRUCTION_CHARS);
    }

    #[test]
    fn the_project_joins_the_users_system_prompt() {
        let dir = TempDir::new().unwrap();
        std::fs::write(dir.path().join("AGENTS.md"), "Kod po angielsku.").unwrap();
        let d = one(dir.path());
        let p = system_prompt("Bądź zwięzły.", &d);
        assert!(p.starts_with("Bądź zwięzły.\n\nPracujesz w projekcie w katalogu"), "{p}");
        assert!(p.ends_with("Instrukcje projektu (AGENTS.md):\nKod po angielsku."), "{p}");
        assert_eq!(system_prompt("Bądź zwięzły.", &[]), "Bądź zwięzły.");
        assert!(system_prompt("", &d).starts_with("Pracujesz w projekcie"));
    }

    #[test]
    fn relative_paths_and_commands_run_in_the_project() {
        let dir = if cfg!(windows) { "D:/Repo" } else { "/repo" };
        let dirs = [dir.to_string()];
        let r = resolve_args("read_file", &json!({"path": "src/main.rs"}), &dirs);
        assert_eq!(Path::new(r["path"].as_str().unwrap()), Path::new(dir).join("src/main.rs"));
        let abs = if cfg!(windows) { "C:/inne/a.txt" } else { "/inne/a.txt" };
        assert_eq!(resolve_args("read_file", &json!({"path": abs}), &dirs)["path"], abs);
        assert_eq!(
            resolve_args("list_directory", &json!({"path": "."}), &dirs)["path"],
            Path::new(dir).display().to_string()
        );
        assert_eq!(resolve_args("run_command", &json!({"command": "cargo test"}), &dirs)["cwd"], dir);
        // A drive letter makes a path absolute only on Windows.
        let elsewhere = if cfg!(windows) { "E:/b" } else { "/b" };
        assert_eq!(resolve_args("run_command", &json!({"command": "x", "cwd": elsewhere}), &dirs)["cwd"], elsewhere);
        assert_eq!(resolve_args("start_process", &json!({"command": "npm run dev"}), &dirs)["cwd"], dir);
        assert_eq!(resolve_args("get_local_time", &json!({}), &dirs), json!({}));
        for git in ["git_status", "git_diff", "git_log", "git_commit"] {
            assert_eq!(
                resolve_args(git, &json!({"path": "."}), &dirs)["path"],
                Path::new(dir).display().to_string(),
                "{git}"
            );
        }
        assert_eq!(resolve_args("read_file", &json!({"path": "a"}), &[]), json!({"path": "a"}));
    }

    /// `sklep` (main: src/app.ts), `api` (api/src/main.rs) and another folder named `api`.
    fn three_folders(tmp: &TempDir) -> Vec<String> {
        let files = ["sklep/src/app.ts", "api/src/main.rs", "stare/api/opis.md"];
        for f in files {
            let f = tmp.path().join(f);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, "x").unwrap();
        }
        ["sklep", "api", "stare/api"].map(|d| tmp.path().join(d).display().to_string()).to_vec()
    }

    #[test]
    fn files_of_added_folders_are_listed_and_attached_under_the_folders_name() {
        let tmp = TempDir::new().unwrap();
        let dirs = three_folders(&tmp);
        let index = FileIndex::default();
        assert_eq!(index.search(&dirs, "", 10, Instant::now()), ["api-2/opis.md", "api/src/main.rs", "src/app.ts"]);
        let found = mentioned_files(&dirs, "@src/app.ts @api/src/main.rs @api-2/opis.md @api/../../stare/api/opis.md");
        let names: Vec<&str> = found.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["src/app.ts", "api/src/main.rs", "api-2/opis.md"]);
        assert!(found[2].1.ends_with("stare/api/opis.md"), "{:?}", found[2].1);
    }

    #[test]
    fn paths_of_added_folders_reach_them_unless_the_project_has_that_folder() {
        let tmp = TempDir::new().unwrap();
        let dirs = three_folders(&tmp);
        let path = |p: &str| {
            std::path::PathBuf::from(resolve_args("write_file", &json!({"path": p}), &dirs)["path"].as_str().unwrap())
        };
        assert_eq!(path("api/nowy.rs"), Path::new(&dirs[1]).join("nowy.rs"));
        assert_eq!(path("./api"), Path::new(&dirs[1]));
        assert_eq!(path("src/api/x.ts"), Path::new(&dirs[0]).join("src/api/x.ts"));
        let cwd = resolve_args("run_command", &json!({"command": "cargo test", "cwd": "api"}), &dirs);
        assert_eq!(Path::new(cwd["cwd"].as_str().unwrap()), Path::new(&dirs[1]));
        std::fs::create_dir(Path::new(&dirs[0]).join("api")).unwrap();
        assert_eq!(path("api/nowy.rs"), Path::new(&dirs[0]).join("api/nowy.rs"), "the project's own folder wins");
    }

    #[test]
    fn the_prompt_lists_the_added_folders() {
        let tmp = TempDir::new().unwrap();
        let dirs = three_folders(&tmp);
        assert!(!system_prompt("", &dirs[..1]).contains("Dodatkowe foldery"));
        let p = system_prompt("", &dirs);
        assert!(p.contains(&format!("- api: {}\n- api-2: {}", dirs[1], dirs[2])), "{p}");
    }
}
