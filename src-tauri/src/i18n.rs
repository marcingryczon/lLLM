//! Texts the backend shows (notifications, tray, errors, tool results) and sends to the model
//! (system notes), in the interface language. Translations: `locales/<code>.json` — flat keys,
//! `{name}` parameters, plurals as `key.one/.few/.many/.other` picked by `count`; `en.json` is the
//! reference and the fallback. Mirrors the frontend's `core/i18n` (same `language` setting).
//! A new language = `locales/<code>.json` + one line in [`LANGS`] (+ its rule in [`plural_form`]).

use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

type Dict = HashMap<String, String>;

/// Built-in translations; English first (the fallback).
const LANGS: &[(&str, &str)] =
    &[("en", include_str!("../locales/en.json")), ("pl", include_str!("../locales/pl.json"))];

/// Unit tests run in Polish (like the frontend's); the app sets the language at start.
const DEFAULT: usize = if cfg!(test) { 1 } else { 0 };

static CURRENT: AtomicUsize = AtomicUsize::new(DEFAULT);

thread_local! {
    /// Per-thread language for tests ([`with_language`]); `None` = [`CURRENT`].
    static OVERRIDE: Cell<Option<usize>> = const { Cell::new(None) };
}

fn dictionaries() -> &'static [Dict] {
    static DICTS: OnceLock<Vec<Dict>> = OnceLock::new();
    DICTS.get_or_init(|| {
        LANGS
            .iter()
            .map(|(code, json)| serde_json::from_str(json).unwrap_or_else(|e| panic!("{code}.json: {e}")))
            .collect()
    })
}

fn index_of(code: &str) -> Option<usize> {
    LANGS.iter().position(|(c, _)| *c == code)
}

fn current_index() -> usize {
    OVERRIDE.with(|o| o.get()).unwrap_or_else(|| CURRENT.load(Ordering::Relaxed))
}

/// Code of the language in use.
#[allow(dead_code, reason = "used by the date texts once the tools move to the translation files")]
pub fn current() -> &'static str {
    LANGS[current_index()].0
}

/// The language a `language` setting means: a known code, `"system"` = the Windows language
/// (`system` is its BCP 47 tag) when the app has it, anything else English.
fn resolve(setting: &str, system: Option<&str>) -> &'static str {
    let wanted = if setting == "system" {
        system.unwrap_or("").split(['-', '_']).next().unwrap_or("").to_lowercase()
    } else {
        setting.to_string()
    };
    LANGS[index_of(&wanted).unwrap_or(0)].0
}

/// Uses the `language` setting (`"system"` = Windows language, English when the app lacks it).
pub fn set_language(setting: &str) {
    let system = sys_locale::get_locale();
    let code = resolve(setting, system.as_deref());
    CURRENT.store(index_of(code).unwrap_or(0), Ordering::Relaxed);
}

/// Runs `f` with `code` as this thread's language (tests).
#[cfg(test)]
pub fn with_language<R>(code: &str, f: impl FnOnce() -> R) -> R {
    let before = OVERRIDE.with(|o| o.replace(index_of(code)));
    let result = f();
    OVERRIDE.with(|o| o.set(before));
    result
}

/// CLDR plural category of `n` in the language `code` (only the languages in [`LANGS`]).
fn plural_form(code: &str, n: i64) -> &'static str {
    let n = n.unsigned_abs();
    match code {
        "pl" if n == 1 => "one",
        "pl" if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) => "few",
        "pl" => "many",
        _ if n == 1 => "one",
        _ => "other",
    }
}

/// Text of `key` in `dict`, else in English; a plural key by its `count`.
fn lookup<'a>(code: &str, dict: &'a Dict, en: &'a Dict, key: &str, count: Option<i64>) -> Option<&'a str> {
    if let Some(n) = count {
        let form = plural_form(code, n);
        let english = plural_form("en", n);
        let found = dict
            .get(&format!("{key}.{form}"))
            .or_else(|| dict.get(&format!("{key}.other")))
            .or_else(|| en.get(&format!("{key}.{english}")))
            .or_else(|| en.get(&format!("{key}.other")));
        if let Some(text) = found {
            return Some(text);
        }
    }
    dict.get(key).or_else(|| en.get(key)).map(String::as_str)
}

fn fill(template: &str, params: &[(&str, String)]) -> String {
    let mut out = template.to_string();
    for (name, value) in params {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

fn translate(code: &str, dict: &Dict, en: &Dict, key: &str, params: &[(&str, &dyn Display)]) -> String {
    let params: Vec<(&str, String)> = params.iter().map(|(n, v)| (*n, v.to_string())).collect();
    let count = params.iter().find(|(n, _)| *n == "count").and_then(|(_, v)| v.parse().ok());
    match lookup(code, dict, en, key, count) {
        Some(template) => fill(template, &params),
        None => key.to_string(),
    }
}

/// Translated text of `key` with its `{name}` parameters filled in (the key itself when no
/// language has it). Use through [`tr!`](crate::tr).
pub fn text(key: &str, params: &[(&str, &dyn Display)]) -> String {
    let dicts = dictionaries();
    let i = current_index();
    translate(LANGS[i].0, &dicts[i], &dicts[0], key, params)
}

/// `tr!("key")`, `tr!("key", name = value, e)` (`e` = `e = e`): [`text`] with parameters.
#[macro_export]
macro_rules! tr {
    ($key:expr) => {
        $crate::i18n::text($key, &[])
    };
    ($key:expr, $($name:ident $(= $val:expr)?),+ $(,)?) => {
        $crate::i18n::text($key, &[$((stringify!($name), &$crate::__tr_arg!($name $(, $val)?) as &dyn ::std::fmt::Display)),+])
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __tr_arg {
    ($name:ident) => {
        $name
    };
    ($name:ident, $val:expr) => {
        $val
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLURAL_FORMS: [&str; 4] = ["one", "few", "many", "other"];

    fn dictionary(code: &str) -> &'static Dict {
        &dictionaries()[index_of(code).unwrap()]
    }

    fn params(text: &str) -> Vec<String> {
        let mut found: Vec<String> = text
            .split('{')
            .skip(1)
            .filter_map(|s| s.split_once('}').map(|(name, _)| name.to_string()))
            .filter(|name| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
            .collect();
        found.sort();
        found.dedup();
        found
    }

    fn base_of(key: &str) -> Option<&str> {
        key.rsplit_once('.').filter(|(_, f)| PLURAL_FORMS.contains(f)).map(|(b, _)| b)
    }

    #[test]
    fn unit_tests_run_in_polish() {
        assert_eq!(current(), "pl");
        assert_eq!(tr!("tray.quit"), "Zakończ");
    }

    #[test]
    fn english_and_parameters() {
        with_language("en", || {
            assert_eq!(current(), "en");
            assert_eq!(tr!("tray.quit"), "Quit");
            let title = "Plan";
            assert_eq!(tr!("sessions.branch-title", title), "Plan · branch");
            assert_eq!(tr!("sessions.branch-title", title = "X"), "X · branch");
        });
        assert_eq!(current(), "pl", "the override ends with the closure");
    }

    #[test]
    fn plurals_follow_the_language() {
        assert_eq!(tr!("mcp.tools", count = 1), "1 narzędzie");
        assert_eq!(tr!("mcp.tools", count = 3), "3 narzędzia");
        assert_eq!(tr!("mcp.tools", count = 5), "5 narzędzi");
        assert_eq!(tr!("mcp.tools", count = 22), "22 narzędzia");
        assert_eq!(tr!("mcp.tools", count = 12), "12 narzędzi");
        with_language("en", || {
            assert_eq!(tr!("mcp.tools", count = 1), "1 tool");
            assert_eq!(tr!("mcp.tools", count = 5), "5 tools");
        });
    }

    #[test]
    fn missing_texts_fall_back_to_english_then_the_key() {
        let en: Dict = [("a".to_string(), "Only in English {x}".to_string())].into();
        let pl = Dict::new();
        assert_eq!(translate("pl", &pl, &en, "a", &[("x", &7)]), "Only in English 7");
        assert_eq!(translate("pl", &pl, &en, "no.such-key", &[]), "no.such-key");
        assert_eq!(tr!("no.such-key"), "no.such-key");
    }

    #[test]
    fn language_setting_resolves_to_a_known_language() {
        assert_eq!(resolve("pl", None), "pl");
        assert_eq!(resolve("en", Some("pl-PL")), "en");
        assert_eq!(resolve("system", Some("pl-PL")), "pl");
        assert_eq!(resolve("system", Some("de-DE")), "en");
        assert_eq!(resolve("system", None), "en");
        assert_eq!(resolve("xx", None), "en", "an unknown code falls back to English");
    }

    #[test]
    fn every_language_has_the_keys_and_parameters_of_english() {
        let en = dictionary("en");
        for (code, _) in LANGS {
            let dict = dictionary(code);
            for (key, text) in en {
                if let Some(base) = base_of(key) {
                    let forms = dict.keys().filter(|k| base_of(k) == Some(base));
                    assert!(forms.count() > 0, "{code}.json lacks the plural {base}");
                    continue;
                }
                let other = dict.get(key).unwrap_or_else(|| panic!("{code}.json lacks {key}"));
                assert_eq!(params(other), params(text), "{code}.json: parameters of {key}");
            }
            for key in dict.keys() {
                let known =
                    en.contains_key(key) || base_of(key).is_some_and(|b| en.contains_key(&format!("{b}.other")));
                assert!(known, "{code}.json has {key}, which en.json lacks");
            }
        }
    }
}
