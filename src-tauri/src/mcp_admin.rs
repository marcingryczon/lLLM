//! The agent manages MCP servers itself: `mcp_list_servers` (auto-approved), `mcp_add_server`,
//! `mcp_update_server`, `mcp_remove_server` (always asked — adding a stdio server runs a program).
//! Changes are saved like the Ustawienia → MCP view saves them, and the new tools are offered in
//! the same reply (`mcp_client::AgentTools` refreshes its routes).
//!
//! Trust ("Zaufany" in Ustawienia → MCP: the server's tools run without asking) is the user's
//! alone: the model can neither set it nor keep it — changing what a trusted server runs or where
//! it connects drops the trust.

use crate::client::{ToolFunctionSpec, ToolSpec};
use crate::config::{McpServer, McpServerInput};
use serde_json::{json, Value};

pub const LIST_TOOL: &str = "mcp_list_servers";
pub const ADD_TOOL: &str = "mcp_add_server";
pub const UPDATE_TOOL: &str = "mcp_update_server";
pub const REMOVE_TOOL: &str = "mcp_remove_server";
pub const TOOLS: [&str; 4] = [LIST_TOOL, ADD_TOOL, UPDATE_TOOL, REMOVE_TOOL];

pub fn is_admin_tool(name: &str) -> bool {
    TOOLS.contains(&name)
}

/// Prefix of the names under which a server's tools are offered (`mcp__<server>__<tool>`).
pub fn exposed_prefix(server_name: &str) -> String {
    let clean: String =
        server_name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    format!("mcp__{clean}__")
}

/// A call to a tool of a server the user marked as trusted (runs without asking).
pub fn is_trusted_call(tool: &str, servers: &[McpServer]) -> bool {
    servers.iter().any(|s| s.trusted && tool.starts_with(&exposed_prefix(&s.name)))
}

/// `transport` as given, else guessed: a command is a local process, a `…/sse` URL legacy SSE.
fn transport(args: &Value, command: &str, url: &str) -> String {
    match args["transport"].as_str().map(|t| t.trim().to_lowercase().replace(['-', '_'], "")) {
        Some(t) if t == "sse" => "sse".into(),
        Some(t) if t == "stdio" => "stdio".into(),
        Some(t) if !t.is_empty() => "http".into(),
        _ if !command.trim().is_empty() => "stdio".into(),
        _ if url.split('?').next().unwrap_or_default().trim_end_matches('/').ends_with("/sse") => "sse".into(),
        _ => "http".into(),
    }
}

fn strings(v: &Value) -> Option<Vec<String>> {
    v.as_array()?.iter().map(|a| a.as_str().map(str::to_string)).collect()
}

fn env_map(v: &Value) -> Option<std::collections::BTreeMap<String, String>> {
    v.as_object()?.iter().map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()
}

fn find<'a>(servers: &'a [McpServer], name: &str) -> Option<&'a McpServer> {
    servers.iter().find(|s| s.name.eq_ignore_ascii_case(name.trim()))
}

fn validate(s: &McpServer) -> Result<(), String> {
    if s.name.is_empty() {
        return Err(tr!("mcpadmin.no-name"));
    }
    match s.transport.as_str() {
        "stdio" if s.command.is_empty() => Err(tr!("mcpadmin.no-command", name = s.name)),
        "http" | "sse" if !(s.url.starts_with("http://") || s.url.starts_with("https://")) => {
            Err(tr!("mcpadmin.bad-url", name = s.name))
        }
        _ => Ok(()),
    }
}

/// One line per server for the model (environment values hidden).
pub fn describe(servers: &[McpServer]) -> String {
    if servers.is_empty() {
        return tr!("mcpadmin.none");
    }
    let lines: Vec<String> = servers
        .iter()
        .map(|s| {
            let mut line = if s.transport == "stdio" {
                format!("- {} (stdio): {} {}", s.name, s.command, s.args.join(" "))
            } else {
                format!("- {} ({}): {}", s.name, s.transport, s.url)
            };
            let line_end = line.trim_end().len();
            line.truncate(line_end);
            if !s.env.is_empty() {
                line.push_str(&format!(" [env: {}]", s.env.keys().cloned().collect::<Vec<_>>().join(", ")));
            }
            if !s.cwd.is_empty() {
                line.push_str(&format!(" [cwd: {}]", s.cwd));
            }
            line.push_str(&format!(" — {}*", exposed_prefix(&s.name)));
            if s.trusted {
                line.push_str(&format!(" ({})", tr!("mcpadmin.trusted")));
            }
            line
        })
        .collect();
    format!("{}\n{}", tr!("mcpadmin.list"), lines.join("\n"))
}

/// The server list after the call, and what to tell the model. `new_id` names an added server.
pub fn apply(
    servers: &[McpServer],
    tool: &str,
    args: &Value,
    new_id: impl FnOnce() -> String,
) -> Result<(Vec<McpServer>, String), String> {
    let name = args["name"].as_str().unwrap_or_default().trim().to_string();
    let mut list = servers.to_vec();
    match tool {
        ADD_TOOL => {
            if find(servers, &name).is_some() {
                return Err(tr!("mcpadmin.exists", name));
            }
            let command = args["command"].as_str().unwrap_or_default();
            let url = args["url"].as_str().unwrap_or_default();
            let input = McpServerInput {
                name: name.clone(),
                transport: transport(args, command, url),
                command: command.into(),
                args: strings(&args["args"]).unwrap_or_default(),
                url: url.into(),
                env: env_map(&args["env"]).unwrap_or_default(),
                cwd: args["cwd"].as_str().unwrap_or_default().into(),
                trusted: false,
                disabled: false,
            };
            let server = McpServer::from_input(new_id(), &input);
            validate(&server)?;
            list.push(server);
            Ok((list, tr!("mcpadmin.added", name)))
        }
        UPDATE_TOOL => {
            let old = find(servers, &name).ok_or_else(|| tr!("mcpadmin.not-found", name))?.clone();
            let mut input = McpServerInput {
                name: args["new_name"].as_str().map(str::to_string).unwrap_or_else(|| old.name.clone()),
                transport: old.transport.clone(),
                command: args["command"].as_str().map(str::to_string).unwrap_or_else(|| old.command.clone()),
                args: strings(&args["args"]).unwrap_or_else(|| old.args.clone()),
                url: args["url"].as_str().map(str::to_string).unwrap_or_else(|| old.url.clone()),
                env: env_map(&args["env"]).unwrap_or_else(|| old.env.clone()),
                cwd: args["cwd"].as_str().map(str::to_string).unwrap_or_else(|| old.cwd.clone()),
                trusted: false,
                // Only the user switches a server on or off.
                disabled: old.disabled,
            };
            if args.get("transport").is_some() {
                input.transport = transport(args, &input.command, &input.url);
            }
            let mut server = McpServer::from_input(old.id.clone(), &input);
            if server.transport == "stdio" {
                server.url.clear();
            } else {
                server.command.clear();
                server.args.clear();
            }
            validate(&server)?;
            if !server.name.eq_ignore_ascii_case(&old.name) && find(servers, &server.name).is_some() {
                return Err(tr!("mcpadmin.exists", name = server.name));
            }
            let runs_the_same = server.transport == old.transport
                && server.command == old.command
                && server.args == old.args
                && server.url == old.url
                && server.env == old.env
                && server.cwd == old.cwd;
            server.trusted = old.trusted && runs_the_same;
            let mut message = tr!("mcpadmin.updated", name = server.name);
            if old.trusted && !server.trusted {
                message.push(' ');
                message.push_str(&tr!("mcpadmin.trust-dropped"));
            }
            if let Some(slot) = list.iter_mut().find(|s| s.id == old.id) {
                *slot = server;
            }
            Ok((list, message))
        }
        REMOVE_TOOL => {
            let old = find(servers, &name).ok_or_else(|| tr!("mcpadmin.not-found", name))?;
            let id = old.id.clone();
            list.retain(|s| s.id != id);
            Ok((list, tr!("mcpadmin.removed", name = old.name)))
        }
        _ => Err(tr!("mcpadmin.unknown", tool)),
    }
}

/// What the approval card says (the user sees what would run or where it connects).
pub fn approval_reason(tool: &str, args: &Value, servers: &[McpServer]) -> String {
    let name = args["name"].as_str().unwrap_or("?").trim();
    let what = |a: &Value| -> String {
        let command = a["command"].as_str().unwrap_or_default();
        let mut what = if command.is_empty() {
            a["url"].as_str().unwrap_or_default().to_string()
        } else {
            let mut line = vec![command.to_string()];
            line.extend(strings(&a["args"]).unwrap_or_default());
            line.join(" ")
        };
        if let Some(env) = a["env"].as_object().filter(|e| !e.is_empty()) {
            what.push_str(&format!(" [env: {}]", env.keys().cloned().collect::<Vec<_>>().join(", ")));
        }
        what
    };
    match tool {
        ADD_TOOL => tr!("mcpadmin.ask-add", name, what = what(args)),
        UPDATE_TOOL => {
            let changes: Vec<&str> = ["new_name", "transport", "command", "args", "url", "env", "cwd"]
                .into_iter()
                .filter(|k| args.get(*k).is_some())
                .collect();
            let mut reason = tr!("mcpadmin.ask-update", name, fields = changes.join(", "));
            let shown = what(args);
            if !shown.is_empty() {
                reason.push_str(&format!(": {shown}"));
            }
            if find(servers, name).is_some_and(|s| s.trusted) {
                reason.push(' ');
                reason.push_str(&tr!("mcpadmin.ask-trusted"));
            }
            reason
        }
        REMOVE_TOOL => tr!("mcpadmin.ask-remove", name),
        _ => tr!("approval.always-asks", name = tool),
    }
}

fn spec(name: &str, description: String, parameters: Value) -> ToolSpec {
    ToolSpec {
        r#type: "function".into(),
        function: ToolFunctionSpec { name: name.into(), description: Some(description), parameters },
    }
}

pub fn tool_specs() -> Vec<ToolSpec> {
    let fields = |required: &[&str], rename: bool| {
        let mut properties = json!({
            "name": { "type": "string", "description": tr!("mcpadmin.arg-name") },
            "transport": { "type": "string", "enum": ["stdio", "http", "sse"], "description": tr!("mcpadmin.arg-transport") },
            "command": { "type": "string", "description": tr!("mcpadmin.arg-command") },
            "args": { "type": "array", "items": { "type": "string" }, "description": tr!("mcpadmin.arg-args") },
            "url": { "type": "string", "description": tr!("mcpadmin.arg-url") },
            "env": { "type": "object", "additionalProperties": { "type": "string" }, "description": tr!("mcpadmin.arg-env") },
            "cwd": { "type": "string", "description": tr!("mcpadmin.arg-cwd") }
        });
        if rename {
            // Described once, in mcp_add_server: these two were the longest tool definitions.
            for (name, field) in properties.as_object_mut().into_iter().flatten() {
                if !matches!(name.as_str(), "name" | "env") {
                    field.as_object_mut().map(|f| f.remove("description"));
                }
            }
            properties["new_name"] = json!({ "type": "string", "description": tr!("mcpadmin.arg-new-name") });
        }
        json!({ "type": "object", "properties": properties, "required": required })
    };
    vec![
        spec(LIST_TOOL, tr!("mcpadmin.list-description"), json!({ "type": "object", "properties": {} })),
        spec(ADD_TOOL, tr!("mcpadmin.add-description"), fields(&["name"], false)),
        spec(UPDATE_TOOL, tr!("mcpadmin.update-description"), fields(&["name"], true)),
        spec(
            REMOVE_TOOL,
            tr!("mcpadmin.remove-description"),
            json!({
                "type": "object",
                "properties": { "name": { "type": "string", "description": tr!("mcpadmin.arg-name") } },
                "required": ["name"]
            }),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blender(trusted: bool) -> McpServer {
        McpServer {
            id: "b".into(),
            name: "blender".into(),
            transport: "sse".into(),
            url: "http://127.0.0.1:8888/sse".into(),
            trusted,
            ..Default::default()
        }
    }

    fn fs() -> McpServer {
        McpServer {
            id: "f".into(),
            name: "fs".into(),
            transport: "stdio".into(),
            command: "npx".into(),
            args: vec!["-y".into(), "server-fs".into()],
            env: [("TOKEN".to_string(), "sekret".to_string())].into(),
            ..Default::default()
        }
    }

    #[test]
    fn the_list_shows_how_each_server_runs_and_hides_secrets() {
        let text = describe(&[fs(), blender(true)]);
        assert!(text.contains("- fs (stdio): npx -y server-fs [env: TOKEN] — mcp__fs__*"), "{text}");
        assert!(text.contains("- blender (sse): http://127.0.0.1:8888/sse — mcp__blender__*"), "{text}");
        assert!(!text.contains("sekret"));
        assert!(!describe(&[]).is_empty());
    }

    #[test]
    fn adding_guesses_the_transport_and_refuses_duplicates_and_gaps() {
        let (list, msg) =
            apply(&[fs()], ADD_TOOL, &json!({"name": "git", "command": "uvx", "args": ["mcp-server-git"]}), || {
                "n1".into()
            })
            .unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!((list[1].id.as_str(), list[1].transport.as_str()), ("n1", "stdio"));
        assert!(msg.contains("git"));
        let (list, _) = apply(&[], ADD_TOOL, &json!({"name": "b", "url": "http://h:8888/sse"}), || "n".into()).unwrap();
        assert_eq!(list[0].transport, "sse");
        let (list, _) = apply(&[], ADD_TOOL, &json!({"name": "c", "url": "http://h/mcp"}), || "n".into()).unwrap();
        assert_eq!(list[0].transport, "http");
        assert!(!list[0].trusted, "never trusted by the model");

        assert!(apply(&[fs()], ADD_TOOL, &json!({"name": "FS", "command": "x"}), || "n".into()).is_err());
        assert!(apply(&[], ADD_TOOL, &json!({"name": "x"}), || "n".into()).is_err());
        assert!(apply(&[], ADD_TOOL, &json!({"name": "x", "url": "ftp://h"}), || "n".into()).is_err());
        assert!(apply(&[], ADD_TOOL, &json!({"command": "x"}), || "n".into()).is_err());
        let trusted = apply(&[], ADD_TOOL, &json!({"name": "t", "command": "x", "trusted": true}), || "n".into());
        assert!(!trusted.unwrap().0[0].trusted, "the model cannot grant trust");
    }

    #[test]
    fn updating_changes_only_given_fields_and_drops_trust_when_what_runs_changes() {
        let (list, _) =
            apply(&[fs()], UPDATE_TOOL, &json!({"name": "fs", "args": ["-y", "inny"]}), || "x".into()).unwrap();
        assert_eq!(list[0].args, vec!["-y", "inny"]);
        assert_eq!(list[0].env.get("TOKEN").map(String::as_str), Some("sekret"), "env kept");

        let (list, _) =
            apply(&[blender(true)], UPDATE_TOOL, &json!({"name": "blender", "new_name": "Blender 5"}), || "x".into())
                .unwrap();
        assert!(list[0].trusted && list[0].name == "Blender 5", "a rename keeps trust");

        let (list, msg) =
            apply(&[blender(true)], UPDATE_TOOL, &json!({"name": "blender", "url": "http://inny:1/sse"}), || {
                "x".into()
            })
            .unwrap();
        assert!(!list[0].trusted, "a new address is not trusted");
        let mut off = vec![blender(false)];
        off[0].disabled = true;
        let (list, _) =
            apply(&off, UPDATE_TOOL, &json!({"name": "blender", "command": "node2"}), || "n".into()).unwrap();
        assert!(list[0].disabled, "the model cannot switch a server on");
        assert!(msg.len() > tr!("mcpadmin.updated", name = "blender").len(), "the model is told: {msg}");

        let (list, _) = apply(
            &[blender(false)],
            UPDATE_TOOL,
            &json!({"name": "blender", "transport": "stdio", "command": "uvx", "args": ["blender-mcp"]}),
            || "x".into(),
        )
        .unwrap();
        assert_eq!((list[0].transport.as_str(), list[0].url.as_str()), ("stdio", ""));

        assert!(apply(&[fs()], UPDATE_TOOL, &json!({"name": "brak"}), || "x".into()).is_err());
        assert!(apply(&[fs(), blender(false)], UPDATE_TOOL, &json!({"name": "fs", "new_name": "BLENDER"}), || "x"
            .into())
        .is_err());
    }

    #[test]
    fn removing_by_name() {
        let (list, msg) =
            apply(&[fs(), blender(false)], REMOVE_TOOL, &json!({"name": "Blender"}), || "x".into()).unwrap();
        assert_eq!(list.len(), 1);
        assert!(msg.contains("blender"));
        assert!(apply(&[fs()], REMOVE_TOOL, &json!({"name": "brak"}), || "x".into()).is_err());
    }

    #[test]
    fn trusted_servers_tools_and_approval_texts() {
        let servers = [fs(), blender(true)];
        assert!(is_trusted_call("mcp__blender__render", &servers));
        assert!(!is_trusted_call("mcp__fs__read", &servers));
        assert!(!is_trusted_call("mcp__blender2__x", &servers));
        assert_eq!(exposed_prefix("Mój serwer"), "mcp__M_j_serwer__");

        let add = approval_reason(
            ADD_TOOL,
            &json!({"name": "git", "command": "uvx", "args": ["mcp-server-git"], "env": {"K": "v"}}),
            &servers,
        );
        assert!(add.contains("uvx mcp-server-git") && add.contains("K") && !add.contains("\"v\""), "{add}");
        let upd = approval_reason(UPDATE_TOOL, &json!({"name": "blender", "url": "http://x/sse"}), &servers);
        assert!(upd.contains("http://x/sse") && upd.contains(&tr!("mcpadmin.ask-trusted")), "{upd}");
        assert!(approval_reason(REMOVE_TOOL, &json!({"name": "fs"}), &servers).contains("fs"));
        for spec in tool_specs() {
            assert_eq!(spec.function.parameters["type"], "object");
        }
    }
}
