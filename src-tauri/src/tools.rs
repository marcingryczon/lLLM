//! Local "function-calling" tools usable in agent mode.
//!
//! Each tool is pure testable: `fn execute(name, args_json) -> Result<ToolOutcome, ToolError>`.
//! The agent layer wires the model's `tool_calls` into these.

/// A tool's output, in a form safe to feed back to the model.
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct ToolOutcome {
    pub ok: bool,
    pub message: String,
}

impl ToolOutcome {
    pub fn ok(message: impl Into<String>) -> Self {
        Self {
            ok: true,
            message: message.into(),
        }
    }
    pub fn err(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            message: message.into(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    #[error("unknown tool: {0}")]
    Unknown(String),
    #[error("invalid arguments: {0}")]
    BadArgs(String),
}

/// `ToolSpec`s advertised to the model (OpenAI function-calling schema).
pub fn tool_specs() -> Vec<crate::client::ToolSpec> {
    use crate::client::{ToolFunctionSpec, ToolSpec};
    vec![
        ToolSpec {
            r#type: "function".into(),
            function: ToolFunctionSpec {
                name: "get_local_time".into(),
                description: Some("Return the current local date and time (ISO 8601, 'now' resolved without a fixed UTC offset).".into()),
                parameters: serde_json::json!({ "type": "object", "properties": {} }),
            },
        },
        ToolSpec {
            r#type: "function".into(),
            function: ToolFunctionSpec {
                name: "list_directory".into(),
                description: Some("List files and directories in a path. Returns names, one per line, with size where known.".into()),
                parameters: serde_json::json!({
                    "type":"object",
                    "properties":{"path":{"type":"string","description":"Directory path to list."}},
                    "required":["path"]
                }),
            },
        },
        ToolSpec {
            r#type: "function".into(),
            function: ToolFunctionSpec {
                name: "read_file".into(),
                description: Some("Read a text file and return its content (truncated to a max number of characters).".into()),
                parameters: serde_json::json!({
                    "type":"object",
                    "properties":{
                        "path":{"type":"string"},
                        "max_chars":{"type":"integer","description":"Optional max chars to return.","default":20000}
                    },
                    "required":["path"]
                }),
            },
        },
    ]
}

/// Dispatch a tool by name.
pub fn execute(name: &str, args: &serde_json::Value) -> Result<ToolOutcome, ToolError> {
    match name {
        "get_local_time" => Ok(get_local_time(args)),
        "list_directory" => list_directory(args),
        "read_file" => read_file(args),
        other => Err(ToolError::Unknown(other.to_string())),
    }
}

fn get_local_time(_args: &serde_json::Value) -> ToolOutcome {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    ToolOutcome::ok(format_epoch_utc(now.as_secs()))
}

/// Epoch seconds -> `YYYY-MM-DDTHH:MM:SSZ` (UTC).
pub fn format_epoch_utc(secs: u64) -> String {
    let days = (secs as i64) / 86_400;
    let rem = secs % 86_400;
    let (hh, mm, ss) = (rem / 3600, (rem % 3600) / 60, rem % 60);

    // Hinnant's civil-from-days algorithm
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let y = if m <= 2 { y + 1 } else { y };

    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}

fn list_directory(args: &serde_json::Value) -> Result<ToolOutcome, ToolError> {
    let path = args
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or_else(|| ToolError::BadArgs("missing 'path'".into()))?;
    let rd = std::fs::read_dir(path).map_err(|e| ToolError::BadArgs(e.to_string()))?;
    let mut lines: Vec<String> = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let suffix = if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            "/".to_string()
        } else {
            String::new()
        };
        lines.push(format!("{name}{suffix}"));
    }
    lines.sort();
    Ok(ToolOutcome::ok(lines.join("\n")))
}

fn read_file(args: &serde_json::Value) -> Result<ToolOutcome, ToolError> {
    let path = args
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or_else(|| ToolError::BadArgs("missing 'path'".into()))?;
    let max = args
        .get("max_chars")
        .and_then(|v| v.as_u64())
        .unwrap_or(20_000) as usize;
    // Missing/unreadable file is a tool-level error (fed back to the model),
    // not an argument error.
    let content = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) => return Ok(ToolOutcome::err(format!("read failed: {e}"))),
    };
    if content.len() > max {
        let mut s = content.clone();
        s.truncate(max);
        Ok(ToolOutcome::ok(format!("{s}\n… (truncated)")))
    } else {
        Ok(ToolOutcome::ok(content))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;

    #[test]
    fn specs_advertise_exactly_the_executable_tools() {
        let specs = tool_specs();
        let names: Vec<_> = specs.iter().map(|s| s.function.name.clone()).collect();
        for name in ["get_local_time", "list_directory", "read_file"] {
            assert!(names.contains(&name.to_string()), "missing {name}");
        }
        assert_eq!(specs.len(), 3);
    }

    /// Strict servers (LM Studio) reject the whole request with 400 otherwise.
    #[test]
    fn every_tool_declares_an_object_schema() {
        for spec in tool_specs() {
            assert_eq!(spec.function.parameters["type"], "object", "{}", spec.function.name);
        }
    }

    #[test]
    fn unknown_tool_is_rejected() {
        let r = execute("self_destruct", &serde_json::json!({}));
        assert!(matches!(r, Err(ToolError::Unknown(_))));
    }

    #[test]
    fn local_time_returns_iso8601() {
        let out = execute("get_local_time", &serde_json::json!({})).unwrap();
        assert!(out.ok);
        assert_eq!(out.message.len(), 20, "ISO format: {}", out.message);
        assert!(out.message.ends_with('Z'));
    }

    #[test]
    fn epoch_format_known_values() {
        assert_eq!(format_epoch_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(
            format_epoch_utc(1_700_000_000),
            "2023-11-14T22:13:20Z"
        );
    }

    #[test]
    fn list_directory_marks_dirs() {
        let tmp = TempDir::new().unwrap();
        let d = tmp.path();
        std::fs::create_dir(d.join("sub")).unwrap();
        std::fs::File::create(d.join("a.txt")).unwrap();

        let out = execute("list_directory", &serde_json::json!({ "path": d.to_string_lossy() }))
            .unwrap();
        assert!(out.ok);
        assert!(out.message.contains("sub/"), "dirs must end with '/'");
        assert!(out.message.contains("a.txt"));
    }

    #[test]
    fn read_file_missing_is_not_ok() {
        let out = execute("read_file", &serde_json::json!({ "path": "/no/such/file/xyz" }))
            .unwrap();
        assert!(!out.ok);
    }

    #[test]
    fn read_file_truncates_large() {
        let tmp = TempDir::new().unwrap();
        let p = tmp.path().join("big.txt");
        let mut f = std::fs::File::create(&p).unwrap();
        f.write_all(&vec![b'x'; 50_000]).unwrap();

        let out = execute(
            "read_file",
            &serde_json::json!({ "path": p.to_string_lossy(), "max_chars": 100 }),
        )
        .unwrap();
        assert!(out.ok);
        assert!(out.message.ends_with("… (truncated)"), "must note truncation: {}", out.message.chars().rev().take(30).collect::<String>());
        assert!(out.message.len() <= 200, "returned too much: {} chars", out.message.len());
    }

    #[test]
    fn list_directory_requires_path() {
        let r = execute("list_directory", &serde_json::json!({}));
        assert!(matches!(r, Err(ToolError::BadArgs(_))));
    }
}
