//! Subtasks (mockup `Czat v18`): the agent of session A hands a task to a new session B with
//! the tool `delegate_task`. B runs its own agent with a clean context (system prompt, project,
//! the task), its whole work stays in B, and only its final answer comes back to A as the tool
//! result. B is read-only unless the call asks for `write` (which the user must approve), and B
//! never gets this tool itself (depth 1, no delegation loops).
//!
//! This module is pure: the tool's spec, its arguments, the result text and the executor wrapper
//! that routes the call to a closure. `commands::chat::run_subtask` does the Tauri side.

use crate::agent::ToolExecutor;
use crate::client::ToolSpec;
use crate::stream::ToolCall;
use crate::tools::{ToolError, ToolOutcome};
use serde_json::{json, Value};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub const TOOL: &str = "delegate_task";
/// Model calls a subtask may make (its own limit, whatever the settings say).
pub const MAX_STEPS: u32 = 30;
/// Characters of B's answer that go back to A.
pub const RESULT_LIMIT: usize = 8000;
/// A title made from the task is cut to this many characters.
const TITLE_CHARS: usize = 60;
/// The result of a subtask the user stopped starts with this (the UI tells it by the mark,
/// whatever the language; mirrored by `features/chat/subtask.ts`).
pub const CANCELLED_MARK: &str = "⏹";

/// The arguments of one `delegate_task` call.
#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub task: String,
    pub title: String,
    /// B may change files and run commands (asks the user first).
    pub write: bool,
}

pub fn spec() -> ToolSpec {
    ToolSpec {
        r#type: "function".into(),
        function: crate::client::ToolFunctionSpec {
            name: TOOL.into(),
            description: Some(
                "Zleca samodzielne podzadanie osobnej rozmowie (podagentowi) i czeka na jego wynik. \
                 Użyj, gdy zadanie wymaga przeczytania wielu plików albo długich poszukiwań, a potrzebujesz tylko \
                 wniosków — podagent zaczyna z czystym kontekstem, więc opisz zadanie kompletnie (cel, pliki, czego \
                 oczekujesz w odpowiedzi). Domyślnie podagent tylko czyta; write: true pozwala mu zmieniać pliki \
                 i uruchamiać polecenia (użytkownik musi się zgodzić). Wynik to końcowa odpowiedź podagenta."
                    .into(),
            ),
            parameters: json!({
                "type": "object",
                "properties": {
                    "task": { "type": "string", "description": "Pełny opis zadania dla podagenta." },
                    "title": { "type": "string", "description": "Krótki tytuł podzadania (kilka słów)." },
                    "write": { "type": "boolean", "description": "Czy podagent może zmieniać pliki i uruchamiać polecenia (domyślnie false)." }
                },
                "required": ["task"]
            }),
        },
    }
}

/// Reads the call's arguments; a missing task is an error the model can fix.
pub fn parse(args: &Value) -> Result<Task, String> {
    let task = args["task"].as_str().map(str::trim).filter(|t| !t.is_empty()).ok_or_else(|| {
        "Brak opisu zadania: wywołaj delegate_task z argumentem task (pełny opis tego, co ma zrobić podagent)."
            .to_string()
    })?;
    let title = args["title"]
        .as_str()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| task.lines().next().unwrap_or(task));
    let write = match &args["write"] {
        Value::Bool(b) => *b,
        Value::String(s) => s.eq_ignore_ascii_case("true"),
        _ => false,
    };
    Ok(Task { task: task.to_string(), title: cut(title, TITLE_CHARS), write })
}

fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max - 1).collect();
    out = out.trim_end().to_string();
    out.push('…');
    out
}

/// The session title of a subtask.
pub fn session_title(task: &Task) -> String {
    tr!("subtask.session-title", title = task.title)
}

/// What A gets back: B's answer (cut to `RESULT_LIMIT`), or why there is none.
pub fn result(task: &Task, answer: &str, cancelled: bool) -> ToolOutcome {
    if cancelled {
        return ToolOutcome::err(format!("{CANCELLED_MARK} {}", tr!("subtask.stopped", title = task.title)));
    }
    let answer = answer.trim();
    if answer.is_empty() {
        return ToolOutcome::err(format!("Podzadanie „{}” zakończyło się bez odpowiedzi.", task.title));
    }
    let body = if answer.chars().count() > RESULT_LIMIT {
        format!(
            "{}\n\n[Wynik przycięty do {RESULT_LIMIT} znaków — całość jest w rozmowie podzadania.]",
            answer.chars().take(RESULT_LIMIT).collect::<String>()
        )
    } else {
        answer.to_string()
    };
    ToolOutcome::ok(format!("Wynik podzadania „{}”:\n\n{body}", task.title))
}

/// Runs one `delegate_task` call (the call, its parsed arguments) and returns its result.
pub type DelegateFn = Arc<dyn Fn(ToolCall, Value) -> Pin<Box<dyn Future<Output = ToolOutcome> + Send>> + Send + Sync>;

/// Tools of session A plus `delegate_task` (when `delegate` is set) routed to the closure.
pub struct Delegating<E> {
    inner: E,
    delegate: Option<DelegateFn>,
}

impl<E> Delegating<E> {
    pub fn new(inner: E, delegate: Option<DelegateFn>) -> Self {
        Self { inner, delegate }
    }
}

impl<E: ToolExecutor> ToolExecutor for Delegating<E> {
    fn specs(&self) -> Vec<ToolSpec> {
        let mut specs = self.inner.specs();
        if self.delegate.is_some() {
            specs.push(spec());
        }
        specs
    }

    async fn exec(&self, name: &str, args: &Value) -> Result<ToolOutcome, ToolError> {
        self.inner.exec(name, args).await
    }

    async fn exec_call(&self, call: &ToolCall, args: &Value) -> Result<ToolOutcome, ToolError> {
        match (&self.delegate, call.name.as_str()) {
            (Some(delegate), TOOL) => Ok(delegate(call.clone(), args.clone()).await),
            _ => self.inner.exec_call(call, args).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn the_task_is_required_and_the_title_defaults_to_its_first_line() {
        assert!(parse(&json!({})).is_err());
        assert!(parse(&json!({ "task": "   " })).is_err());
        let t = parse(&json!({ "task": "Przejrzyj testy w src/orders\ni wypisz braki" })).unwrap();
        assert_eq!(t.title, "Przejrzyj testy w src/orders");
        assert!(!t.write, "read-only unless asked");
        let t = parse(&json!({ "task": "x", "title": " Testy ", "write": true })).unwrap();
        assert_eq!((t.title.as_str(), t.write), ("Testy", true));
        assert!(parse(&json!({ "task": "x", "write": "true" })).unwrap().write, "a string from a small model");
        let long = parse(&json!({ "task": "a".repeat(200) })).unwrap();
        assert_eq!(long.title.chars().count(), TITLE_CHARS);
        assert!(long.title.ends_with('…'));
        assert_eq!(session_title(&t), "Podzadanie: Testy");
    }

    #[test]
    fn the_result_carries_the_answer_cut_to_the_limit_or_says_why_there_is_none() {
        let t = parse(&json!({ "task": "x", "title": "Testy" })).unwrap();
        let ok = result(&t, "  Brakuje 3 przypadków.  ", false);
        assert!(ok.ok);
        assert_eq!(ok.message, "Wynik podzadania „Testy”:\n\nBrakuje 3 przypadków.");
        let long = result(&t, &"ż".repeat(RESULT_LIMIT + 10), false);
        assert!(long.message.contains("przycięty"));
        assert_eq!(long.message.matches('ż').count(), RESULT_LIMIT);
        assert!(!result(&t, "", false).ok);
        let stopped = result(&t, "pół", true);
        assert!(!stopped.ok && stopped.message.contains("przerwane"));
        assert!(stopped.message.starts_with(CANCELLED_MARK), "the UI tells a stopped subtask by this mark");
        let en = crate::i18n::with_language("en", || result(&t, "", true).message);
        assert!(en.starts_with(CANCELLED_MARK) && en.contains("stopped"), "{en}");
    }

    #[test]
    fn the_spec_declares_an_object_with_a_required_task() {
        let s = spec();
        assert_eq!(s.function.name, TOOL);
        assert_eq!(s.function.parameters["type"], "object");
        assert_eq!(s.function.parameters["required"], json!(["task"]));
    }

    struct Inner(Mutex<Vec<String>>);
    impl ToolExecutor for Inner {
        fn specs(&self) -> Vec<ToolSpec> {
            vec![crate::tools::tool_specs().remove(0)]
        }
        async fn exec(&self, name: &str, _args: &Value) -> Result<ToolOutcome, ToolError> {
            self.0.lock().unwrap().push(name.into());
            Ok(ToolOutcome::ok("inner"))
        }
    }

    fn call(name: &str) -> ToolCall {
        ToolCall { id: "c1".into(), name: name.into(), arguments: "{}".into() }
    }

    #[tokio::test]
    async fn the_wrapper_offers_the_tool_only_with_a_delegate_and_routes_its_calls() {
        let plain = Delegating::new(Inner(Mutex::default()), None);
        assert!(!plain.specs().iter().any(|s| s.function.name == TOOL));
        assert_eq!(plain.exec_call(&call(TOOL), &json!({})).await.unwrap().message, "inner");

        let seen = Arc::new(Mutex::new(Vec::new()));
        let delegate: DelegateFn = {
            let seen = seen.clone();
            Arc::new(move |call: ToolCall, args: Value| {
                seen.lock().unwrap().push((call.id, args));
                Box::pin(async { ToolOutcome::ok("z B") })
            })
        };
        let tools = Delegating::new(Inner(Mutex::default()), Some(delegate));
        assert_eq!(tools.specs().last().unwrap().function.name, TOOL);
        let out = tools.exec_call(&call(TOOL), &json!({ "task": "t" })).await.unwrap();
        assert_eq!(out.message, "z B");
        assert_eq!(seen.lock().unwrap()[0], ("c1".to_string(), json!({ "task": "t" })));
        assert_eq!(tools.exec_call(&call("read_file"), &json!({})).await.unwrap().message, "inner");
        assert_eq!(tools.inner.0.lock().unwrap().as_slice(), ["read_file"]);
    }
}
