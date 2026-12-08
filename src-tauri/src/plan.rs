//! The agent's plan: `update_plan` replaces the task list (steps with a state) that the chat shows
//! above the composer. Nothing is stored apart from the tool call itself — the UI reads the latest
//! `update_plan` arguments from the session's messages (`features/chat/plan.ts`).

use crate::client::{ToolFunctionSpec, ToolSpec};
use crate::tools::ToolOutcome;
use serde_json::{json, Value};

pub const PLAN_TOOL: &str = "update_plan";
/// Longest plan accepted.
pub const MAX_ITEMS: usize = 30;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanItem {
    pub text: String,
    /// `pending`, `in_progress` or `done`.
    pub status: &'static str,
}

/// The steps from `update_plan` arguments (local models vary the names a little).
pub fn parse(args: &Value) -> Result<Vec<PlanItem>, String> {
    let list = ["items", "steps", "plan"].iter().find_map(|k| args[k].as_array());
    let Some(list) = list.filter(|l| !l.is_empty()) else {
        return Err("Podaj listę kroków planu (items: [{text, status}]).".into());
    };
    if list.len() > MAX_ITEMS {
        return Err(format!("Plan może mieć najwyżej {MAX_ITEMS} kroków — połącz drobne kroki."));
    }
    list.iter()
        .map(|item| {
            let text = match item {
                Value::String(s) => s.as_str(),
                _ => ["text", "step", "title", "content"].iter().find_map(|k| item[k].as_str()).unwrap_or_default(),
            };
            let text = text.trim();
            if text.is_empty() {
                return Err("Każdy krok planu musi mieć treść (text).".to_string());
            }
            Ok(PlanItem { text: text.to_string(), status: status(item["status"].as_str().unwrap_or_default()) })
        })
        .collect()
}

fn status(raw: &str) -> &'static str {
    match raw.trim().to_lowercase().replace(['-', ' '], "_").as_str() {
        "done" | "completed" | "complete" | "finished" => "done",
        "in_progress" | "active" | "doing" | "current" | "running" => "in_progress",
        _ => "pending",
    }
}

pub fn tool_specs() -> Vec<ToolSpec> {
    vec![ToolSpec {
        r#type: "function".into(),
        function: ToolFunctionSpec {
            name: PLAN_TOOL.into(),
            description: Some(
                "Zapisuje plan pracy jako listę kroków, którą użytkownik widzi nad polem wiadomości. Użyj na początku \
                 zadania z kilkoma krokami, a potem po każdym ukończonym kroku wyślij całą listę ponownie z \
                 aktualnymi stanami (najwyżej jeden krok in_progress). Przed odpowiedzią końcową wyślij listę ostatni \
                 raz: wykonane kroki jako done, pominięte usuń. Do prostych pytań nie twórz planu."
                    .into(),
            ),
            parameters: json!({
                "type": "object",
                "properties": {
                    "items": {
                        "type": "array",
                        "description": "Wszystkie kroki planu, po kolei",
                        "items": {
                            "type": "object",
                            "properties": {
                                "text": { "type": "string", "description": "Krok, krótko (np. „Uruchom testy”)" },
                                "status": { "type": "string", "enum": ["pending", "in_progress", "done"] }
                            },
                            "required": ["text", "status"]
                        }
                    }
                },
                "required": ["items"]
            }),
        },
    }]
}

/// Checks the plan and tells the model where it stands.
pub fn execute(args: &Value) -> ToolOutcome {
    match parse(args) {
        Err(e) => ToolOutcome::err(e),
        Ok(items) => {
            let done = items.iter().filter(|i| i.status == "done").count();
            let mut text = format!("Plan zapisany: {done} z {} zrobione", items.len());
            match items.iter().find(|i| i.status == "in_progress") {
                Some(now) => text.push_str(&format!(". Teraz: {}.", now.text)),
                None if done == items.len() => text.push_str(" — wszystko zrobione."),
                None => text.push('.'),
            }
            ToolOutcome::ok(text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_and_their_states_are_read_tolerantly() {
        let items = parse(&json!({"items": [
            {"text": "Przeczytaj projekt", "status": "done"},
            {"step": "Dodaj walidację", "status": "in-progress"},
            {"title": "Uruchom testy", "status": "todo"},
            {"text": "Podsumuj", "status": "completed"},
            {"text": "Bez stanu"}
        ]}))
        .unwrap();
        let states: Vec<_> = items.iter().map(|i| i.status).collect();
        assert_eq!(states, ["done", "in_progress", "pending", "done", "pending"]);
        assert_eq!(items[1].text, "Dodaj walidację");
        assert_eq!(items[2].text, "Uruchom testy");
        // a bare list of strings is a plan with nothing done yet
        let bare = parse(&json!({"items": ["a", "b"]})).unwrap();
        assert_eq!(
            bare,
            [PlanItem { text: "a".into(), status: "pending" }, PlanItem { text: "b".into(), status: "pending" }]
        );
    }

    #[test]
    fn the_spec_asks_to_tick_off_the_steps_before_the_final_answer() {
        // Models left a plan at "0 of 5" after answering (the steps were never marked done).
        let spec = tool_specs().remove(0);
        let description = spec.function.description.unwrap();
        assert!(description.contains("Przed odpowiedzią końcową"), "{description}");
    }

    #[test]
    fn an_empty_or_too_long_plan_is_refused() {
        assert!(parse(&json!({})).is_err());
        assert!(parse(&json!({"items": []})).is_err());
        assert!(parse(&json!({"items": [{"text": "  "}]})).is_err(), "empty step");
        let long: Vec<_> = (0..=MAX_ITEMS).map(|i| json!({"text": format!("k{i}")})).collect();
        assert!(parse(&json!({ "items": long })).unwrap_err().contains(&MAX_ITEMS.to_string()));
    }

    #[test]
    fn the_result_tells_the_model_the_progress_and_the_current_step() {
        let ok = execute(&json!({"items": [
            {"text": "A", "status": "done"}, {"text": "B", "status": "in_progress"}, {"text": "C"}
        ]}));
        assert!(ok.ok);
        assert!(ok.message.contains("1 z 3") && ok.message.contains("Teraz: B"), "{}", ok.message);
        assert!(execute(&json!({"items": [{"text": "A", "status": "done"}]})).message.contains("wszystko zrobione"));
        assert!(!execute(&json!({})).ok);
    }

    #[test]
    fn the_spec_declares_object_parameters() {
        let specs = tool_specs();
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].function.name, PLAN_TOOL);
        assert_eq!(specs[0].function.parameters["type"], "object");
        assert_eq!(specs[0].function.parameters["properties"]["items"]["type"], "array");
    }
}
