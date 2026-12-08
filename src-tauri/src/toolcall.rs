//! Tool calls from local models that do not follow the OpenAI format exactly:
//! calls written into the answer text (when the server does not parse the model's
//! own format) and arguments that are almost-JSON.

use crate::stream::ToolCall;
use serde_json::Value;

/// Calls written as text in `content`, for tools named in `known`.
/// Returns the text without the call blocks and the calls, or `None` when there are none.
/// Read: `<tool_call>{json}</tool_call>` (Hermes, Qwen), `<function=name><parameter=k>v</parameter></function>`
/// (Qwen3-Coder), `[TOOL_CALLS]` (Mistral) and an answer that is nothing but a call object (Llama).
pub fn extract_calls(content: &str, known: &[&str]) -> Option<(String, Vec<ToolCall>)> {
    let mut blocks: Vec<(usize, usize, ToolCall)> = Vec::new();
    tagged(content, "<tool_call>", "</tool_call>", &mut |body| call_in(body), &mut blocks);
    if blocks.is_empty() {
        tagged(content, "<function=", "</function>", &mut |body| xml_call(&format!("<function={body}")), &mut blocks);
    }
    if blocks.is_empty() {
        if let Some(at) = content.find("[TOOL_CALLS]") {
            let calls = mistral_calls(&content[at + "[TOOL_CALLS]".len()..]);
            blocks.extend(calls.into_iter().map(|c| (at, content.len(), c)));
        }
    }
    if blocks.is_empty() {
        if let Some(call) = repair_json(content).and_then(|v| call_from(&v)) {
            blocks.push((0, content.len(), call));
        }
    }
    blocks.retain(|(_, _, c)| known.contains(&c.name.as_str()));
    if blocks.is_empty() {
        return None;
    }
    let mut rest = String::new();
    let mut at = 0;
    for (start, end, _) in &blocks {
        if *start >= at {
            rest.push_str(&content[at..*start]);
            at = *end;
        }
    }
    rest.push_str(&content[at.min(content.len())..]);
    Some((rest.trim().to_string(), blocks.into_iter().map(|(_, _, c)| c).collect()))
}

/// Every `open … close` block (the last one may be unclosed) parsed by `parse`.
fn tagged(
    text: &str,
    open: &str,
    close: &str,
    parse: &mut dyn FnMut(&str) -> Option<ToolCall>,
    out: &mut Vec<(usize, usize, ToolCall)>,
) {
    let mut i = 0;
    while let Some(pos) = text[i..].find(open) {
        let start = i + pos;
        let body_start = start + open.len();
        let (body_end, end) = match text[body_start..].find(close) {
            Some(e) => (body_start + e, body_start + e + close.len()),
            None => {
                let next = text[body_start..].find(open).map_or(text.len(), |n| body_start + n);
                (next, next)
            }
        };
        if let Some(call) = parse(&text[body_start..body_end]) {
            out.push((start, end, call));
        }
        i = end.max(body_start);
    }
}

/// The body of a `<tool_call>` block: a JSON object or Qwen3-Coder XML.
fn call_in(body: &str) -> Option<ToolCall> {
    if body.contains("<function=") {
        return xml_call(body);
    }
    repair_json(body).and_then(|v| call_from(&v))
}

/// `{"name": …, "arguments"|"parameters": {…}}` (also nested under `function`).
fn call_from(v: &Value) -> Option<ToolCall> {
    let f = if v["function"].is_object() { &v["function"] } else { v };
    let name = f["name"].as_str()?.trim();
    let args = match f.get("arguments").or_else(|| f.get("parameters")) {
        None | Some(Value::Null) => Value::Object(Default::default()),
        Some(Value::String(s)) => repair_json(s)?,
        Some(o @ Value::Object(_)) => o.clone(),
        Some(_) => return None,
    };
    if name.is_empty() {
        return None;
    }
    Some(ToolCall { id: String::new(), name: name.to_string(), arguments: args.to_string() })
}

/// `<function=name><parameter=key>value</parameter>…</function>`.
fn xml_call(body: &str) -> Option<ToolCall> {
    let at = body.find("<function=")? + "<function=".len();
    let head_end = at + body[at..].find('>')?;
    let name = body[at..head_end].trim().to_string();
    let mut args = serde_json::Map::new();
    let mut rest = &body[head_end + 1..];
    while let Some(p) = rest.find("<parameter=") {
        let key_start = p + "<parameter=".len();
        let Some(key_end) = rest[key_start..].find('>').map(|k| key_start + k) else { break };
        let key = rest[key_start..key_end].trim().to_string();
        let after = &rest[key_end + 1..];
        let end = ["</parameter>", "<parameter=", "</function>"]
            .iter()
            .filter_map(|t| after.find(t))
            .min()
            .unwrap_or(after.len());
        let raw = after[..end].trim_matches(|c| c == '\n' || c == '\r');
        let value = match serde_json::from_str::<Value>(raw.trim()) {
            Ok(v) if !v.is_string() => v,
            _ => Value::String(raw.to_string()),
        };
        args.insert(key, value);
        rest = &after[end..];
        rest = rest.strip_prefix("</parameter>").unwrap_or(rest);
    }
    (!name.is_empty()).then(|| ToolCall { id: String::new(), name, arguments: Value::Object(args).to_string() })
}

/// After `[TOOL_CALLS]`: a JSON array of call objects, or `name[ARGS]{…}` (repeated).
fn mistral_calls(rest: &str) -> Vec<ToolCall> {
    let rest = rest.trim_start();
    if rest.starts_with('[') {
        let mut values = serde_json::Deserializer::from_str(rest).into_iter::<Value>();
        return match values.next() {
            Some(Ok(Value::Array(items))) => items.iter().filter_map(call_from).collect(),
            _ => Vec::new(),
        };
    }
    rest.split("[TOOL_CALLS]")
        .filter_map(|part| {
            let (name, args) = part.split_once("[ARGS]")?;
            let args = repair_json(args)?;
            Some(ToolCall { id: String::new(), name: name.trim().to_string(), arguments: args.to_string() })
        })
        .collect()
}

/// Arguments as a JSON object, repairing what models commonly get wrong: code fences,
/// trailing commas, single quotes, Python `True`/`False`/`None`, unquoted keys, raw
/// newlines in strings, a cut-off end and arguments encoded twice.
pub fn repair_json(raw: &str) -> Option<Value> {
    repair_depth(raw, 0)
}

fn repair_depth(raw: &str, depth: u8) -> Option<Value> {
    let text = strip_fence(raw.trim());
    if text.is_empty() {
        return Some(Value::Object(Default::default()));
    }
    let parsed = serde_json::from_str::<Value>(text)
        .ok()
        .or_else(|| text.starts_with('{').then(|| serde_json::from_str::<Value>(&normalize(text)).ok()).flatten())?;
    match parsed {
        Value::Object(_) => Some(parsed),
        Value::String(inner) if depth == 0 => repair_depth(&inner, 1),
        _ => None,
    }
}

/// Text inside a ```` ``` ```` fence (with or without a language), else the text.
fn strip_fence(text: &str) -> &str {
    let Some(body) = text.strip_prefix("```") else { return text };
    let body = body.split_once('\n').map_or("", |(_, b)| b);
    body.trim_end().strip_suffix("```").unwrap_or(body).trim()
}

/// Rewrites almost-JSON into JSON (see [`repair_json`]).
fn normalize(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 8);
    let mut closers: Vec<char> = Vec::new();
    let mut quote: Option<char> = None;
    let mut i = 0;
    let drop_trailing_comma = |out: &mut String| {
        let trimmed = out.trim_end().len();
        out.truncate(trimmed);
        if out.ends_with(',') {
            out.pop();
        }
    };
    while i < chars.len() {
        let c = chars[i];
        if let Some(q) = quote {
            match c {
                '\\' => {
                    match chars.get(i + 1) {
                        Some('\'') => out.push('\''),
                        Some(&n) => {
                            out.push('\\');
                            out.push(n);
                        }
                        None => {}
                    }
                    i += 1;
                }
                _ if c == q => {
                    out.push('"');
                    quote = None;
                }
                '"' => out.push_str("\\\""),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                _ => out.push(c),
            }
            i += 1;
            continue;
        }
        match c {
            '"' | '\'' => {
                quote = Some(c);
                out.push('"');
            }
            '{' => {
                closers.push('}');
                out.push(c);
            }
            '[' => {
                closers.push(']');
                out.push(c);
            }
            '}' | ']' => {
                drop_trailing_comma(&mut out);
                closers.pop();
                out.push(c);
            }
            _ if c.is_alphabetic() || c == '_' => {
                let start = i;
                while i < chars.len() && (chars[i].is_alphanumeric() || matches!(chars[i], '_' | '-' | '$')) {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                let next = chars[i..].iter().find(|c| !c.is_whitespace());
                match word.as_str() {
                    _ if next == Some(&':') => out.push_str(&format!("\"{word}\"")),
                    "True" | "true" => out.push_str("true"),
                    "False" | "false" => out.push_str("false"),
                    "None" | "null" => out.push_str("null"),
                    _ => out.push_str(&word),
                }
                continue;
            }
            _ => out.push(c),
        }
        i += 1;
    }
    if quote.is_some() {
        out.push('"');
    }
    drop_trailing_comma(&mut out);
    if out.ends_with(':') {
        out.push_str("null");
    }
    while let Some(c) = closers.pop() {
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const KNOWN: &[&str] = &["read_file", "get_local_time", "write_file"];

    fn args(call: &ToolCall) -> Value {
        serde_json::from_str(&call.arguments).unwrap()
    }

    #[test]
    fn hermes_style_tool_call_tags_are_read_from_the_text() {
        let text = "Sprawdzę plik.\n<tool_call>\n{\"name\": \"read_file\", \"arguments\": {\"path\": \"C:/a.txt\"}}\n</tool_call>";
        let (rest, calls) = extract_calls(text, KNOWN).unwrap();
        assert_eq!(rest, "Sprawdzę plik.");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "read_file");
        assert_eq!(args(&calls[0]), json!({"path": "C:/a.txt"}));
    }

    #[test]
    fn several_calls_an_unclosed_last_tag_and_parameters_instead_of_arguments() {
        let text = "<tool_call>{\"name\": \"get_local_time\", \"arguments\": {}}</tool_call>\n\
                    <tool_call>{\"name\": \"read_file\", \"parameters\": {\"path\": \"b\"}}";
        let (rest, calls) = extract_calls(text, KNOWN).unwrap();
        assert_eq!(rest, "");
        let names: Vec<_> = calls.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["get_local_time", "read_file"]);
        assert_eq!(args(&calls[1]), json!({"path": "b"}));
    }

    #[test]
    fn qwen_coder_xml_calls_are_read_with_typed_values() {
        let text = "<tool_call>\n<function=write_file>\n<parameter=path>\nC:/x.txt\n</parameter>\n\
                    <parameter=content>\nlinia 1\nlinia 2\n</parameter>\n<parameter=append>\ntrue\n</parameter>\n\
                    </function>\n</tool_call>";
        let (_, calls) = extract_calls(text, KNOWN).unwrap();
        assert_eq!(calls[0].name, "write_file");
        assert_eq!(args(&calls[0]), json!({"path": "C:/x.txt", "content": "linia 1\nlinia 2", "append": true}));
    }

    #[test]
    fn mistral_tool_calls_marker_is_read() {
        let text = "[TOOL_CALLS][{\"name\": \"read_file\", \"arguments\": {\"path\": \"a\"}}]";
        let (_, calls) = extract_calls(text, KNOWN).unwrap();
        assert_eq!(calls[0].name, "read_file");
        let text = "[TOOL_CALLS]read_file[ARGS]{\"path\": \"b\"}";
        let (_, calls) = extract_calls(text, KNOWN).unwrap();
        assert_eq!(args(&calls[0]), json!({"path": "b"}));
    }

    #[test]
    fn an_answer_that_is_only_a_call_object_counts_as_a_call() {
        let text = "```json\n{\"name\": \"get_local_time\", \"arguments\": {}}\n```";
        let (rest, calls) = extract_calls(text, KNOWN).unwrap();
        assert_eq!((rest.as_str(), calls[0].name.as_str()), ("", "get_local_time"));
    }

    #[test]
    fn ordinary_answers_and_unknown_tools_are_left_alone() {
        assert_eq!(extract_calls("Zwykła odpowiedź z {\"name\": \"read_file\"} w środku.", KNOWN), None);
        assert_eq!(extract_calls("<tool_call>{\"name\": \"format_disk\", \"arguments\": {}}</tool_call>", KNOWN), None);
        assert_eq!(extract_calls("Przykład JSON:\n```json\n{\"a\": 1}\n```", KNOWN), None);
    }

    #[test]
    fn valid_json_passes_through() {
        assert_eq!(repair_json("{\"path\": \"a\", \"n\": 2}"), Some(json!({"path": "a", "n": 2})));
        assert_eq!(repair_json("  "), Some(json!({})));
    }

    #[test]
    fn common_mistakes_are_repaired() {
        // Trailing comma, single quotes, Python literals.
        assert_eq!(
            repair_json("{'path': 'a', 'all': True, 'x': None,}"),
            Some(json!({"path": "a", "all": true, "x": null}))
        );
        // Unquoted keys, a code fence.
        assert_eq!(
            repair_json("```json\n{path: \"a\", lines: [1, 2,]}\n```"),
            Some(json!({"path": "a", "lines": [1, 2]}))
        );
        // Cut off at the end.
        assert_eq!(repair_json("{\"path\": \"a\", \"content\": \"abc"), Some(json!({"path": "a", "content": "abc"})));
        // Raw newlines and tabs inside a string.
        assert_eq!(repair_json("{\"content\": \"a\nb\tc\"}"), Some(json!({"content": "a\nb\tc"})));
        // Arguments encoded twice (a JSON string holding the object).
        assert_eq!(repair_json("\"{\\\"path\\\": \\\"a\\\"}\""), Some(json!({"path": "a"})));
        // An apostrophe inside a double-quoted string stays.
        assert_eq!(repair_json("{\"text\": \"it's\",}"), Some(json!({"text": "it's"})));
    }

    #[test]
    fn hopeless_text_is_not_turned_into_arguments() {
        assert_eq!(repair_json("przeczytaj plik a.txt"), None);
        assert_eq!(repair_json("[1, 2]"), None, "arguments must be an object");
    }
}
