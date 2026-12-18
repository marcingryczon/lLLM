//! One description of what a model on a server can do, for the request builder and the UI: how
//! thinking is controlled (levels, an on/off switch, nothing to choose) and whether the stream
//! reports token counts. Each part says where it comes from, first match wins: the user's own
//! decision, then what was measured on this server, then the rule of the model's family, then the
//! default. The UI never recognizes model names itself (it asks `model_capabilities`).

use crate::client::Optional;
use crate::config::{AppSettings, ModelEfforts, DEFAULT_EFFORTS};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Where a part of the description comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Source {
    /// The user's own list (Ustawienia → Myślenie).
    User,
    /// Seen on this server: it refused the part.
    Measured,
    /// The rule of the model's family (`model_family`).
    Family,
    /// Nothing known: the generic request.
    Default,
}

/// How thinking is chosen in the mode menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Control {
    /// Graded levels (`reasoning_effort`).
    Levels,
    /// Only on or off (`none`, and `on` where the model is off by default).
    Switch,
    /// The model has one mode: nothing to choose.
    Fixed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Thinking {
    pub control: Control,
    /// What can be picked besides the model's own default ("auto"), as sent.
    pub levels: Vec<String>,
    pub source: Source,
}

/// Whether the server is asked for token counts at the end of the stream (`stream_options`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Support {
    pub supported: bool,
    pub source: Source,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModelCapabilities {
    pub thinking: Thinking,
    pub stream_usage: Support,
}

/// How thinking is chosen for `model`: the first of `lists` whose pattern matches (`*` = any text,
/// case ignored), else its family's rule, else [`DEFAULT_EFFORTS`].
pub fn thinking(lists: &[ModelEfforts], model: &str) -> Thinking {
    let own = lists.iter().find(|e| crate::approval::glob_match(&e.model.to_lowercase(), &model.to_lowercase(), false));
    let (levels, source): (Vec<String>, Source) = match (own, crate::model_family::family(model)) {
        (Some(e), _) => (e.levels.clone(), Source::User),
        (None, Some(f)) => (f.efforts().iter().map(|l| l.to_string()).collect(), Source::Family),
        (None, None) => (DEFAULT_EFFORTS.iter().map(|l| l.to_string()).collect(), Source::Default),
    };
    Thinking { control: control_of(&levels), levels, source }
}

/// Nothing to pick = one mode; only `none`/`on` = a switch; anything else = graded levels.
fn control_of(levels: &[String]) -> Control {
    if levels.is_empty() {
        Control::Fixed
    } else if levels.iter().all(|l| l == "none" || l == "on") {
        Control::Switch
    } else {
        Control::Levels
    }
}

/// The whole description of `model` with `settings` (`lists` = the "Myślenie" lists to use, the
/// saved ones or the ones being edited); `declined` tells what this server already refused.
pub fn describe(
    settings: &AppSettings,
    lists: Option<&[ModelEfforts]>,
    model: &str,
    declined: impl Fn(Optional) -> bool,
) -> ModelCapabilities {
    let usage_refused = declined(Optional::StreamOptions);
    ModelCapabilities {
        thinking: thinking(lists.unwrap_or(&settings.model_efforts), model),
        stream_usage: Support {
            supported: !usage_refused,
            source: if usage_refused { Source::Measured } else { Source::Default },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn levels(t: &Thinking) -> Vec<&str> {
        t.levels.iter().map(String::as_str).collect()
    }

    #[test]
    fn the_users_list_wins_then_the_family_then_the_default() {
        let lists = vec![ModelEfforts { model: "qwen4*".into(), levels: vec!["high".into()] }];
        let own = thinking(&lists, "Qwen4-35B-A3B");
        assert_eq!((levels(&own), own.source, own.control), (vec!["high"], Source::User, Control::Levels));
        let family = thinking(&[], "Qwen4-35B-A3B");
        assert_eq!((levels(&family), family.source), (vec!["none", "low", "high", "xhigh"], Source::Family));
        let other = thinking(&lists, "gpt-oss-20b");
        assert_eq!(
            (levels(&other), other.source, other.control),
            (DEFAULT_EFFORTS.to_vec(), Source::Default, Control::Levels)
        );
    }

    #[test]
    fn patterns_ignore_case_take_the_first_match_and_a_dot_is_only_a_dot() {
        // The cases the UI used to check in its own copy (`effort.spec.ts`).
        let lists = vec![
            ModelEfforts { model: "GPT-OSS*".into(), levels: vec!["low".into(), "medium".into(), "high".into()] },
            ModelEfforts { model: "*qwen*".into(), levels: vec!["none".into(), "high".into()] },
        ];
        assert_eq!(levels(&thinking(&lists, "gpt-oss-20b")), ["low", "medium", "high"]);
        assert_eq!(levels(&thinking(&lists, "Qwen3.8-27B")), ["none", "high"]);
        assert_eq!(thinking(&lists, "gemma-3").source, Source::Default);
        let dot = vec![ModelEfforts { model: "a.b".into(), levels: vec!["low".into()] }];
        assert_eq!(thinking(&dot, "axb").source, Source::Default);
        assert_eq!(thinking(&dot, "A.B").source, Source::User);
    }

    #[test]
    fn a_switch_and_a_single_mode_are_told_apart_from_levels() {
        let gemma = thinking(&[], "gemma-4-31b-it");
        assert_eq!((levels(&gemma), gemma.control), (vec!["none", "on"], Control::Switch));
        let hybrid = thinking(&[], "Qwen3.6-27B");
        assert_eq!((levels(&hybrid), hybrid.control), (vec!["none"], Control::Switch));
        let coder = thinking(&[], "Qwen3-Coder-30B-A3B-Instruct");
        assert_eq!((levels(&coder), coder.control), (Vec::<&str>::new(), Control::Fixed));
        let empty = thinking(&[ModelEfforts { model: "*".into(), levels: vec![] }], "x");
        assert_eq!((empty.control, empty.source), (Control::Fixed, Source::User), "the user said: nothing to pick");
    }

    #[test]
    fn the_request_builder_and_the_description_agree() {
        let mut s = AppSettings::default();
        s.model_efforts = vec![ModelEfforts { model: "gpt-oss*".into(), levels: vec!["low".into(), "xhigh".into()] }];
        for model in ["gpt-oss-120b", "Qwen4-35B", "gemma-4-12b", "Qwen3-Coder-30B", "llama-3.3"] {
            assert_eq!(
                crate::config::effort_levels_for(&s, model),
                thinking(&s.model_efforts, model).levels,
                "{model}"
            );
        }
    }

    #[test]
    fn lists_being_edited_replace_the_saved_ones_and_a_refused_usage_is_measured() {
        let mut s = AppSettings::default();
        s.model_efforts = vec![ModelEfforts { model: "*".into(), levels: vec!["low".into()] }];
        let editing = vec![ModelEfforts { model: "*".into(), levels: vec!["high".into()] }];
        let saved = describe(&s, None, "m", |_| false);
        assert_eq!(levels(&saved.thinking), ["low"]);
        assert_eq!(saved.stream_usage, Support { supported: true, source: Source::Default });
        let edited = describe(&s, Some(&editing), "m", |part| part == Optional::StreamOptions);
        assert_eq!(levels(&edited.thinking), ["high"]);
        assert_eq!(edited.stream_usage, Support { supported: false, source: Source::Measured });
    }

    #[test]
    fn the_description_crosses_the_bridge_in_camel_case() {
        let json = serde_json::to_value(describe(&AppSettings::default(), None, "gemma-4-12b", |_| false)).unwrap();
        assert_eq!(json["thinking"]["control"], "switch");
        assert_eq!(json["thinking"]["source"], "family");
        assert_eq!(json["streamUsage"]["supported"], true);
    }
}
