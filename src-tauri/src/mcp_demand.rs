//! MCP schemas on demand (`settings.mcp_on_demand`, on by default): for a local model whose context
//! would be more than half full of the MCP descriptions; otherwise they are sent in full, which is
//! faster. On demand the tools of MCP servers are not described in the request; the model sees one tool, [`TOOL`], whose
//! description lists their names with a sentence each, and asks it for the tools it needs; from the
//! next request on every tool of their servers is described like any other (one server at a time,
//! not one tool: Ollama reads the whole prompt again whenever the tool list changes) and called by their real names — so approvals,
//! the read-only mode and the fixing of arguments work as for any MCP tool. They must be described:
//! Qwen on TabbyAPI cannot call a name the request does not list (tried 2026-12-22: it repeated
//! `mcp_tool_schema` until the app stopped it). The added descriptions go last, so the request keeps
//! its start; a later reply of the chat reads them from its history ([`asked_before`]).

use crate::client::{ChatMessage, ToolFunctionSpec, ToolSpec};
use serde_json::{json, Value};

pub const TOOL: &str = "mcp_tool_schema";

/// Longest sentence of a tool's description kept in the list.
const LINE_CHARS: usize = 120;

/// Is the server of `api_base` this computer or the home network? Only such a connection gets the
/// schemas on demand: a cloud profile keeps the full descriptions.
pub fn local_server(api_base: &str) -> bool {
    let Ok(url) = url::Url::parse(api_base.trim()) else { return false };
    match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified(),
        Some(url::Host::Ipv6(ip)) => {
            ip.is_loopback() || ip.is_unspecified() || matches!(ip.segments()[0] & 0xffc0, 0xfc00..=0xfdc0 | 0xfe80)
        }
        // A name without a dot is a machine of the local network.
        Some(url::Host::Domain(name)) => {
            let name = name.trim_end_matches('.').to_ascii_lowercase();
            !name.contains('.') || [".localhost", ".local", ".lan", ".home.arpa"].iter().any(|s| name.ends_with(s))
        }
        None => false,
    }
}

/// The tools this chat already asked for or called, in that order.
pub fn asked_before(history: &[ChatMessage]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for call in history.iter().filter_map(|m| m.tool_calls.as_ref()?.as_array()).flatten() {
        let name = call["function"]["name"].as_str().unwrap_or_default();
        let asked = if name == TOOL {
            names(&serde_json::from_str(call["function"]["arguments"].as_str().unwrap_or_default()).unwrap_or_default())
        } else {
            vec![name.to_string()]
        };
        for name in asked {
            if name.starts_with("mcp__") && !found.contains(&name) {
                found.push(name);
            }
        }
    }
    found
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
    fn only_this_computer_and_the_home_network_are_local() {
        for local in [
            "http://localhost:11434/v1",
            "http://127.0.0.1:5000/v1",
            "http://[::1]:8000/v1",
            "http://192.168.1.20:5000/v1",
            "http://10.0.0.5/v1",
            "http://gpu-box:8000/v1",
            "http://mac.local/v1",
        ] {
            assert!(local_server(local), "{local}");
        }
        for cloud in ["https://api.openai.com/v1", "https://openrouter.ai/api/v1", "http://8.8.8.8/v1", "", "nonsense"]
        {
            assert!(!local_server(cloud), "{cloud}");
        }
    }

    #[test]
    fn the_history_says_which_tools_the_chat_already_asked_for() {
        let call = |name: &str, args: &str| json!({ "function": { "name": name, "arguments": args } });
        let turn = |calls: Vec<Value>| ChatMessage {
            role: "assistant".into(),
            tool_calls: Some(Value::Array(calls)),
            ..ChatMessage::assistant("")
        };
        let history = [
            ChatMessage::assistant("cześć"),
            turn(vec![call(TOOL, r#"{"names":["mcp__a__x","read_file"]}"#), call("read_file", "{}")]),
            turn(vec![call("mcp__b__y", "{}"), call("mcp__a__x", "{}")]),
        ];
        assert_eq!(asked_before(&history), ["mcp__a__x", "mcp__b__y"]);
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
