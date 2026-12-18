//! What lLLM knows about model families by their name, so it can ask them the way they were
//! trained, without changing anything for the others (`family` = `None` → the generic request).
//!
//! Qwen (3, 3.5, 3.6, 4): thinking is switched in the chat template (`enable_thinking`, and in
//! Qwen4 also `reasoning_effort` xhigh/high/low), Qwen recommends `top_k` 20 in every mode, and
//! in a tool loop the template expects the reasoning of the turns since the last question back
//! (`reasoning_content`) — the model then goes on with its own plan instead of thinking again,
//! and the server can reuse the prompt it already processed.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    /// Qwen3/3.5/3.6 with thinking switched on and off (`enable_thinking`).
    Qwen3Hybrid,
    /// Qwen3 models with one mode only: Coder, Instruct-2507, Thinking-2507.
    Qwen3,
    /// Qwen4: thinking graded by `reasoning_effort` (xhigh, high, low; none = off).
    Qwen4,
    /// Gemma 4: thinking is a switch in the template (`enable_thinking` true/false), no levels.
    Gemma4,
}

/// The family of `model` by its name on the server (`Qwen/Qwen3.6-27B`, `qwen4-35b-a3b-exl3`…).
pub fn family(model: &str) -> Option<Family> {
    let name = model.to_lowercase();
    if ["gemma-4", "gemma4", "gemma 4", "gemma_4"].iter().any(|g| name.contains(g)) {
        return Some(Family::Gemma4);
    }
    if name.contains("qwen4") {
        return Some(Family::Qwen4);
    }
    if !name.contains("qwen3") {
        return None;
    }
    let single_mode = ["coder", "2507", "instruct", "thinking"].iter().any(|w| name.contains(w));
    Some(if single_mode { Family::Qwen3 } else { Family::Qwen3Hybrid })
}

impl Family {
    /// The "Myślenie" levels this family understands ("" = the model's own default is always there).
    pub fn efforts(self) -> &'static [&'static str] {
        match self {
            Family::Qwen4 => &["none", "low", "high", "xhigh"],
            Family::Gemma4 => &["none", "on"],
            Family::Qwen3Hybrid => &["none"],
            Family::Qwen3 => &[],
        }
    }

    /// The level also goes into the chat template (servers that do not map `reasoning_effort`
    /// themselves: llama.cpp, TabbyAPI), and "none" is said both ways.
    pub fn effort_in_template(self) -> bool {
        self == Family::Qwen4
    }

    /// The template's own word for a level: Qwen4's template takes `xhigh`, `high`, `low` and
    /// `off` (anything else is a 400), so `none` becomes `off` and unknown levels stay out.
    pub fn template_effort(self, level: &str) -> Option<&'static str> {
        match (self, level) {
            (Family::Qwen4, "none") => Some("off"),
            (Family::Qwen4, "low") => Some("low"),
            (Family::Qwen4, "high") => Some("high"),
            (Family::Qwen4, "xhigh") => Some("xhigh"),
            _ => None,
        }
    }

    /// Thinking is only on or off, said in the template as a bool (`none` = off, `on` = on);
    /// no level's name is ever sent.
    pub fn thinking_switch(self) -> bool {
        self == Family::Gemma4
    }

    /// Sampling the family's authors recommend in every mode (Qwen; others keep their own).
    pub fn top_k(self) -> Option<u32> {
        (self != Family::Gemma4).then_some(20)
    }

    /// Reasoning of this reply's earlier steps goes back with them (`reasoning_content`).
    pub fn keeps_reasoning(self) -> bool {
        self != Family::Gemma4
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gemma4_is_known_by_its_name_and_older_gemma_is_not() {
        for name in ["gemma-4-31b-it", "google/gemma-4-12b", "Gemma4-12B", "gemma 4 27b"] {
            assert_eq!(family(name), Some(Family::Gemma4), "{name}");
        }
        for name in ["gemma-3-27b-it", "gemma3", "codegemma-7b"] {
            assert_eq!(family(name), None, "{name}");
        }
        assert_eq!(Family::Gemma4.efforts(), &["none", "on"]);
    }

    #[test]
    fn qwen_is_known_by_its_name_on_any_server() {
        for name in ["Qwen/Qwen3.6-35B-A3B", "qwen3.5-27b-exl3", "Qwen3-8B", "unsloth_Qwen3.6-27B-GGUF"] {
            assert_eq!(family(name), Some(Family::Qwen3Hybrid), "{name}");
        }
        for name in ["Qwen3-Coder-30B-A3B-Instruct", "Qwen3-235B-A22B-Instruct-2507", "qwen3-30b-a3b-thinking-2507"] {
            assert_eq!(family(name), Some(Family::Qwen3), "{name}");
        }
        assert_eq!(family("Qwen/Qwen4-35B-A3B"), Some(Family::Qwen4));
    }

    #[test]
    fn other_models_are_left_alone() {
        for name in ["gemma-3-27b-it", "gpt-oss-120b", "Llama-3.3-70B", "Qwen2.5-Coder-32B", "QwQ-32B", "deepseek-r1"] {
            assert_eq!(family(name), None, "{name}");
        }
    }

    #[test]
    fn qwen4_grades_thinking_and_qwen3_only_turns_it_off() {
        assert_eq!(Family::Qwen4.efforts(), ["none", "low", "high", "xhigh"]);
        assert_eq!(Family::Qwen3Hybrid.efforts(), ["none"]);
        assert!(Family::Qwen3.efforts().is_empty(), "one mode only: nothing to switch");
    }
}
