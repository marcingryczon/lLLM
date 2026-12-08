//! Projects: a session pinned to a folder. The agent works there (reads without asking,
//! relative paths and shell commands start there) and the folder's instruction file
//! (`AGENTS.md` / `CLAUDE.md`) joins the system prompt.

use std::path::Path;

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

/// Files of the project for the "@" list: paths relative to `dir` with `/`, containing `query`
/// (case-insensitive; file-name matches first), skipping dependency/build folders, at most `limit`.
pub fn list_files(dir: &Path, query: &str, limit: usize) -> Vec<String> {
    let q = query.trim().to_lowercase();
    let mut found: Vec<(bool, String)> = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    let mut walked = 0;
    while let Some(path) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&path) else { continue };
        for entry in rd.flatten() {
            walked += 1;
            if walked > MAX_WALK {
                break;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let p = entry.path();
            if p.is_dir() {
                if !crate::tools::SKIP_DIRS.contains(&name.as_str()) {
                    stack.push(p);
                }
                continue;
            }
            let Ok(rel) = p.strip_prefix(dir) else { continue };
            let rel = rel.to_string_lossy().replace('\\', "/");
            if q.is_empty() || rel.to_lowercase().contains(&q) {
                found.push((!name.to_lowercase().contains(&q), rel));
            }
        }
    }
    found.sort();
    found.into_iter().take(limit).map(|(_, rel)| rel).collect()
}

/// `@path` words of a message (trailing punctuation dropped).
pub fn mentions(text: &str) -> Vec<String> {
    text.split_whitespace()
        .filter_map(|w| w.strip_prefix('@'))
        .map(|w| w.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '"', '\'']).to_string())
        .filter(|w| !w.is_empty())
        .collect()
}

/// The mentioned files that exist inside the project folder: (path as written, full path).
/// Anything resolving outside the folder (`..`, absolute paths, links) is ignored.
pub fn mentioned_files(dir: &Path, text: &str) -> Vec<(String, std::path::PathBuf)> {
    let Ok(root) = dir.canonicalize() else { return Vec::new() };
    let mut out: Vec<(String, std::path::PathBuf)> = Vec::new();
    for m in mentions(text) {
        let Ok(full) = root.join(&m).canonicalize() else { continue };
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
    let mut out = format!(
        "Pracujesz w projekcie w katalogu {}. Ścieżki względne w narzędziach odnoszą się do tego katalogu, \
         polecenia powłoki domyślnie też się w nim uruchamiają.",
        dir.display()
    );
    if let Some((name, text)) = instructions(dir) {
        out.push_str(&format!("\n\nInstrukcje projektu ({name}):\n{text}"));
    }
    out
}

/// The user's system prompt followed by the project's part.
pub fn system_prompt(user_prompt: &str, project_dir: Option<&str>) -> String {
    let Some(dir) = project_dir.filter(|d| !d.trim().is_empty()) else {
        return user_prompt.to_string();
    };
    let project = project_prompt(Path::new(dir));
    if user_prompt.trim().is_empty() {
        project
    } else {
        format!("{}\n\n{project}", user_prompt.trim())
    }
}

/// Tool arguments as they run in the project: a relative `path` becomes absolute and a
/// shell command without `cwd` starts in the project folder.
pub fn resolve_args(name: &str, args: &serde_json::Value, project_dir: Option<&str>) -> serde_json::Value {
    let Some(dir) = project_dir.filter(|d| !d.trim().is_empty()) else {
        return args.clone();
    };
    let mut out = args.clone();
    if PATH_TOOLS.contains(&name) {
        if let Some(p) = args["path"].as_str().filter(|p| !Path::new(p).is_absolute()) {
            let joined =
                if p.trim().is_empty() || p == "." { Path::new(dir).to_path_buf() } else { Path::new(dir).join(p) };
            out["path"] = serde_json::Value::String(joined.display().to_string());
        }
    }
    if matches!(name, "run_command" | "start_process") && args["cwd"].as_str().is_none_or(|c| c.trim().is_empty()) {
        out["cwd"] = serde_json::Value::String(dir.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let found = mentioned_files(&d, "@src/agent.rs @../sekret.txt @src @brak.rs @src/agent.rs");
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
        let d = dir.path().to_string_lossy().to_string();
        let p = system_prompt("Bądź zwięzły.", Some(&d));
        assert!(p.starts_with("Bądź zwięzły.\n\nPracujesz w projekcie w katalogu"), "{p}");
        assert!(p.ends_with("Instrukcje projektu (AGENTS.md):\nKod po angielsku."), "{p}");
        assert_eq!(system_prompt("Bądź zwięzły.", None), "Bądź zwięzły.");
        assert!(system_prompt("", Some(&d)).starts_with("Pracujesz w projekcie"));
    }

    #[test]
    fn relative_paths_and_commands_run_in_the_project() {
        let dir = if cfg!(windows) { "D:/Repo" } else { "/repo" };
        let r = resolve_args("read_file", &json!({"path": "src/main.rs"}), Some(dir));
        assert_eq!(Path::new(r["path"].as_str().unwrap()), Path::new(dir).join("src/main.rs"));
        let abs = if cfg!(windows) { "C:/inne/a.txt" } else { "/inne/a.txt" };
        assert_eq!(resolve_args("read_file", &json!({"path": abs}), Some(dir))["path"], abs);
        assert_eq!(
            resolve_args("list_directory", &json!({"path": "."}), Some(dir))["path"],
            Path::new(dir).display().to_string()
        );
        assert_eq!(resolve_args("run_command", &json!({"command": "cargo test"}), Some(dir))["cwd"], dir);
        assert_eq!(resolve_args("run_command", &json!({"command": "x", "cwd": "E:/b"}), Some(dir))["cwd"], "E:/b");
        assert_eq!(resolve_args("start_process", &json!({"command": "npm run dev"}), Some(dir))["cwd"], dir);
        assert_eq!(resolve_args("get_local_time", &json!({}), Some(dir)), json!({}));
        for git in ["git_status", "git_diff", "git_log", "git_commit"] {
            assert_eq!(
                resolve_args(git, &json!({"path": "."}), Some(dir))["path"],
                Path::new(dir).display().to_string(),
                "{git}"
            );
        }
        assert_eq!(resolve_args("read_file", &json!({"path": "a"}), None), json!({"path": "a"}));
    }
}
