//! The project's check: a command the user picked (tests, linter, compiler) that runs by itself
//! when the agent finishes after changing files. A failure goes back to the model, which fixes it;
//! local models get most from that. The model can also call it earlier (`check_project`).

use crate::client::ToolSpec;
use crate::tools::ToolOutcome;
use serde::Serialize;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use ts_rs::TS;

pub const CHECK_TOOL: &str = "check_project";
/// The app checks by itself at most this many times in one reply.
pub const MAX_ROUNDS: u32 = 3;
/// Building and testing a whole project takes longer than an ordinary command.
const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// The check of one project, as the folders panel shows it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProjectCheck {
    pub command: String,
    pub enabled: bool,
    /// Commands that fit the files in the project folder.
    pub suggestions: Vec<String>,
}

/// The check in one agent reply.
#[derive(Clone)]
pub struct Check {
    command: String,
    dir: String,
    state: Arc<State>,
}

#[derive(Default)]
struct State {
    /// A file changed since the last check.
    changed: AtomicBool,
    /// Checks the app has asked for.
    rounds: AtomicU32,
}

impl Check {
    /// `None` when the project has no command.
    pub fn new(command: &str, dir: &str) -> Option<Self> {
        let command = command.trim();
        (!command.is_empty() && !dir.is_empty()).then(|| Self {
            command: command.to_string(),
            dir: dir.to_string(),
            state: Arc::default(),
        })
    }

    pub fn file_changed(&self) {
        self.state.changed.store(true, Ordering::Relaxed);
    }

    /// Arguments of the call the app makes when the model is done; `None` = nothing to check.
    pub fn closing(&self) -> Option<serde_json::Value> {
        if !self.state.changed.load(Ordering::Relaxed) || self.state.rounds.load(Ordering::Relaxed) >= MAX_ROUNDS {
            return None;
        }
        self.state.rounds.fetch_add(1, Ordering::Relaxed);
        Some(serde_json::json!({ "command": self.command }))
    }

    /// Runs the user's command (never one from the model's arguments).
    pub async fn run(&self, cancel: &crate::cancel::CancelToken) -> ToolOutcome {
        self.state.changed.store(false, Ordering::Relaxed);
        let args = serde_json::json!({ "command": self.command, "cwd": self.dir });
        let mut out =
            crate::tools::run_command(&args, TIMEOUT, cancel).await.unwrap_or_else(|e| ToolOutcome::err(e.to_string()));
        let note = if out.ok { tr!("check.passed") } else { tr!("check.failed") };
        out.message = format!("{note}\n{}", out.message);
        out
    }

    pub fn spec(&self) -> ToolSpec {
        ToolSpec {
            r#type: "function".into(),
            function: crate::client::ToolFunctionSpec {
                name: CHECK_TOOL.into(),
                description: Some(tr!("check.d-tool", command = self.command)),
                parameters: serde_json::json!({ "type": "object", "properties": {} }),
            },
        }
    }
}

/// Commands worth suggesting for the project in `dir`, the most complete first.
pub fn suggestions(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let has = |name: &str| dir.join(name).is_file();
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_default();
    if let Ok(package) = serde_json::from_str::<serde_json::Value>(read("package.json").trim_start_matches('\u{feff}'))
    {
        let run = match () {
            _ if has("pnpm-lock.yaml") => "pnpm run",
            _ if has("yarn.lock") => "yarn run",
            _ if has("bun.lock") || has("bun.lockb") => "bun run",
            _ => "npm run",
        };
        for script in ["check", "typecheck", "lint", "test", "build"] {
            if package["scripts"][script].is_string() {
                found.push(format!("{run} {script}"));
            }
        }
    }
    if has("Cargo.toml") {
        found.extend(["cargo check".to_string(), "cargo test".to_string()]);
    }
    if has("go.mod") {
        found.push("go test ./...".into());
    }
    if has("pytest.ini") || has("conftest.py") || read("pyproject.toml").contains("pytest") {
        found.push("pytest".into());
    }
    if read("pyproject.toml").contains("[tool.ruff") || has("ruff.toml") {
        found.push("ruff check".into());
    }
    let solution = std::fs::read_dir(dir).into_iter().flatten().flatten().any(|e| {
        let name = e.file_name().to_string_lossy().to_lowercase();
        [".sln", ".slnx", ".csproj"].iter().any(|x| name.ends_with(x))
    });
    if solution {
        found.extend(["dotnet build".to_string(), "dotnet test".to_string()]);
    }
    if has("pom.xml") {
        found.push("mvn -q test".into());
    }
    let makefile = read("Makefile");
    for target in ["check", "test"] {
        if makefile.lines().any(|l| l.starts_with(&format!("{target}:"))) {
            found.push(format!("make {target}"));
        }
    }
    found.truncate(6);
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cancel::CancelToken;

    #[test]
    fn commands_are_suggested_from_the_files_in_the_project() {
        let tmp = tempfile::TempDir::new().unwrap();
        let write = |name: &str, text: &str| std::fs::write(tmp.path().join(name), text).unwrap();
        assert!(suggestions(tmp.path()).is_empty());
        write("package.json", r#"{"scripts":{"test":"vitest","lint":"eslint .","start":"vite"}}"#);
        assert_eq!(suggestions(tmp.path()), ["npm run lint", "npm run test"]);
        write("pnpm-lock.yaml", "");
        write("Cargo.toml", "[package]");
        assert_eq!(suggestions(tmp.path()), ["pnpm run lint", "pnpm run test", "cargo check", "cargo test"]);
    }

    #[test]
    fn the_app_checks_only_after_a_change_and_a_few_times_at_most() {
        assert!(Check::new("  ", "D:/x").is_none());
        let check = Check::new("npm test", "D:/x").unwrap();
        assert_eq!(check.closing(), None, "nothing changed");
        for _ in 0..MAX_ROUNDS {
            check.file_changed();
            assert_eq!(check.closing().unwrap()["command"], "npm test");
        }
        check.file_changed();
        assert_eq!(check.closing(), None, "enough rounds");
    }

    #[tokio::test]
    async fn the_result_says_whether_the_check_passed_and_shows_the_output() {
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = tmp.path().to_string_lossy().to_string();
        let good = Check::new("echo dobrze", &dir).unwrap();
        good.file_changed();
        let out = good.run(&CancelToken::new()).await;
        assert!(out.ok && out.message.starts_with(&tr!("check.passed")) && out.message.contains("dobrze"));
        assert_eq!(good.closing(), None, "checked since the last change");

        let bad = Check::new("echo blad w linii 3 && exit 1", &dir).unwrap();
        let out = bad.run(&CancelToken::new()).await;
        assert!(!out.ok && out.message.starts_with(&tr!("check.failed")), "{}", out.message);
        assert!(out.message.contains("blad w linii 3"));
    }
}
