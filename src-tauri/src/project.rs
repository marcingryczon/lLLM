//! Projects: a session pinned to a folder. The agent works there (reads without asking,
//! relative paths and shell commands start there) and the folder's instruction file
//! (`AGENTS.md` / `CLAUDE.md`) joins the system prompt.

use std::path::Path;

/// Instruction files looked for in the project folder, in this order.
pub const INSTRUCTION_FILES: [&str; 2] = ["AGENTS.md", "CLAUDE.md"];
/// Longest instruction text taken into the prompt.
pub const MAX_INSTRUCTION_CHARS: usize = 20_000;

/// Tools whose `path` argument may be relative to the project.
const PATH_TOOLS: [&str; 5] = ["read_file", "list_directory", "search_files", "write_file", "edit_file"];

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
            let joined = if p.trim().is_empty() || p == "." { Path::new(dir).to_path_buf() } else { Path::new(dir).join(p) };
            out["path"] = serde_json::Value::String(joined.display().to_string());
        }
    }
    if name == "run_command" && args["cwd"].as_str().is_none_or(|c| c.trim().is_empty()) {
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
        assert_eq!(resolve_args("list_directory", &json!({"path": "."}), Some(dir))["path"], Path::new(dir).display().to_string());
        assert_eq!(resolve_args("run_command", &json!({"command": "cargo test"}), Some(dir))["cwd"], dir);
        assert_eq!(resolve_args("run_command", &json!({"command": "x", "cwd": "E:/b"}), Some(dir))["cwd"], "E:/b");
        assert_eq!(resolve_args("get_local_time", &json!({}), Some(dir)), json!({}));
        assert_eq!(resolve_args("read_file", &json!({"path": "a"}), None), json!({"path": "a"}));
    }
}
