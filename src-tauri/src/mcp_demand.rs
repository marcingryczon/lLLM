//! Prototype: MCP schemas on demand. Off unless the environment variable [`ENV`] names servers
//! (`lmock,blender`) or all of them (`*`). Such a server's tools are not described in the request;
//! the model sees one tool, [`TOOL`], whose description lists their names with a sentence each,
//! asks it for the tools it needs; from the next request on they are described like any other and
//! called by their real names — so approvals, the read-only mode and the fixing of arguments work
//! as for any MCP tool. They must be described: Qwen on TabbyAPI cannot call a name the request
//! does not list (tried 2026-12-22: it repeated `mcp_tool_schema` until the app stopped it). The
//! added descriptions go last, so the request keeps its start.

use crate::client::{ToolFunctionSpec, ToolSpec};
use serde_json::{json, Value};

pub const TOOL: &str = "mcp_tool_schema";
pub const ENV: &str = "LLLM_MCP_ON_DEMAND";

/// Longest sentence of a tool's description kept in the list.
const LINE_CHARS: usize = 120;

pub fn from_env() -> String {
    std::env::var(ENV).unwrap_or_default()
}

/// Does `choice` (the variable's value) put `server` on demand?
pub fn chosen(choice: &str, server: &str) -> bool {
    choice.split(',').map(str::trim).any(|c| c == "*" || c.eq_ignore_ascii_case(server))
}

/// `name — first sentence of the description`.
pub fn index_line(name: &str, description: &str) -> String {
    let line = description.trim().lines().next().unwrap_or_default();
    let sentence = line.split_once(". ").map_or(line, |(first, _)| first).trim_end_matches('.');
    if sentence.is_empty() {
        name.to_string()
    } else {
        format!("{name} — {}", sentence.chars().take(LINE_CHARS).collect::<String>())
    }
}

pub fn spec(lines: &[String]) -> ToolSpec {
    ToolSpec {
        r#type: "function".into(),
        function: ToolFunctionSpec {
            name: TOOL.into(),
            description: Some(format!("{}\n{}", tr!("demand.description"), lines.join("\n"))),
            parameters: json!({
                "type": "object",
                "properties": { "names": { "type": "array", "items": { "type": "string" } } },
                "required": ["names"]
            }),
        },
    }
}

/// The names asked for; models also send one string, or `name`.
pub fn names(args: &Value) -> Vec<String> {
    let asked = if args["names"].is_null() { &args["name"] } else { &args["names"] };
    match asked {
        Value::Array(list) => list.iter().filter_map(Value::as_str).map(str::to_string).collect(),
        Value::String(text) => match serde_json::from_str::<Vec<String>>(text) {
            Ok(list) => list,
            Err(_) => text.split(',').map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).collect(),
        },
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choice_names_servers_or_all_and_is_empty_by_default() {
        assert!(!chosen("", "lmock"));
        assert!(chosen("blender, LMock", "lmock") && !chosen("blender", "lmock"));
        assert!(chosen("*", "lmock"));
    }

    #[test]
    fn a_line_of_the_list_is_the_name_and_one_sentence() {
        assert_eq!(index_line("a", "Reads a screen. Then more.\nAnd more"), "a — Reads a screen");
        assert_eq!(index_line("a", ""), "a");
        assert!(index_line("a", &"x".repeat(500)).chars().count() < 130);
    }

    #[test]
    fn names_come_as_a_list_a_string_or_one_name() {
        assert_eq!(names(&json!({ "names": ["a", "b"] })), ["a", "b"]);
        assert_eq!(names(&json!({ "names": "a, b" })), ["a", "b"]);
        assert_eq!(names(&json!({ "names": "[\"a\"]" })), ["a"]);
        assert_eq!(names(&json!({ "name": "a" })), ["a"]);
        assert!(names(&json!({})).is_empty());
    }
}
