//! Read-only mode of a session (chip "Tylko odczyt"): the agent may only look — read files,
//! search, git status/diff/log, plan, internet and memory. Anything that changes files, runs
//! commands or calls an MCP server (unknown effects) is neither offered nor executed.

/// Tools a read-only session keeps.
const READ_TOOLS: &[&str] = &[
    "get_local_time",
    "read_file",
    "list_directory",
    "search_files",
    "git_status",
    "git_diff",
    "git_log",
    crate::knowledge::SEARCH_TOOL,
    "update_plan",
    "list_processes",
    "process_output",
    "web_search",
    "fetch_url",
    "remember",
    "recall",
    "mcp_list_servers",
    crate::mcp_demand::TOOL,
    // its session B is read-only too (`commands::chat::run_subtask`)
    "delegate_task",
];

/// May this tool run in a read-only session?
pub fn allows(name: &str) -> bool {
    READ_TOOLS.contains(&name)
}

/// Tool result for a refused call (the model learns why and can carry on).
pub fn refusal(name: &str) -> String {
    tr!("readonly.refusal", name)
}

/// Line for the system prompt.
pub fn system_note() -> String {
    tr!("readonly.system-note")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_tools_that_look_are_allowed() {
        for t in [
            "read_file",
            "list_directory",
            "search_files",
            "git_status",
            "git_diff",
            "git_log",
            "update_plan",
            "web_search",
            "fetch_url",
            "get_local_time",
        ] {
            assert!(allows(t), "{t}");
        }
        for t in [
            "write_file",
            "edit_file",
            "run_command",
            "start_process",
            "stop_process",
            "git_commit",
            "mcp__fs__write",
            "nieznane",
        ] {
            assert!(!allows(t), "{t}");
        }
        assert!(refusal("write_file").contains("tylko do odczytu"));
    }
}
