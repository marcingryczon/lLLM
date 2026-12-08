//! Git tools for the agent: `git_status`, `git_diff`, `git_log` read a repository (allowed
//! without asking inside the allowed dirs / the project, like `read_file`), `git_commit` writes
//! and always asks. They run the user's `git` with prompts turned off and a capped output.

use crate::tools::{ToolError, ToolOutcome};
use std::path::{Path, PathBuf};

/// Names of the git tools; the reading ones first.
pub const READ_TOOLS: [&str; 3] = ["git_status", "git_diff", "git_log"];
pub const COMMIT_TOOL: &str = "git_commit";
/// Longest output handed to the model.
pub const MAX_OUTPUT_CHARS: usize = 20_000;
/// Most commits `git_log` lists.
pub const MAX_LOG: u64 = 50;

pub fn is_git_tool(name: &str) -> bool {
    READ_TOOLS.contains(&name) || name == COMMIT_TOOL
}

pub fn tool_specs() -> Vec<crate::client::ToolSpec> {
    let path = serde_json::json!({"type": "string", "description": "Repository folder (or any folder inside it)."});
    vec![
        spec(
            "git_status",
            "Show the branch and changed / untracked files of a git repository (git status --short --branch).",
            serde_json::json!({"type": "object", "properties": {"path": path}, "required": ["path"]}),
        ),
        spec(
            "git_diff",
            "Show uncommitted changes of a git repository as a unified diff. `staged`: only staged changes; `file`: one file (path relative to the repository).",
            serde_json::json!({"type": "object", "properties": {
                "path": path,
                "staged": {"type": "boolean"},
                "file": {"type": "string"}
            }, "required": ["path"]}),
        ),
        spec(
            "git_log",
            "List recent commits of a git repository, newest first (hash, date, author, subject).",
            serde_json::json!({"type": "object", "properties": {
                "path": path,
                "limit": {"type": "integer", "description": "How many commits (default 10, at most 50)."}
            }, "required": ["path"]}),
        ),
        spec(
            "git_commit",
            "Commit changes in a git repository. `all` (default true) stages every change first (git add -A). The user approves each commit.",
            serde_json::json!({"type": "object", "properties": {
                "path": path,
                "message": {"type": "string"},
                "all": {"type": "boolean"}
            }, "required": ["path", "message"]}),
        ),
    ]
}

fn spec(name: &str, description: &str, parameters: serde_json::Value) -> crate::client::ToolSpec {
    crate::client::ToolSpec {
        r#type: "function".into(),
        function: crate::client::ToolFunctionSpec {
            name: name.into(),
            description: Some(description.into()),
            parameters,
        },
    }
}

pub fn execute(name: &str, args: &serde_json::Value) -> Result<ToolOutcome, ToolError> {
    let dir = repo_dir(args)?;
    Ok(match name {
        "git_status" => run(&dir, &["status", "--short", "--branch"]),
        "git_diff" => {
            let mut a = vec!["diff", "--no-color", "--no-ext-diff"];
            if args["staged"].as_bool() == Some(true) {
                a.push("--staged");
            }
            let file = args["file"].as_str().filter(|f| !f.trim().is_empty());
            if let Some(f) = file {
                a.extend(["--", f]);
            }
            match run(&dir, &a) {
                o if o.ok && o.message.is_empty() => ToolOutcome::ok("Brak zmian."),
                o => o,
            }
        }
        "git_log" => {
            let n = args["limit"].as_u64().unwrap_or(10).clamp(1, MAX_LOG).to_string();
            run(&dir, &["log", "-n", &n, "--date=short", "--pretty=format:%h %ad %an  %s"])
        }
        "git_commit" => {
            let message = args["message"].as_str().map(str::trim).filter(|m| !m.is_empty());
            let Some(message) = message else {
                return Err(ToolError::BadArgs("git_commit needs a non-empty `message`".into()));
            };
            if args["all"].as_bool() != Some(false) {
                let added = run(&dir, &["add", "-A"]);
                if !added.ok {
                    return Ok(added);
                }
            }
            run(&dir, &["commit", "-m", message])
        }
        other => return Err(ToolError::Unknown(other.to_string())),
    })
}

/// The folder git runs in: `path` itself, or the folder of a file.
fn repo_dir(args: &serde_json::Value) -> Result<PathBuf, ToolError> {
    let raw = args["path"]
        .as_str()
        .filter(|p| !p.trim().is_empty())
        .ok_or_else(|| ToolError::BadArgs("missing `path`".into()))?;
    let p = Path::new(raw);
    Ok(if p.is_file() { p.parent().unwrap_or(p).to_path_buf() } else { p.to_path_buf() })
}

/// Runs `git -C dir …` without prompts or pagers; stdout on success, stdout + stderr on failure.
fn run(dir: &Path, args: &[&str]) -> ToolOutcome {
    if !dir.is_dir() {
        return ToolOutcome::err(format!("Folder nie istnieje: {}", dir.display()));
    }
    let mut cmd = std::process::Command::new("git");
    cmd.arg("-C").arg(dir).args(["-c", "core.quotepath=false", "--no-pager"]).args(args);
    cmd.env("GIT_TERMINAL_PROMPT", "0").env("GIT_OPTIONAL_LOCKS", "0").stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = match cmd.output() {
        Ok(o) => o,
        Err(e) => {
            return ToolOutcome::err(format!("Nie udało się uruchomić git (czy jest zainstalowany i na PATH?): {e}"))
        }
    };
    let stdout = cap(String::from_utf8_lossy(&out.stdout).trim_end());
    if out.status.success() {
        return ToolOutcome::ok(stdout);
    }
    let stderr = cap(String::from_utf8_lossy(&out.stderr).trim_end());
    ToolOutcome::err([stdout, stderr].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n"))
}

fn cap(s: &str) -> String {
    let cut: String = s.chars().take(MAX_OUTPUT_CHARS).collect();
    if cut.len() < s.len() {
        format!("{cut}\n… (obcięto)")
    } else {
        cut
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::TempDir;

    fn git_available() -> bool {
        std::process::Command::new("git").arg("--version").output().is_ok_and(|o| o.status.success())
    }

    fn repo() -> TempDir {
        let tmp = TempDir::new().unwrap();
        let d = tmp.path();
        for a in [
            &["init", "-q", "-b", "main"][..],
            &["config", "user.email", "t@example.com"],
            &["config", "user.name", "Test"],
        ] {
            assert!(run(d, a).ok);
        }
        tmp
    }

    #[test]
    fn status_diff_and_log_read_the_repository() {
        if !git_available() {
            return;
        }
        let tmp = repo();
        let d = tmp.path();
        let p = d.display().to_string();
        std::fs::write(d.join("a.txt"), "jeden\n").unwrap();
        let status = execute("git_status", &json!({"path": p})).unwrap();
        assert!(status.ok && status.message.contains("?? a.txt"), "{}", status.message);
        assert!(execute("git_commit", &json!({"path": p, "message": "Pierwszy"})).unwrap().ok);
        assert_eq!(execute("git_diff", &json!({"path": p})).unwrap().message, "Brak zmian.");
        std::fs::write(d.join("a.txt"), "jeden\ndwa żółw\n").unwrap();
        let diff =
            execute("git_diff", &json!({"path": d.join("a.txt").display().to_string(), "file": "a.txt"})).unwrap();
        assert!(diff.message.contains("+dwa żółw"), "a file path works too, non-ASCII is not quoted: {}", diff.message);
        assert_eq!(execute("git_diff", &json!({"path": p, "staged": true})).unwrap().message, "Brak zmian.");
        let log = execute("git_log", &json!({"path": p, "limit": 500})).unwrap();
        assert!(log.ok && log.message.ends_with("Test  Pierwszy"), "{}", log.message);
    }

    #[test]
    fn commit_stages_everything_and_needs_a_message() {
        if !git_available() {
            return;
        }
        let tmp = repo();
        let p = tmp.path().display().to_string();
        std::fs::write(tmp.path().join("b.txt"), "x").unwrap();
        assert!(matches!(execute("git_commit", &json!({"path": p, "message": "  "})), Err(ToolError::BadArgs(_))));
        let nothing = execute("git_commit", &json!({"path": p, "message": "Nic", "all": false})).unwrap();
        assert!(!nothing.ok, "nothing staged: {}", nothing.message);
        let done = execute("git_commit", &json!({"path": p, "message": "Dodaj b"})).unwrap();
        assert!(done.ok && done.message.contains("Dodaj b"), "{}", done.message);
        assert!(execute("git_status", &json!({"path": p})).unwrap().message.lines().count() == 1, "clean tree");
    }

    #[test]
    fn a_folder_that_is_not_a_repository_or_missing_is_an_error_for_the_model() {
        if !git_available() {
            return;
        }
        let tmp = TempDir::new().unwrap();
        let not_repo = execute("git_status", &json!({"path": tmp.path().display().to_string()})).unwrap();
        assert!(
            !not_repo.ok && not_repo.message.to_lowercase().contains("not a git repository"),
            "{}",
            not_repo.message
        );
        let missing = execute("git_log", &json!({"path": tmp.path().join("brak").display().to_string()})).unwrap();
        assert!(!missing.ok && missing.message.starts_with("Folder nie istnieje"));
        assert!(matches!(execute("git_log", &json!({})), Err(ToolError::BadArgs(_))));
    }
}
