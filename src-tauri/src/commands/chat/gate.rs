//! The decisions of an agent reply that need no window: whether a tool call runs, is refused or
//! waits for the user (`before_asking`), what the user's answer grants (`after_answer`), the call as
//! it will run (`prepared_call`) and how a finished run is stored (`store_run`). `agent_job` wires
//! them to the app; the tests here cover them without one.

use crate::agent::{AgentRun, Approval};
use crate::approval::{self, Approvals, Decision, ToolRule};
use crate::config::McpServer;
use crate::db::Db;
use crate::ipc::ToolDecision;
use crate::stream::ToolCall;

/// What happens to a tool call before anyone is asked.
#[derive(Debug, Clone, PartialEq)]
pub enum Gate {
    Allow,
    /// Refused; the text tells the model why.
    Blocked(String),
    /// The user decides; the text says what the call would do.
    Ask(String),
}

/// What the gate reads about the chat and the app now (it may change during a reply).
pub struct GateInput<'a> {
    pub session_id: &'a str,
    pub read_only: bool,
    /// MCP tools their servers marked read-only: a read-only chat may use them.
    pub reading: &'a std::collections::HashSet<String>,
    pub autonomous: bool,
    /// "Autonomiczny w projekcie": what stays in `project_dirs` runs (`project_mode`).
    pub in_project: bool,
    /// The chat's folders (not those only allowed for reading in the settings).
    pub project_dirs: &'a [String],
    /// This reply already read text from outside (`reads_outside`): an autonomous chat asks
    /// again before changes, since that text may carry someone else's instructions.
    pub read_outside: bool,
    /// Folders the file tools may read without asking (settings and the chat's folders).
    pub allowed_dirs: &'a [String],
    pub rules: &'a [ToolRule],
    /// MCP servers as saved now: the agent may have added or changed one in this reply.
    pub servers: &'a [McpServer],
    pub approvals: &'a Approvals,
}

/// A read-only chat refuses changes; an autonomous one asks nothing (deny rules still hold);
/// "in the project" runs what stays in the chat's folders (the web asks there: it sends data out);
/// trusted MCP servers and this chat's grants run; everything else waits for the user.
pub fn before_asking(call: &ToolCall, input: &GateInput) -> Gate {
    if input.read_only && !crate::readonly::allows(&call.name) && !input.reading.contains(&call.name) {
        return Gate::Blocked(crate::readonly::refusal(&call.name));
    }
    let mut decided = approval::decide_with_rules(call, input.allowed_dirs, input.rules);
    if input.in_project
        && matches!(call.name.as_str(), "web_search" | "fetch_url")
        && approval::rule_verdict(call, input.rules).is_none()
    {
        decided = Decision::Ask(tr!("approval.always-asks", name = call.name));
    }
    let guarded = (input.autonomous || input.in_project) && input.read_outside;
    if input.in_project
        && !guarded
        && matches!(decided, Decision::Ask(_))
        && crate::project_mode::allows(call, input.project_dirs)
    {
        return Gate::Allow;
    }
    let reason = match approval::autonomous(decided, input.autonomous && !guarded) {
        Decision::Auto => return Gate::Allow,
        Decision::Deny(reason) => return Gate::Blocked(reason),
        Decision::Ask(reason) if guarded => tr!("approval.after-outside", reason),
        Decision::Ask(reason) => reason,
    };
    if crate::mcp_admin::is_trusted_call(&call.name, input.servers) {
        return Gate::Allow;
    }
    if input.approvals.allows(input.session_id, call) {
        return Gate::Allow;
    }
    if crate::mcp_admin::is_admin_tool(&call.name) {
        let args = serde_json::from_str(&call.arguments).unwrap_or_default();
        return Gate::Ask(crate::mcp_admin::approval_reason(&call.name, &args, input.servers));
    }
    Gate::Ask(reason)
}

/// Tools whose result comes from outside this computer's files: web pages and untrusted MCP servers.
pub fn reads_outside(name: &str, servers: &[McpServer]) -> bool {
    matches!(name, "web_search" | "fetch_url")
        || (name.starts_with("mcp__") && !crate::mcp_admin::is_trusted_call(name, servers))
}

/// The user's answer (`None` = the reply was stopped while waiting): grants for this chat go into
/// `approvals`; "Zezwól zawsze" returns the rule to save for every chat (desktop tools: this
/// program in this chat only).
pub fn after_answer(
    answer: Option<ToolDecision>,
    call: &ToolCall,
    approvals: &Approvals,
    session_id: &str,
) -> (Approval, Option<ToolRule>) {
    let grant = |scope: String| {
        approvals.grant(session_id, &scope);
        (Approval::Allow, None)
    };
    match answer {
        None => (Approval::Cancelled, None),
        Some(ToolDecision::Deny) => (Approval::Deny, None),
        Some(ToolDecision::Allow) => (Approval::Allow, None),
        Some(ToolDecision::AllowSession) => grant(approval::grant_scope(call)),
        Some(ToolDecision::AllowSessionTool) => grant(approval::tool_grant(call)),
        Some(ToolDecision::AllowAlways) if !approval::saves_rule(call) => grant(approval::grant_scope(call)),
        Some(ToolDecision::AllowAlways) => (Approval::Allow, Some(approval::rule_for(call))),
    }
}

/// The call with the arguments it will run with: relative paths inside the chat's folders, and a
/// desktop call naming its program (`_app`), which the card shows and a grant covers.
pub fn prepared_call(call: ToolCall, desktop: Option<&crate::desktop::DesktopTools>, dirs: &[String]) -> ToolCall {
    let Ok(args) = serde_json::from_str::<serde_json::Value>(&call.arguments) else { return call };
    let args = match desktop {
        Some(d) if crate::desktop::is_desktop_tool(&call.name) => d.annotate(&call.name, &args),
        _ => crate::project::resolve_args(&call.name, &args, dirs),
    };
    ToolCall { arguments: args.to_string(), ..call }
}

/// Stores the run's transcript (also after a failed request: what the tools did, and the way to
/// undo it, must not be lost). The last answer gets the reply's file backups when there are any.
pub fn store_run(db: &Db, session_id: &str, model: &str, run: &AgentRun, checkpoint_id: &str) -> Result<(), String> {
    crate::journal::store_rows(db, session_id, model, &super::transcript_rows(run), checkpoint_id)?;
    // Stored: the journal of this reply is no longer needed.
    db.journal_end(checkpoint_id).map_err(|e| e.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::{AgentRun, Approval, TranscriptEntry};
    use crate::approval::{Approvals, ToolRule};
    use crate::client::ChatMessage;
    use crate::config::McpServer;
    use crate::ipc::ToolDecision;
    use crate::stream::ToolCall;
    use crate::tools::ToolOutcome;

    fn call(name: &str, args: serde_json::Value) -> ToolCall {
        ToolCall { id: format!("id-{name}"), name: name.into(), arguments: args.to_string() }
    }

    fn write() -> ToolCall {
        call("write_file", serde_json::json!({"path": "D:/projekt/a.txt", "content": "x"}))
    }

    struct Setup {
        approvals: Approvals,
        rules: Vec<ToolRule>,
        servers: Vec<McpServer>,
        read_only: bool,
        reading: std::collections::HashSet<String>,
        autonomous: bool,
        in_project: bool,
        project_dirs: Vec<String>,
        read_outside: bool,
    }

    impl Setup {
        fn new() -> Self {
            Self {
                approvals: Approvals::default(),
                rules: vec![],
                servers: vec![],
                read_only: false,
                reading: Default::default(),
                autonomous: false,
                in_project: false,
                project_dirs: vec![],
                read_outside: false,
            }
        }
        fn gate(&self, call: &ToolCall) -> Gate {
            before_asking(
                call,
                &GateInput {
                    session_id: "s",
                    read_only: self.read_only,
                    reading: &self.reading,
                    autonomous: self.autonomous,
                    in_project: self.in_project,
                    project_dirs: &self.project_dirs,
                    read_outside: self.read_outside,
                    allowed_dirs: &["D:/dozwolone".to_string()],
                    rules: &self.rules,
                    servers: &self.servers,
                    approvals: &self.approvals,
                },
            )
        }
    }

    #[test]
    fn a_read_only_chat_lets_in_an_mcp_tool_marked_read_only_and_nothing_else_from_a_server() {
        let mut s = Setup { read_only: true, ..Setup::new() };
        s.reading.insert("mcp__lmock__read_screen".into());
        let read = call("mcp__lmock__read_screen", serde_json::json!({}));
        assert!(matches!(s.gate(&read), Gate::Ask(_)), "it still asks unless the server is trusted");
        let edit = call("mcp__lmock__edit_nodes", serde_json::json!({}));
        assert!(matches!(s.gate(&edit), Gate::Blocked(_)));
    }

    #[test]
    fn a_change_waits_for_the_user_with_a_reason() {
        let s = Setup::new();
        assert!(matches!(s.gate(&write()), Gate::Ask(reason) if !reason.is_empty()));
        assert_eq!(s.gate(&call("get_local_time", serde_json::json!({}))), Gate::Allow);
    }

    #[test]
    fn a_read_only_chat_refuses_changes_before_anyone_is_asked() {
        let s = Setup { read_only: true, ..Setup::new() };
        assert!(matches!(s.gate(&write()), Gate::Blocked(_)));
        let read = call("read_file", serde_json::json!({"path": "D:/dozwolone/a.txt"}));
        assert!(!matches!(s.gate(&read), Gate::Blocked(_)), "looking is allowed");
    }

    #[test]
    fn an_autonomous_chat_does_not_ask_but_deny_rules_still_hold() {
        let mut s = Setup { autonomous: true, ..Setup::new() };
        assert_eq!(s.gate(&write()), Gate::Allow);
        s.rules = vec![ToolRule { action: "deny".into(), tool: "write_file".into(), pattern: "*".into() }];
        assert!(matches!(s.gate(&write()), Gate::Blocked(_)));
    }

    #[test]
    fn after_reading_the_internet_an_autonomous_reply_asks_again_before_changes() {
        let s = Setup { autonomous: true, read_outside: true, ..Setup::new() };
        let Gate::Ask(reason) = s.gate(&write()) else { panic!("a change must ask") };
        assert!(reason.contains("internet"), "the user sees why: {reason}");
        assert_eq!(s.gate(&call("get_local_time", serde_json::json!({}))), Gate::Allow, "harmless calls still run");
        let search = call("web_search", serde_json::json!({"query": "x"}));
        assert_eq!(s.gate(&search), Gate::Allow, "reading more is no change");
    }

    #[test]
    fn in_the_project_work_in_the_folder_runs_and_the_rest_asks() {
        let dir = tempfile::TempDir::new().unwrap();
        let project = dir.path().display().to_string();
        let mut s = Setup { in_project: true, project_dirs: vec![project.clone()], ..Setup::new() };
        let inside = call("write_file", serde_json::json!({"path": dir.path().join("a.txt"), "content": "x"}));
        let npm = call("run_command", serde_json::json!({"command": "npm test", "cwd": project}));
        assert_eq!(s.gate(&inside), Gate::Allow);
        assert_eq!(s.gate(&npm), Gate::Allow);
        assert!(matches!(s.gate(&write()), Gate::Ask(_)), "outside the folder");
        for name in ["web_search", "fetch_url", "mcp__obcy__x", "screenshot"] {
            assert!(matches!(s.gate(&call(name, serde_json::json!({}))), Gate::Ask(_)), "{name}");
        }
        s.read_outside = true;
        assert!(matches!(s.gate(&inside), Gate::Ask(reason) if reason.contains("internet")));
        s.read_outside = false;
        s.rules = vec![ToolRule { action: "deny".into(), tool: "run_command".into(), pattern: "npm*".into() }];
        assert!(matches!(s.gate(&npm), Gate::Blocked(_)), "a deny rule comes first");
    }

    #[test]
    fn what_counts_as_reading_from_outside() {
        let servers = [McpServer { name: "zaufany".into(), trusted: true, ..Default::default() }];
        let outside = |name: &str| reads_outside(name, &servers);
        assert!(outside("web_search") && outside("fetch_url"));
        assert!(outside("mcp__obcy__pobierz"), "an untrusted server may return anything");
        assert!(!outside("mcp__zaufany__pobierz"));
        assert!(!outside("read_file") && !outside("run_command"));
    }

    #[test]
    fn a_trusted_server_runs_without_asking_and_others_ask() {
        let mut s = Setup::new();
        s.servers = vec![
            McpServer { name: "zaufany".into(), trusted: true, ..Default::default() },
            McpServer { name: "obcy".into(), ..Default::default() },
        ];
        assert_eq!(s.gate(&call("mcp__zaufany__szukaj", serde_json::json!({}))), Gate::Allow);
        assert!(matches!(s.gate(&call("mcp__obcy__szukaj", serde_json::json!({}))), Gate::Ask(_)));
    }

    #[test]
    fn adding_a_server_names_what_it_would_run() {
        let s = Setup::new();
        let add = call("mcp_add_server", serde_json::json!({"name": "pliki", "command": "npx serwer-plikow"}));
        assert!(matches!(s.gate(&add), Gate::Ask(reason) if reason.contains("npx serwer-plikow")));
    }

    #[test]
    fn answers_grant_what_they_say_and_no_more() {
        let s = Setup::new();
        let first = write();
        let other_folder = call("write_file", serde_json::json!({"path": "D:/inny/b.txt", "content": "x"}));

        assert_eq!(after_answer(None, &first, &s.approvals, "s"), (Approval::Cancelled, None));
        assert_eq!(after_answer(Some(ToolDecision::Deny), &first, &s.approvals, "s"), (Approval::Deny, None));
        assert_eq!(after_answer(Some(ToolDecision::Allow), &first, &s.approvals, "s"), (Approval::Allow, None));
        assert!(matches!(s.gate(&first), Gate::Ask(_)), "once is once");

        after_answer(Some(ToolDecision::AllowSession), &first, &s.approvals, "s");
        assert_eq!(s.gate(&first), Gate::Allow, "this folder, this chat");
        assert!(matches!(s.gate(&other_folder), Gate::Ask(_)), "not another folder");
        assert!(!s.approvals.allows("inna", &first), "not another chat");

        after_answer(Some(ToolDecision::AllowSessionTool), &first, &s.approvals, "s");
        assert_eq!(s.gate(&other_folder), Gate::Allow, "every call of the tool now");
    }

    #[test]
    fn allow_always_saves_a_rule_except_for_desktop_tools() {
        let s = Setup::new();
        let (approval, rule) = after_answer(Some(ToolDecision::AllowAlways), &write(), &s.approvals, "s");
        assert_eq!(approval, Approval::Allow);
        assert_eq!(rule.map(|r| (r.action, r.tool)), Some(("allow".into(), "write_file".into())));

        let click = call("click", serde_json::json!({"x": 1, "y": 2, "_app": "notepad.exe"}));
        let (approval, rule) = after_answer(Some(ToolDecision::AllowAlways), &click, &s.approvals, "s");
        assert_eq!((approval, rule), (Approval::Allow, None), "only this program, only this chat");
        assert!(s.approvals.allows("s", &click));
    }

    #[test]
    fn a_relative_path_is_decided_on_as_it_will_run() {
        let dir = tempfile::TempDir::new().unwrap();
        let project = dir.path().to_string_lossy().replace('\\', "/");
        let read = call("read_file", serde_json::json!({"path": "src/main.rs"}));
        let ready = prepared_call(read.clone(), None, std::slice::from_ref(&project));
        let args: serde_json::Value = serde_json::from_str(&ready.arguments).unwrap();
        let path = args["path"].as_str().unwrap().replace('\\', "/");
        assert!(path.starts_with(&project) && path.ends_with("src/main.rs"), "{path}");
        assert_eq!(ready.id, read.id);
        let broken = ToolCall { arguments: "{nie json".into(), ..read };
        assert_eq!(prepared_call(broken.clone(), None, &[project]), broken, "left for the tool to refuse");
    }

    fn turn(role: &str, content: &str, calls: Option<serde_json::Value>, id: Option<&str>) -> TranscriptEntry {
        TranscriptEntry {
            message: ChatMessage {
                role: role.into(),
                content: Some(content.into()),
                name: id.map(|_| "write_file".to_string()),
                tool_calls: calls,
                tool_call_id: id.map(str::to_string),
                images: Vec::new(),
                reasoning: None,
            },
            outcome: id.map(|_| ToolOutcome::ok(content)),
            reasoning: if role == "assistant" { "myślę".into() } else { String::new() },
            reasoning_ms: None,
            stats: Default::default(),
        }
    }

    fn run(cancelled: bool, error: Option<&str>) -> AgentRun {
        AgentRun {
            gave_up: false,
            transcript: vec![
                turn("assistant", "", Some(serde_json::json!([{"id": "c1"}])), None),
                turn("tool", "zapisano", None, Some("c1")),
                turn("assistant", "Gotowe", None, None),
            ],
            text: "Gotowe".into(),
            cancelled,
            error: error.map(str::to_string),
        }
    }

    #[test]
    fn a_finished_run_is_stored_whole_with_its_model_and_undo() {
        let dir = tempfile::TempDir::new().unwrap();
        let db = crate::db::Db::open(&dir.path().join("t.db")).unwrap();
        let s = db.create_session("x").unwrap();
        let file = dir.path().join("a.txt");
        std::fs::write(&file, "przed").unwrap();
        db.backup_file(&s.id, "cp", &file).unwrap();

        store_run(&db, &s.id, "gemma", &run(false, None), "cp").unwrap();

        let stored = db.messages_of(&s.id).unwrap();
        let rows: Vec<_> = stored.iter().map(|m| (m.role.as_str(), m.content.as_str())).collect();
        assert_eq!(rows, [("assistant", ""), ("tool", "zapisano"), ("assistant", "Gotowe")]);
        assert!(stored.iter().filter(|m| m.role == "assistant").all(|m| m.model.as_deref() == Some("gemma")));
        assert_eq!(stored[0].reasoning.as_deref(), Some("myślę"));
        assert!(stored[0].checkpoint.is_none() && stored[2].checkpoint.is_some(), "undo sits under the answer");
        assert!(stored.iter().all(|m| !m.cancelled));
    }

    #[test]
    fn a_run_without_changes_offers_no_undo_and_a_failed_one_keeps_its_work() {
        let dir = tempfile::TempDir::new().unwrap();
        let db = crate::db::Db::open(&dir.path().join("t.db")).unwrap();
        let s = db.create_session("x").unwrap();

        store_run(&db, &s.id, "gemma", &run(false, Some("serwer padł")), "nic").unwrap();

        let stored = db.messages_of(&s.id).unwrap();
        assert_eq!(stored.len(), 3, "the tool's work is not lost");
        assert!(stored.iter().all(|m| m.checkpoint.is_none()));
        assert!(stored[2].cancelled, "the unfinished answer is marked");
    }
}
