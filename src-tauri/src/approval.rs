//! When may the agent run a tool without asking, and waiting for the user's answer.
//!
//! Policy: `get_local_time` always runs; `read_file` / `list_directory` run on
//! their own only for absolute paths inside the user's allowed directories;
//! everything else (other paths, other or unknown tools, future MCP tools)
//! waits for an explicit decision in the chat.

use crate::ipc::ToolDecision;
use crate::stream::ToolCall;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tokio::sync::oneshot;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Safe — run without asking.
    Auto,
    /// Ask the user; the text explains why (shown on the card).
    Ask(String),
}

/// Tools that read the disk and are trusted inside the allowed directories.
const PATH_TOOLS: [&str; 2] = ["read_file", "list_directory"];

pub fn decide(call: &ToolCall, allowed_dirs: &[String]) -> Decision {
    if call.name == "get_local_time" {
        return Decision::Auto;
    }
    if !PATH_TOOLS.contains(&call.name.as_str()) {
        return Decision::Ask(format!("Narzędzie „{}” zawsze wymaga Twojej zgody.", call.name));
    }
    let args: serde_json::Value = serde_json::from_str(&call.arguments).unwrap_or_default();
    let Some(raw) = args["path"].as_str().filter(|p| !p.trim().is_empty()) else {
        return Decision::Ask("Agent nie podał ścieżki — sprawdź argumenty.".into());
    };
    let path = Path::new(raw);
    if !path.is_absolute() {
        return Decision::Ask(format!("Ścieżka względna „{raw}” — nie wiadomo, którego katalogu dotyczy."));
    }
    if allowed_dirs.is_empty() {
        return Decision::Ask(
            "Nie ustawiono dozwolonych katalogów (Ustawienia → Agent), więc każda ścieżka wymaga zgody.".into(),
        );
    }
    let inside = resolve(path).is_some_and(|target| {
        allowed_dirs
            .iter()
            .filter_map(|d| std::fs::canonicalize(d).ok())
            .any(|dir| target.starts_with(&dir))
    });
    if inside {
        Decision::Auto
    } else {
        Decision::Ask(format!("Ścieżka spoza dozwolonych katalogów: {raw}"))
    }
}

/// Real location of `path` (symlinks and `..` resolved). A file that does not
/// exist yet is resolved through its parent directory.
fn resolve(path: &Path) -> Option<PathBuf> {
    if let Ok(p) = std::fs::canonicalize(path) {
        return Some(p);
    }
    let name = path.file_name()?;
    std::fs::canonicalize(path.parent()?).ok().map(|dir| dir.join(name))
}

/// Tool calls waiting for the user, and per-session "always allow" grants.
#[derive(Default)]
pub struct Approvals {
    pending: Mutex<HashMap<(String, String), oneshot::Sender<ToolDecision>>>,
    granted: Mutex<HashMap<String, HashSet<String>>>,
}

impl Approvals {
    /// Registers a call as waiting; the receiver gets the user's decision.
    pub fn wait_for(&self, session_id: &str, call_id: &str) -> oneshot::Receiver<ToolDecision> {
        let (tx, rx) = oneshot::channel();
        self.pending
            .lock()
            .unwrap()
            .insert((session_id.to_string(), call_id.to_string()), tx);
        rx
    }

    /// Delivers the decision. `false` when nothing was waiting (already answered or stopped).
    pub fn resolve(&self, session_id: &str, call_id: &str, decision: ToolDecision) -> bool {
        let key = (session_id.to_string(), call_id.to_string());
        match self.pending.lock().unwrap().remove(&key) {
            Some(tx) => tx.send(decision).is_ok(),
            None => false,
        }
    }

    /// Drops a waiting call (e.g. the run was stopped).
    pub fn forget(&self, session_id: &str, call_id: &str) {
        self.pending
            .lock()
            .unwrap()
            .remove(&(session_id.to_string(), call_id.to_string()));
    }

    pub fn grant(&self, session_id: &str, tool: &str) {
        self.granted
            .lock()
            .unwrap()
            .entry(session_id.to_string())
            .or_default()
            .insert(tool.to_string());
    }

    pub fn is_granted(&self, session_id: &str, tool: &str) -> bool {
        self.granted
            .lock()
            .unwrap()
            .get(session_id)
            .is_some_and(|tools| tools.contains(tool))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn call(name: &str, args: serde_json::Value) -> ToolCall {
        ToolCall { id: "c1".into(), name: name.into(), arguments: args.to_string() }
    }

    fn allowed(dir: &TempDir) -> Vec<String> {
        vec![dir.path().to_string_lossy().to_string()]
    }

    #[test]
    fn local_time_never_asks() {
        assert_eq!(decide(&call("get_local_time", serde_json::json!({})), &[]), Decision::Auto);
    }

    #[test]
    fn reading_inside_an_allowed_directory_runs_on_its_own() {
        let dir = TempDir::new().unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        fs::write(dir.path().join("sub").join("a.txt"), "x").unwrap();
        let file = dir.path().join("sub").join("a.txt");
        let missing = dir.path().join("jeszcze-nie-ma.txt");
        for (tool, path) in [("read_file", &file), ("list_directory", &dir.path().join("sub")), ("read_file", &missing)] {
            let d = decide(&call(tool, serde_json::json!({ "path": path })), &allowed(&dir));
            assert_eq!(d, Decision::Auto, "{tool} {}", path.display());
        }
    }

    #[test]
    fn paths_outside_relative_or_escaping_need_approval() {
        let dir = TempDir::new().unwrap();
        let other = TempDir::new().unwrap();
        fs::write(other.path().join("b.txt"), "x").unwrap();
        let escaping = dir.path().join("..").join(other.path().file_name().unwrap()).join("b.txt");
        for path in [
            other.path().join("b.txt").to_string_lossy().to_string(),
            escaping.to_string_lossy().to_string(),
            "notatki.txt".to_string(),
        ] {
            let d = decide(&call("read_file", serde_json::json!({ "path": path })), &allowed(&dir));
            assert!(matches!(d, Decision::Ask(_)), "{path} should ask");
        }
    }

    #[test]
    fn without_allowed_directories_every_path_asks() {
        let dir = TempDir::new().unwrap();
        let d = decide(&call("read_file", serde_json::json!({ "path": dir.path() })), &[]);
        let Decision::Ask(reason) = d else { panic!("expected ask") };
        assert!(reason.contains("dozwolon"), "{reason}");
    }

    #[test]
    fn unknown_tools_and_missing_paths_ask() {
        assert!(matches!(decide(&call("write_file", serde_json::json!({})), &[]), Decision::Ask(_)));
        assert!(matches!(decide(&call("mcp__fetch", serde_json::json!({})), &[]), Decision::Ask(_)));
        assert!(matches!(decide(&call("read_file", serde_json::json!({})), &[]), Decision::Ask(_)));
        let bad_json = ToolCall { id: "c".into(), name: "read_file".into(), arguments: "{nie".into() };
        assert!(matches!(decide(&bad_json, &[]), Decision::Ask(_)));
    }

    #[tokio::test]
    async fn a_decision_reaches_the_waiting_call_once() {
        let a = Approvals::default();
        let rx = a.wait_for("s1", "c1");
        assert!(a.resolve("s1", "c1", ToolDecision::Allow));
        assert_eq!(rx.await.unwrap(), ToolDecision::Allow);
        assert!(!a.resolve("s1", "c1", ToolDecision::Deny), "already answered");
        assert!(!a.resolve("s2", "c1", ToolDecision::Allow), "other session");
    }

    #[test]
    fn session_grants_are_per_session_and_tool() {
        let a = Approvals::default();
        a.grant("s1", "read_file");
        assert!(a.is_granted("s1", "read_file"));
        assert!(!a.is_granted("s1", "list_directory"));
        assert!(!a.is_granted("s2", "read_file"));
    }
}
