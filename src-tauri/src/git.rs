//! Git tools for the agent: `git_status`, `git_diff`, `git_log` read a repository (allowed
//! without asking inside the allowed dirs / the project, like `read_file`), `git_commit` writes
//! and always asks. [`branches`] and [`switch`] serve the branch chip of the composer (the user, not
//! the agent). They run the user's `git` with prompts turned off and a capped output.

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
    let path = serde_json::json!({"type": "string", "description": tr!("git.a-path")});
    vec![
        spec(
            "git_status",
            &tr!("git.d-status"),
            serde_json::json!({"type": "object", "properties": {"path": path}, "required": ["path"]}),
        ),
        spec(
            "git_diff",
            &tr!("git.d-diff"),
            serde_json::json!({"type": "object", "properties": {
                "path": path,
                "staged": {"type": "boolean"},
                "file": {"type": "string"}
            }, "required": ["path"]}),
        ),
        spec(
            "git_log",
            &tr!("git.d-log"),
            serde_json::json!({"type": "object", "properties": {
                "path": path,
                "limit": {"type": "integer", "description": tr!("git.a-limit")}
            }, "required": ["path"]}),
        ),
        spec(
            "git_commit",
            &tr!("git.d-commit"),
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
                o if o.ok && o.message.is_empty() => ToolOutcome::ok(tr!("git.no-changes")),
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
        return ToolOutcome::err(tr!("git.no-folder", path = dir.display()));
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
        Err(e) => return ToolOutcome::err(tr!("git.not-started", e)),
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
        format!("{cut}\n… ({})", tr!("tools.cut"))
    } else {
        cut
    }
}

/// The branch of the project folder and those it can be switched to (chip next to the folder).
#[derive(Debug, Clone, PartialEq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GitBranches {
    /// Branch name, or the short commit hash when `detached`.
    pub current: String,
    pub detached: bool,
    /// Local branches, the last used first.
    pub local: Vec<String>,
    /// Branches known only from a remote (switching to one creates the local branch).
    pub remote: Vec<String>,
    /// The folder is a separate copy (worktree): the path of the main one.
    pub copy_of: Option<String>,
}

/// Most branches of each kind listed.
const MAX_BRANCHES: &str = "--count=200";

/// `None` when the folder is in no git repository (or git is missing).
pub fn branches(dir: &Path) -> Option<GitBranches> {
    let line = |args: &[&str]| Some(run(dir, args)).filter(|o| o.ok && !o.message.is_empty()).map(|o| o.message);
    let branch = line(&["symbolic-ref", "--short", "-q", "HEAD"]);
    let detached = branch.is_none();
    let current = branch.or_else(|| line(&["rev-parse", "--short", "HEAD"]))?;
    let list = |format: &str, refs: &str| -> Vec<String> {
        let args = ["for-each-ref", "--sort=-committerdate", MAX_BRANCHES, format, refs];
        line(&args).map(|m| m.lines().map(str::to_string).collect()).unwrap_or_default()
    };
    let local = list("--format=%(refname:lstrip=2)", "refs/heads");
    let mut remote: Vec<String> = Vec::new();
    for name in list("--format=%(refname:lstrip=3)", "refs/remotes") {
        if name != "HEAD" && !local.contains(&name) && !remote.contains(&name) {
            remote.push(name);
        }
    }
    let copy_of = main_folder(dir).map(|p| p.to_string_lossy().to_string());
    Some(GitBranches { current, detached, local, remote, copy_of })
}

/// Switches the folder to a listed branch. Git refuses when uncommitted changes would be lost;
/// its message is the error.
pub fn switch(dir: &Path, branch: &str) -> Result<GitBranches, String> {
    let known = branches(dir).ok_or_else(|| tr!("git.no-repo", path = dir.display()))?;
    if !known.local.iter().chain(&known.remote).any(|b| b == branch) {
        return Err(tr!("git.no-branch", branch));
    }
    let out = run(dir, &["switch", "--quiet", branch]);
    if !out.ok {
        return Err(tr!("git.not-switched", e = out.message));
    }
    branches(dir).ok_or_else(|| tr!("git.no-repo", path = dir.display()))
}

/// Trimmed output of a git command that worked and said something.
fn line(dir: &Path, args: &[&str]) -> Option<String> {
    Some(run(dir, args)).filter(|o| o.ok && !o.message.is_empty()).map(|o| o.message)
}

/// The same folder in the main working tree when `dir` is in a linked one (`git worktree`).
fn main_folder(dir: &Path) -> Option<PathBuf> {
    let list = line(dir, &["worktree", "list", "--porcelain"])?;
    let main = PathBuf::from(list.lines().next()?.strip_prefix("worktree ")?);
    let own = line(dir, &["rev-parse", "--show-toplevel"])?;
    (Path::new(&own) != main).then(|| inside(&main, dir))
}

/// The folder in the working tree `top` that stands where `dir` stands in its own.
fn inside(top: &Path, dir: &Path) -> PathBuf {
    let prefix = line(dir, &["rev-parse", "--show-prefix"]).unwrap_or_default();
    // Components joined one by one: Windows paths shown to the user keep their backslashes.
    let mut out: PathBuf = top.components().collect();
    out.extend(prefix.split('/').filter(|p| !p.is_empty()));
    out
}

/// A separate copy of the repository for one chat: a worktree on a new branch `name`, next to the
/// project (`<repo>-worktrees/<repo>-<name>`). Returns the project's folder in the copy.
pub fn add_copy(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    let list = line(dir, &["worktree", "list", "--porcelain"]);
    let top = list.as_deref().and_then(|l| l.lines().next()?.strip_prefix("worktree "));
    let top = PathBuf::from(top.ok_or_else(|| tr!("git.no-repo", path = dir.display()))?);
    if !run(dir, &["check-ref-format", "--branch", name]).ok || name.starts_with('-') {
        return Err(tr!("git.bad-branch-name", name));
    }
    let repo = top.file_name().unwrap_or_default().to_string_lossy().to_string();
    let folder = format!("{repo}-{}", name.replace(|c: char| !c.is_alphanumeric() && !"._-".contains(c), "-"));
    let path: PathBuf =
        top.parent().unwrap_or(&top).components().collect::<PathBuf>().join(format!("{repo}-worktrees")).join(folder);
    let out = run(dir, &["worktree", "add", "-b", name, &path.to_string_lossy()]);
    if !out.ok {
        return Err(tr!("git.no-copy", e = out.message));
    }
    Ok(inside(&path, dir))
}

/// Merges the copy's branch into the branch of the main folder; returns that branch. Only
/// committed work, and a conflict leaves the main folder as it was.
pub fn merge_copy(dir: &Path) -> Result<String, String> {
    let main = main_folder(dir).ok_or_else(|| tr!("git.not-a-copy"))?;
    let branch = line(dir, &["symbolic-ref", "--short", "-q", "HEAD"]).ok_or_else(|| tr!("git.copy-detached"))?;
    if line(dir, &["status", "--porcelain"]).is_some() {
        return Err(tr!("git.copy-uncommitted"));
    }
    if run(&main, &["rev-parse", "-q", "--verify", "MERGE_HEAD"]).ok {
        return Err(tr!("git.merge-in-progress"));
    }
    let out = run(&main, &["merge", "--no-edit", &branch]);
    if !out.ok {
        if run(&main, &["rev-parse", "-q", "--verify", "MERGE_HEAD"]).ok {
            run(&main, &["merge", "--abort"]);
        }
        return Err(tr!("git.not-merged", e = out.message));
    }
    Ok(branches(&main).map(|b| b.current).unwrap_or_default())
}

/// Removes the copy (git refuses while it has uncommitted changes) and its branch when that one
/// is already merged; returns the main folder.
pub fn remove_copy(dir: &Path) -> Result<PathBuf, String> {
    let main = main_folder(dir).ok_or_else(|| tr!("git.not-a-copy"))?;
    let branch = line(dir, &["symbolic-ref", "--short", "-q", "HEAD"]);
    if line(dir, &["status", "--porcelain"]).is_some() {
        return Err(tr!("git.copy-uncommitted"));
    }
    let top = line(dir, &["rev-parse", "--show-toplevel"]).unwrap_or_default();
    let out = run(&main, &["worktree", "remove", &top]);
    if !out.ok {
        return Err(tr!("git.copy-not-removed", e = out.message));
    }
    if let Some(branch) = branch {
        run(&main, &["branch", "-d", &branch]);
    }
    Ok(main)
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
    fn a_copy_of_the_project_is_made_merged_and_removed() {
        if !git_available() {
            return;
        }
        // The copies stand next to the repository: the whole test lives in one temporary folder.
        let tmp = TempDir::new().unwrap();
        let top = tmp.path().canonicalize().unwrap();
        let top = PathBuf::from(top.to_string_lossy().trim_start_matches(r"\\?\").to_string()).join("sklep");
        let project = top.join("web");
        std::fs::create_dir_all(&project).unwrap();
        let git = |dir: &Path, args: &[&str]| assert!(run(dir, args).ok, "{args:?}: {}", run(dir, args).message);
        git(&top, &["init", "-q", "-b", "main"]);
        git(&top, &["config", "user.email", "t@example.com"]);
        git(&top, &["config", "user.name", "Test"]);
        std::fs::write(project.join("a.txt"), "jeden").unwrap();
        git(&top, &["add", "-A"]);
        git(&top, &["commit", "-qm", "start"]);
        assert_eq!(branches(&project).unwrap().copy_of, None);

        assert!(add_copy(&project, "zła nazwa..").is_err());
        let copy = add_copy(&project, "funkcja/koszyk").unwrap();
        assert!(copy.ends_with(Path::new("sklep-worktrees").join("sklep-funkcja-koszyk").join("web")), "{copy:?}");
        let b = branches(&copy).unwrap();
        assert_eq!((b.current.as_str(), b.copy_of.as_deref()), ("funkcja/koszyk", project.to_str()));
        assert!(add_copy(&project, "funkcja/koszyk").is_err(), "the branch exists");

        std::fs::write(copy.join("a.txt"), "dwa").unwrap();
        assert_eq!(std::fs::read_to_string(project.join("a.txt")).unwrap(), "jeden", "the project is untouched");
        assert_eq!(merge_copy(&copy), Err(tr!("git.copy-uncommitted")));
        assert_eq!(remove_copy(&copy), Err(tr!("git.copy-uncommitted")), "nothing is lost");
        git(&copy, &["commit", "-qam", "dwa"]);
        assert_eq!(merge_copy(&copy).unwrap(), "main");
        assert_eq!(std::fs::read_to_string(project.join("a.txt")).unwrap(), "dwa");

        // A conflict is reported and the main folder stays clean.
        std::fs::write(copy.join("a.txt"), "trzy").unwrap();
        git(&copy, &["commit", "-qam", "trzy"]);
        std::fs::write(project.join("a.txt"), "cztery").unwrap();
        git(&top, &["commit", "-qam", "cztery"]);
        assert!(merge_copy(&copy).is_err());
        assert_eq!(std::fs::read_to_string(project.join("a.txt")).unwrap(), "cztery");
        assert!(line(&project, &["status", "--porcelain"]).is_none());

        assert_eq!(remove_copy(&copy).unwrap(), project);
        assert!(!copy.exists());
        let left = branches(&project).unwrap().local;
        assert!(left.contains(&"funkcja/koszyk".to_string()), "unmerged work keeps its branch");
        assert!(merge_copy(&project).is_err(), "the main folder is no copy");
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

    #[test]
    fn branches_are_listed_newest_first_and_switched_without_losing_changes() {
        if !git_available() {
            return;
        }
        let tmp = repo();
        let d = tmp.path();
        assert_eq!(branches(&d.join("brak")), None);
        assert_eq!(branches(d).unwrap().current, "main", "a repository without commits");
        std::fs::write(d.join("a.txt"), "jeden").unwrap();
        for a in [&["add", "-A"][..], &["commit", "-qm", "1"], &["switch", "-qc", "funkcja/żółw"]] {
            assert!(run(d, a).ok);
        }
        std::fs::write(d.join("a.txt"), "dwa").unwrap();
        assert!(run(d, &["commit", "-qam", "2", "--date=2100-01-01T00:00:00"]).ok);
        for r in ["main", "zdalna", "HEAD"] {
            assert!(run(d, &["update-ref", &format!("refs/remotes/origin/{r}"), "main"]).ok);
        }
        let b = branches(d).unwrap();
        assert_eq!((b.current.as_str(), b.detached), ("funkcja/żółw", false));
        assert_eq!(b.remote, ["zdalna"], "only those without a local branch");
        let mut local = b.local.clone();
        local.sort();
        assert_eq!(local, ["funkcja/żółw", "main"]);

        std::fs::write(d.join("a.txt"), "niezapisane w git").unwrap();
        let refused = switch(d, "main").unwrap_err();
        assert!(refused.contains("a.txt"), "git says which file blocks it: {refused}");
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "niezapisane w git");
        assert!(run(d, &["restore", "a.txt"]).ok);
        assert_eq!(switch(d, "main").unwrap().current, "main");
        assert!(switch(d, "--detach").is_err(), "only a listed branch, never an option of git");
        assert!(run(d, &["switch", "-q", "--detach"]).ok);
        let b = branches(d).unwrap();
        assert!(b.detached && b.current.len() >= 7, "{b:?}");
    }

    #[test]
    fn a_folder_without_git_has_no_branches() {
        assert_eq!(branches(TempDir::new().unwrap().path()), None);
    }

    #[test]
    fn branches_serialize_for_the_ui() {
        let b = GitBranches {
            current: "main".into(),
            detached: false,
            local: vec!["main".into()],
            remote: vec![],
            copy_of: None,
        };
        let json = serde_json::to_value(b).unwrap();
        assert_eq!(
            json,
            json!({"current": "main", "detached": false, "local": ["main"], "remote": [], "copyOf": null})
        );
    }
}
