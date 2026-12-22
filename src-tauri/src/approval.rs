//! When may the agent run a tool without asking, and waiting for the user's answer.
//!
//! Policy: `get_local_time` always runs; reading tools (`read_file`, `list_directory`,
//! `search_files`) run on their own only for absolute paths inside the user's allowed
//! directories; everything else (other paths, writing files, shell commands, MCP tools)
//! waits for an explicit decision in the chat.
//!
//! "Always in this session" is scoped ([`grant_scope`]): for file tools it covers the
//! folder of that call (and its subfolders), for commands the exact same command line,
//! for other tools the tool.

use crate::ipc::ToolDecision;
use crate::stream::ToolCall;
use crate::sync::LockExt;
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
    /// Refused by a saved rule; the text names it (the model reads it).
    Deny(String),
}

/// A saved permission (Ustawienia → Uprawnienia): applies in every session.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ToolRule {
    /// `"allow"` or `"deny"`.
    pub action: String,
    /// Tool name; `*` matches any part (e.g. `mcp__github__*`).
    pub tool: String,
    /// Matched against the command line (`run_command`), the path (file tools) or nothing (`*`).
    pub pattern: String,
}

/// Tools whose subject is a path (pattern `*` = one folder level, `**` = any depth).
const RULE_PATH_TOOLS: [&str; 9] = [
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

/// `*`/`**`/`?` wildcard match. Paths compare with `/` separators and ignore case (Windows);
/// there `*` stays within one folder. Commands and tool names: `*` matches anything.
pub fn glob_match(pattern: &str, text: &str, path_mode: bool) -> bool {
    let norm = |s: &str| if path_mode { s.replace('\\', "/") } else { s.to_string() };
    let (pattern, text) = (norm(pattern.trim()), norm(text.trim()));
    let mut re = String::from(if path_mode { "(?is)^" } else { "(?s)^" });
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' if chars.peek() == Some(&'*') => {
                chars.next();
                re.push_str(".*");
            }
            '*' => re.push_str(if path_mode { "[^/]*" } else { ".*" }),
            '?' => re.push('.'),
            c => re.push_str(&regex::escape(&c.to_string())),
        }
    }
    re.push('$');
    regex::Regex::new(&re).is_ok_and(|r| r.is_match(&text))
}

/// What a rule's pattern is compared with, and whether it is a path.
fn rule_subject(call: &ToolCall) -> (String, bool) {
    let args: serde_json::Value = serde_json::from_str(&call.arguments).unwrap_or_default();
    if is_command_tool(&call.name) {
        return (args["command"].as_str().unwrap_or_default().to_string(), false);
    }
    if RULE_PATH_TOOLS.contains(&call.name.as_str()) {
        let raw = args["path"].as_str().unwrap_or_default();
        let resolved = resolve(Path::new(raw)).unwrap_or_else(|| PathBuf::from(raw));
        return (resolved.display().to_string().trim_start_matches(r"\\?\").to_string(), true);
    }
    (String::new(), false)
}

/// `Some(Ok)` = a rule allows the call, `Some(Err(reason))` = a rule blocks it, `None` = no rule
/// applies. Blocking rules win.
pub fn rule_verdict(call: &ToolCall, rules: &[ToolRule]) -> Option<Result<(), String>> {
    let (subject, path_mode) = rule_subject(call);
    let applies = |r: &&ToolRule| {
        glob_match(&r.tool, &call.name, false)
            && (r.pattern.trim() == "*" || glob_match(&r.pattern, &subject, path_mode))
    };
    if let Some(r) = rules.iter().filter(|r| r.action == "deny").find(applies) {
        return Some(Err(tr!("approval.blocked", tool = r.tool, pattern = r.pattern)));
    }
    rules.iter().filter(|r| r.action == "allow").find(applies).map(|_| Ok(()))
}

/// Saved rules first, then the default policy ([`decide`]).
pub fn decide_with_rules(call: &ToolCall, allowed_dirs: &[String], rules: &[ToolRule]) -> Decision {
    match rule_verdict(call, rules) {
        // An "allow" rule never lets the agent drive other programs: those always ask.
        Some(Ok(())) if !crate::desktop::is_desktop_tool(&call.name) => Decision::Auto,
        Some(Err(reason)) => Decision::Deny(reason),
        _ => decide(call, allowed_dirs),
    }
}

/// Autonomous mode (risky, per session): whatever would ask runs at once; a "deny" rule still
/// blocks.
pub fn autonomous(decision: Decision, on: bool) -> Decision {
    match decision {
        Decision::Ask(_) if on => Decision::Auto,
        other => other,
    }
}

/// Whether "Zezwól zawsze" saves a rule for this call; for desktop tools it only grants the
/// program for this session ([`tool_grant`]).
pub fn saves_rule(call: &ToolCall) -> bool {
    !crate::desktop::is_desktop_tool(&call.name)
}

/// What "this tool in this session" grants: the tool name, but for desktop tools only the program
/// (as [`grant_scope`]) — never every program on the computer.
pub fn tool_grant(call: &ToolCall) -> String {
    if crate::desktop::is_desktop_tool(&call.name) {
        grant_scope(call)
    } else {
        call.name.clone()
    }
}

/// The rule "Zezwól zawsze" saves: the exact command, the file's folder with subfolders, or the tool.
pub fn rule_for(call: &ToolCall) -> ToolRule {
    let (subject, path_mode) = rule_subject(call);
    let pattern = if is_command_tool(&call.name) {
        subject.trim().to_string()
    } else if path_mode && !subject.is_empty() {
        let p = Path::new(&subject);
        let dir = if p.is_dir() { p.to_path_buf() } else { p.parent().map(Path::to_path_buf).unwrap_or_default() };
        format!("{}/**", dir.display().to_string().replace('\\', "/").trim_end_matches('/'))
    } else {
        "*".to_string()
    };
    ToolRule { action: "allow".into(), tool: call.name.clone(), pattern }
}

/// Tools whose subject is a command line (exact grants, command patterns in rules).
fn is_command_tool(name: &str) -> bool {
    name == "run_command" || name == crate::procs::START_TOOL
}

/// Tools that read the disk and are trusted inside the allowed directories (git reads too).
const PATH_TOOLS: [&str; 6] = ["read_file", "list_directory", "search_files", "git_status", "git_diff", "git_log"];
/// Tools that change files: always asked.
const WRITE_TOOLS: [&str; 2] = ["write_file", "edit_file"];

pub fn decide(call: &ToolCall, allowed_dirs: &[String]) -> Decision {
    // Web tools are only offered when the user turned internet access on; `remember` writes only
    // to the memory folder, which the user sees and edits in the "Pamięć" view.
    // Reading, listing or stopping a background process the user already let start is harmless.
    if matches!(
        call.name.as_str(),
        "get_local_time"
            | "web_search"
            | "fetch_url"
            | crate::memory::REMEMBER_TOOL
            | crate::memory::RECALL_TOOL
            | "update_plan"
            | crate::knowledge::SEARCH_TOOL // only documents the user gave this chat
            | crate::check::CHECK_TOOL // the user's own command, set for this project
            | crate::mcp_admin::LIST_TOOL
            | crate::mcp_demand::TOOL
    ) || (crate::procs::is_process_tool(&call.name) && call.name != crate::procs::START_TOOL)
    {
        return Decision::Auto;
    }
    let args: serde_json::Value = serde_json::from_str(&call.arguments).unwrap_or_default();
    // Deleting a memory note cannot be undone.
    if call.name == crate::memory::FORGET_TOOL {
        return Decision::Ask(crate::memory::approval_reason(&args));
    }
    // Computer control: every action asks, even a screenshot (the gate adds the program).
    if crate::desktop::is_desktop_tool(&call.name) {
        return Decision::Ask(crate::desktop::approval_reason(&call.name, &args));
    }
    // Adding a stdio server runs a program: the card shows what (the gate adds the trust note).
    if crate::mcp_admin::is_admin_tool(&call.name) {
        return Decision::Ask(crate::mcp_admin::approval_reason(&call.name, &args, &[]));
    }
    // A subtask only reads unless it may write; then the user sees the task first.
    if call.name == crate::delegate::TOOL {
        return match crate::delegate::parse(&args) {
            Ok(task) if task.write => Decision::Ask(tr!("approval.subtask-writes", task = task.task)),
            _ => Decision::Auto,
        };
    }
    if WRITE_TOOLS.contains(&call.name.as_str()) {
        return Decision::Ask(match args["path"].as_str() {
            Some(p) => tr!("approval.file-change", path = p),
            None => tr!("approval.no-path"),
        });
    }
    if call.name == crate::git::COMMIT_TOOL {
        let repo = args["path"].as_str().unwrap_or("?");
        return Decision::Ask(match args["message"].as_str().map(str::trim).filter(|m| !m.is_empty()) {
            Some(m) => tr!("approval.commit", repo, message = m),
            None => tr!("approval.commit-no-message", repo),
        });
    }
    if is_command_tool(&call.name) {
        let key = if call.name == "run_command" { "approval.shell-command" } else { "approval.background-process" };
        return Decision::Ask(match args["command"].as_str() {
            Some(c) => tr!(key, command = c),
            None => tr!("approval.no-command"),
        });
    }
    if !PATH_TOOLS.contains(&call.name.as_str()) {
        return Decision::Ask(tr!("approval.always-asks", name = call.name));
    }
    let Some(raw) = args["path"].as_str().filter(|p| !p.trim().is_empty()) else {
        return Decision::Ask(tr!("approval.no-path"));
    };
    let path = Path::new(raw);
    if !path.is_absolute() {
        return Decision::Ask(tr!("approval.relative-path", raw));
    }
    if allowed_dirs.is_empty() {
        return Decision::Ask(tr!("approval.no-allowed-dirs"));
    }
    let inside = resolve(path).is_some_and(|target| {
        allowed_dirs.iter().filter_map(|d| std::fs::canonicalize(d).ok()).any(|dir| target.starts_with(&dir))
    });
    if inside {
        Decision::Auto
    } else {
        Decision::Ask(tr!("approval.outside-allowed", raw))
    }
}

/// What "always in this session" allows after approving `call`.
pub fn grant_scope(call: &ToolCall) -> String {
    let args: serde_json::Value = serde_json::from_str(&call.arguments).unwrap_or_default();
    let name = call.name.as_str();
    if is_command_tool(name) {
        return format!("{name}@{}", args["command"].as_str().unwrap_or_default().trim());
    }
    // One program for every desktop action (`_app` from `DesktopTools::annotate`).
    if crate::desktop::is_desktop_tool(name) {
        return crate::desktop::grant_scope(name, &args);
    }
    // One exact change of the MCP servers, never "anything this tool does".
    if crate::mcp_admin::is_admin_tool(name) {
        return format!("{name}@{args}");
    }
    if PATH_TOOLS.contains(&name) || WRITE_TOOLS.contains(&name) || crate::git::is_git_tool(name) {
        if let Some(raw) = args["path"].as_str().filter(|p| !p.trim().is_empty()) {
            let path = resolve(Path::new(raw)).unwrap_or_else(|| PathBuf::from(raw));
            let dir = if path.is_dir() { path.clone() } else { path.parent().map(Path::to_path_buf).unwrap_or(path) };
            return format!("{name}@{}", dir.display());
        }
    }
    name.to_string()
}

/// Longest diff shown on an approval card.
pub const MAX_PREVIEW_LINES: usize = 200;

/// What `write_file` / `edit_file` would change, as a unified diff (2 lines of context),
/// computed against the file on disk. `None` for other tools or when nothing would change.
pub fn change_preview(call: &ToolCall) -> Option<String> {
    let args: serde_json::Value = serde_json::from_str(&call.arguments).ok()?;
    let path = Path::new(args["path"].as_str()?);
    let before = std::fs::read_to_string(path).unwrap_or_default();
    let after = match call.name.as_str() {
        "write_file" => args["content"].as_str()?.to_string(),
        "edit_file" => {
            let old = args["old_text"].as_str().filter(|o| !o.is_empty())?;
            if !before.contains(old) {
                return None;
            }
            before.replacen(old, args["new_text"].as_str()?, 1)
        }
        _ => return None,
    };
    if before == after {
        return None;
    }
    let diff = similar::TextDiff::from_lines(&before, &after);
    let text = diff.unified_diff().context_radius(2).to_string();
    let cut_note = format!("… ({})", tr!("approval.preview-cut"));
    let mut lines: Vec<&str> = text.lines().collect();
    if lines.len() > MAX_PREVIEW_LINES {
        lines.truncate(MAX_PREVIEW_LINES);
        lines.push(&cut_note);
    }
    Some(lines.join("\n"))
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
        self.pending.lock().unwrap().insert((session_id.to_string(), call_id.to_string()), tx);
        rx
    }

    /// Delivers the decision. `false` when nothing was waiting (already answered or stopped).
    pub fn resolve(&self, session_id: &str, call_id: &str, decision: ToolDecision) -> bool {
        let key = (session_id.to_string(), call_id.to_string());
        match self.pending.lock_ok().remove(&key) {
            Some(tx) => tx.send(decision).is_ok(),
            None => false,
        }
    }

    /// Drops a waiting call (e.g. the run was stopped).
    pub fn forget(&self, session_id: &str, call_id: &str) {
        self.pending.lock().unwrap().remove(&(session_id.to_string(), call_id.to_string()));
    }

    pub fn grant(&self, session_id: &str, tool: &str) {
        self.granted.lock().unwrap().entry(session_id.to_string()).or_default().insert(tool.to_string());
    }

    /// The session allows this call: same scope ([`grant_scope`]) or the whole tool was granted
    /// (for desktop tools only the program: [`tool_grant`]).
    pub fn allows(&self, session_id: &str, call: &ToolCall) -> bool {
        self.is_granted(session_id, &grant_scope(call)) || self.is_granted(session_id, &tool_grant(call))
    }

    /// `scope` from [`grant_scope`]; a folder grant also covers its subfolders.
    pub fn is_granted(&self, session_id: &str, scope: &str) -> bool {
        let granted = self.granted.lock_ok();
        let Some(scopes) = granted.get(session_id) else { return false };
        scopes.contains(scope)
            || scopes.iter().any(|g| match (g.split_once('@'), scope.split_once('@')) {
                (Some((gt, gp)), Some((st, sp)))
                    if gt == st
                        && !is_command_tool(gt)
                        && !crate::mcp_admin::is_admin_tool(gt)
                        && gt != crate::desktop::SCOPE_TOOL =>
                {
                    Path::new(sp).starts_with(Path::new(gp))
                }
                _ => false,
            })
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

    #[test]
    fn a_read_only_subtask_runs_at_once_and_one_that_may_write_asks_with_its_task() {
        use crate::delegate::TOOL;
        assert_eq!(decide(&call(TOOL, serde_json::json!({"task": "Przejrzyj testy"})), &[]), Decision::Auto);
        match decide(&call(TOOL, serde_json::json!({"task": "Popraw importy", "write": true})), &[]) {
            Decision::Ask(reason) => assert_eq!(reason, "Podzadanie ze zmianami plików: Popraw importy"),
            other => panic!("{other:?}"),
        }
        assert!(crate::readonly::allows(TOOL), "a read-only session may delegate (B stays read-only)");
    }

    #[test]
    fn web_tools_run_without_asking_but_rules_still_apply() {
        for name in ["web_search", "fetch_url"] {
            assert_eq!(
                decide(&call(name, serde_json::json!({"query": "x", "url": "https://a.pl"})), &[]),
                Decision::Auto
            );
        }
        let rules = vec![ToolRule { action: "deny".into(), tool: "fetch_url".into(), pattern: "*".into() }];
        assert!(matches!(
            decide_with_rules(&call("fetch_url", serde_json::json!({"url": "https://a.pl"})), &[], &rules),
            Decision::Deny(_)
        ));
    }

    #[test]
    fn git_reads_follow_the_allowed_dirs_and_a_commit_always_asks_per_repository() {
        let dir = TempDir::new().unwrap();
        let p = dir.path().to_string_lossy().to_string();
        for name in ["git_status", "git_diff", "git_log"] {
            assert_eq!(decide(&call(name, serde_json::json!({"path": p})), &allowed(&dir)), Decision::Auto, "{name}");
            assert!(matches!(decide(&call(name, serde_json::json!({"path": p})), &[]), Decision::Ask(_)), "{name}");
        }
        let commit = call("git_commit", serde_json::json!({"path": p, "message": "Popraw testy"}));
        match decide(&commit, &allowed(&dir)) {
            Decision::Ask(r) => assert!(r.contains("Popraw testy") && r.starts_with("Commit"), "{r}"),
            other => panic!("{other:?}"),
        }
        let scope = grant_scope(&commit);
        assert!(scope.starts_with("git_commit@"), "one repository at a time: {scope}");
        assert!(rule_for(&call("git_status", serde_json::json!({"path": p}))).pattern.ends_with("/**"));
    }

    fn allowed(dir: &TempDir) -> Vec<String> {
        vec![dir.path().to_string_lossy().to_string()]
    }

    #[test]
    fn an_edit_is_previewed_as_a_diff_with_context() {
        let dir = TempDir::new().unwrap();
        let p = dir.path().join("orders.sql");
        fs::write(&p, "SELECT o.id\nFROM orders o\nWHERE o.data > 1\nLIMIT 100\n").unwrap();
        let call = call(
            "edit_file",
            serde_json::json!({
                "path": p, "old_text": "FROM orders o", "new_text": "FROM orders o USE INDEX (i)"
            }),
        );
        let diff = change_preview(&call).unwrap();
        assert!(diff.contains("\n-FROM orders o\n+FROM orders o USE INDEX (i)\n"), "{diff}");
        assert!(diff.contains(" SELECT o.id\n"), "context lines: {diff}");
        assert!(!diff.contains("\n-SELECT"), "{diff}");
    }

    #[test]
    fn writing_a_new_file_shows_every_line_as_added() {
        let dir = TempDir::new().unwrap();
        let call = call(
            "write_file",
            serde_json::json!({ "path": dir.path().join("nowy.md"), "content": "# Tytuł\ntekst\n" }),
        );
        let diff = change_preview(&call).unwrap();
        assert!(diff.ends_with("+# Tytuł\n+tekst"), "{diff}");
    }

    #[test]
    fn no_preview_when_nothing_would_change_or_for_other_tools() {
        let dir = TempDir::new().unwrap();
        let p = dir.path().join("a.txt");
        fs::write(&p, "abc").unwrap();
        assert_eq!(
            change_preview(&call("edit_file", serde_json::json!({ "path": p, "old_text": "zzz", "new_text": "y" }))),
            None
        );
        assert_eq!(change_preview(&call("read_file", serde_json::json!({ "path": p }))), None);
        let long = "x\n".repeat(5000);
        let big = change_preview(&call(
            "write_file",
            serde_json::json!({ "path": dir.path().join("b.txt"), "content": long }),
        ))
        .unwrap();
        assert!(big.lines().count() <= MAX_PREVIEW_LINES + 1, "capped");
        assert!(big.ends_with("… (podgląd skrócony)"));
    }

    fn rule(action: &str, tool: &str, pattern: &str) -> ToolRule {
        ToolRule { action: action.into(), tool: tool.into(), pattern: pattern.into() }
    }

    #[test]
    fn command_rules_match_the_whole_command_line() {
        let rules = [rule("allow", "run_command", "cargo test*")];
        let cmd = |c: &str| call("run_command", serde_json::json!({ "command": c }));
        assert_eq!(rule_verdict(&cmd("cargo test --lib"), &rules), Some(Ok(())));
        assert_eq!(rule_verdict(&cmd("cargo build"), &rules), None);
        assert_eq!(rule_verdict(&cmd("echo x && cargo test"), &rules), None, "anchored at the start");
    }

    #[test]
    fn path_rules_use_star_for_one_folder_and_double_star_for_all() {
        let deep = [rule("allow", "write_file", "D:/Repo/**")];
        let flat = [rule("allow", "write_file", "D:/Repo/*")];
        let file = |p: &str| call("write_file", serde_json::json!({ "path": p }));
        assert_eq!(rule_verdict(&file("d:\\repo\\src\\a.rs"), &deep), Some(Ok(())), "Windows separators, any case");
        assert_eq!(rule_verdict(&file("D:/Repo/a.rs"), &flat), Some(Ok(())));
        assert_eq!(rule_verdict(&file("D:/Repo/src/a.rs"), &flat), None);
        assert_eq!(rule_verdict(&file("D:/Inne/a.rs"), &deep), None);
    }

    #[test]
    fn deny_wins_and_tool_names_can_use_wildcards() {
        let rules = [
            rule("allow", "run_command", "*"),
            rule("deny", "run_command", "*del *"),
            rule("allow", "mcp__github__*", "*"),
        ];
        let cmd = |c: &str| call("run_command", serde_json::json!({ "command": c }));
        assert_eq!(rule_verdict(&cmd("dir"), &rules), Some(Ok(())));
        let Some(Err(reason)) = rule_verdict(&cmd("cmd /c del *.tmp"), &rules) else { panic!() };
        assert!(reason.contains("*del *"), "{reason}");
        assert_eq!(rule_verdict(&call("mcp__github__create_issue", serde_json::json!({})), &rules), Some(Ok(())));
        assert_eq!(rule_verdict(&call("mcp__fs__read", serde_json::json!({})), &rules), None);
    }

    #[test]
    fn rules_come_before_the_default_policy() {
        let other = TempDir::new().unwrap();
        // canonical: on macOS the temp dir is a symlink (/var → /private/var)
        let dir = other.path().canonicalize().unwrap();
        let path = dir.join("a.txt");
        let read = call("read_file", serde_json::json!({ "path": path }));
        assert!(matches!(decide_with_rules(&read, &[], &[]), Decision::Ask(_)));
        // Windows: `canonicalize` adds a verbatim prefix, which nobody writes in a rule.
        let shown = dir.display().to_string();
        let pattern = format!("{}/**", shown.trim_start_matches(r"\\?\"));
        assert_eq!(decide_with_rules(&read, &[], &[rule("allow", "read_file", &pattern)]), Decision::Auto);
        let time = call("get_local_time", serde_json::json!({}));
        assert!(matches!(decide_with_rules(&time, &[], &[rule("deny", "get_local_time", "*")]), Decision::Deny(_)));
    }

    #[test]
    fn allow_always_saves_a_narrow_rule() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("src").join("a.rs");
        assert_eq!(
            rule_for(&call("run_command", serde_json::json!({ "command": " npm test " }))),
            rule("allow", "run_command", "npm test")
        );
        let r = rule_for(&call("edit_file", serde_json::json!({ "path": file })));
        assert_eq!((r.action.as_str(), r.tool.as_str()), ("allow", "edit_file"));
        assert!(r.pattern.ends_with("/src/**"), "{}", r.pattern);
        assert_eq!(rule_for(&call("mcp__fs__read", serde_json::json!({}))), rule("allow", "mcp__fs__read", "*"));
    }

    #[test]
    fn local_time_never_asks() {
        assert_eq!(decide(&call("get_local_time", serde_json::json!({})), &[]), Decision::Auto);
        assert_eq!(decide(&call("remember", serde_json::json!({"title": "a", "content": "b"})), &[]), Decision::Auto);
        assert_eq!(decide(&call("recall", serde_json::json!({})), &[]), Decision::Auto);
        match decide(&call("forget", serde_json::json!({"title": "Kot"})), &[]) {
            Decision::Ask(reason) => assert!(reason.contains("Kot"), "{reason}"),
            other => panic!("forgetting asks: {other:?}"),
        }
        assert_eq!(
            decide(&call("update_plan", serde_json::json!({"items": ["a"]})), &[]),
            Decision::Auto,
            "the plan only changes what the chat shows"
        );
    }

    #[test]
    fn reading_inside_an_allowed_directory_runs_on_its_own() {
        let dir = TempDir::new().unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        fs::write(dir.path().join("sub").join("a.txt"), "x").unwrap();
        let file = dir.path().join("sub").join("a.txt");
        let missing = dir.path().join("jeszcze-nie-ma.txt");
        for (tool, path) in [("read_file", &file), ("list_directory", &dir.path().join("sub")), ("read_file", &missing)]
        {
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
    fn writing_and_commands_always_ask_and_say_what() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("a.txt");
        for tool in ["write_file", "edit_file"] {
            let d = decide(&call(tool, serde_json::json!({ "path": file })), &allowed(&dir));
            let Decision::Ask(reason) = d else { panic!("{tool} must ask even inside allowed dirs") };
            assert!(reason.contains("a.txt"), "{reason}");
        }
        let Decision::Ask(reason) =
            decide(&call("run_command", serde_json::json!({ "command": "cargo test" })), &allowed(&dir))
        else {
            panic!()
        };
        assert!(reason.contains("cargo test"));
        assert_eq!(
            decide(&call("search_files", serde_json::json!({ "path": dir.path(), "pattern": "x" })), &allowed(&dir)),
            Decision::Auto
        );
    }

    #[test]
    fn a_background_process_asks_like_a_command_and_reading_it_does_not() {
        let dir = TempDir::new().unwrap();
        let start = call("start_process", serde_json::json!({ "command": "npm run dev" }));
        let Decision::Ask(reason) = decide(&start, &allowed(&dir)) else { panic!("start_process must ask") };
        assert!(reason.contains("Proces w tle") && reason.contains("npm run dev"), "{reason}");
        for tool in ["process_output", "stop_process", "list_processes"] {
            assert_eq!(
                decide(&call(tool, serde_json::json!({ "id": "p1" })), &allowed(&dir)),
                Decision::Auto,
                "{tool}"
            );
        }
        assert_eq!(grant_scope(&start), "start_process@npm run dev");
        assert_eq!(rule_for(&start), rule("allow", "start_process", "npm run dev"));
        let rules = [rule("allow", "start_process", "npm run *"), rule("deny", "start_process", "*del *")];
        assert_eq!(decide_with_rules(&start, &[], &rules), Decision::Auto);
        let bad = call("start_process", serde_json::json!({ "command": "npm run x && del *" }));
        assert!(matches!(decide_with_rules(&bad, &[], &rules), Decision::Deny(_)));
        let a = Approvals::default();
        a.grant("s1", &grant_scope(&start));
        assert!(!a.allows("s1", &bad), "a command grant is exact, never a prefix");
    }

    #[test]
    fn always_allow_covers_the_folder_or_the_exact_command() {
        let dir = TempDir::new().unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        let other = TempDir::new().unwrap();
        let a = Approvals::default();
        let first = call("write_file", serde_json::json!({ "path": dir.path().join("a.txt") }));
        a.grant("s1", &grant_scope(&first));

        let same_dir = call("write_file", serde_json::json!({ "path": dir.path().join("b.txt") }));
        let sub_dir = call("write_file", serde_json::json!({ "path": dir.path().join("sub").join("c.txt") }));
        let elsewhere = call("write_file", serde_json::json!({ "path": other.path().join("d.txt") }));
        let other_tool = call("edit_file", serde_json::json!({ "path": dir.path().join("a.txt") }));
        assert!(a.is_granted("s1", &grant_scope(&same_dir)));
        assert!(a.is_granted("s1", &grant_scope(&sub_dir)));
        assert!(!a.is_granted("s1", &grant_scope(&elsewhere)));
        assert!(!a.is_granted("s1", &grant_scope(&other_tool)));

        a.grant("s1", &grant_scope(&call("run_command", serde_json::json!({ "command": "npm test" }))));
        assert!(a.is_granted("s1", &grant_scope(&call("run_command", serde_json::json!({ "command": "npm test" })))));
        assert!(!a.is_granted(
            "s1",
            &grant_scope(&call("run_command", serde_json::json!({ "command": "npm test && del *" })))
        ));
        assert_eq!(grant_scope(&call("mcp__fs__read", serde_json::json!({}))), "mcp__fs__read");
    }

    #[test]
    fn a_grant_for_the_whole_tool_covers_every_call_of_it_in_that_session() {
        let a = Approvals::default();
        let npm = call("run_command", serde_json::json!({ "command": "npm test" }));
        let other =
            call("run_command", serde_json::json!({ "command": "powershell -NoProfile -Command Get-CimInstance" }));
        a.grant("s1", &grant_scope(&npm));
        assert!(a.allows("s1", &npm));
        assert!(!a.allows("s1", &other), "only that command");
        a.grant("s1", "run_command");
        assert!(a.allows("s1", &other), "every command after a tool-wide grant");
        assert!(!a.allows("s2", &other), "per session");
        assert!(!a.allows("s1", &call("write_file", serde_json::json!({ "path": "C:/x.txt" }))));
    }

    #[test]
    fn session_grants_are_per_session_and_tool() {
        let a = Approvals::default();
        a.grant("s1", "read_file");
        assert!(a.is_granted("s1", "read_file"));
        assert!(!a.is_granted("s1", "list_directory"));
        assert!(!a.is_granted("s2", "read_file"));
    }

    #[test]
    fn managing_mcp_servers_asks_except_the_list_and_a_session_grant_is_one_exact_change() {
        use serde_json::json;
        assert!(matches!(decide(&call("mcp_list_servers", json!({})), &[]), Decision::Auto));
        let add = call("mcp_add_server", json!({"name": "git", "command": "uvx", "args": ["mcp-server-git"]}));
        match decide(&add, &[]) {
            Decision::Ask(reason) => assert!(reason.contains("uvx mcp-server-git"), "{reason}"),
            other => panic!("{other:?}"),
        }
        for t in ["mcp_update_server", "mcp_remove_server"] {
            assert!(matches!(decide(&call(t, json!({"name": "git"})), &[]), Decision::Ask(_)), "{t}");
        }
        let approvals = Approvals::default();
        approvals.grant("s", &grant_scope(&add));
        assert!(approvals.allows("s", &add));
        let other = call("mcp_add_server", json!({"name": "git", "command": "uvx", "args": ["inny"]}));
        assert!(!approvals.allows("s", &other), "another server needs its own approval");
    }

    #[test]
    fn an_autonomous_session_runs_everything_without_asking_but_deny_rules_still_block() {
        use serde_json::json;
        let rm = call("run_command", json!({"command": "rmdir /s /q build"}));
        let deny = vec![ToolRule { action: "deny".into(), tool: "run_command".into(), pattern: "rmdir*".into() }];
        assert!(matches!(autonomous(decide_with_rules(&rm, &[], &[]), true), Decision::Auto));
        assert!(matches!(autonomous(decide_with_rules(&rm, &[], &[]), false), Decision::Ask(_)));
        assert!(matches!(autonomous(decide_with_rules(&rm, &[], &deny), true), Decision::Deny(_)));
        let click = call("click", json!({"x": 1, "y": 1, "_app": "notepad.exe"}));
        assert!(matches!(autonomous(decide(&click, &[]), true), Decision::Auto), "computer control too");
    }

    #[test]
    fn computer_control_always_asks_and_a_grant_covers_one_program_never_the_whole_desktop() {
        use serde_json::json;
        let click = call("click", json!({"x": 10, "y": 20, "_app": "notepad.exe", "_title": "Notatnik"}));
        match decide(&click, &[]) {
            Decision::Ask(reason) => assert!(reason.contains("notepad.exe"), "{reason}"),
            other => panic!("{other:?}"),
        }
        assert!(matches!(decide(&call("screenshot", json!({})), &[]), Decision::Ask(_)), "even looking asks");

        // A saved "allow" rule does not let the agent drive programs; a "deny" rule still blocks.
        let allow_all = vec![ToolRule { action: "allow".into(), tool: "*".into(), pattern: "*".into() }];
        assert!(matches!(decide_with_rules(&click, &[], &allow_all), Decision::Ask(_)));
        let deny = vec![ToolRule { action: "deny".into(), tool: "click".into(), pattern: "*".into() }];
        assert!(matches!(decide_with_rules(&click, &[], &deny), Decision::Deny(_)));
        assert!(!saves_rule(&click), "\"always\" is never saved for desktop tools");
        assert!(saves_rule(&call("write_file", json!({"path": "C:/a.txt"}))));

        // "This session" — scope or whole tool — means this program, for every desktop action.
        let approvals = Approvals::default();
        approvals.grant("s", &tool_grant(&click));
        assert!(approvals.allows("s", &click));
        let typing = call("type_text", json!({"text": "x", "_app": "notepad.exe"}));
        assert!(approvals.allows("s", &typing), "the same program");
        let other = call("click", json!({"x": 1, "y": 1, "_app": "chrome.exe"}));
        assert!(!approvals.allows("s", &other), "another program asks again");
        let screen = call("screenshot", json!({}));
        assert!(!approvals.allows("s", &screen), "the whole screen asks again");
        assert_eq!(tool_grant(&call("write_file", json!({}))), "write_file", "other tools: the tool name");
    }
}
