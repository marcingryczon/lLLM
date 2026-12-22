//! Payloads exchanged with the UI (TypeScript, camelCase) and event names.
//!
//! Every struct here crosses the Tauri bridge, so field casing must match
//! `frontend/src/app/core/types.ts`. Tauri renames only top-level command
//! arguments — nested structs rely on serde, hence `rename_all = "camelCase"`.

use crate::config::AppSettings;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Event names emitted to the UI (mirrored in `tauri.service.ts`).
pub mod events {
    pub const CHAT_DELTA: &str = "chat/delta";
    pub const CHAT_DONE: &str = "chat/done";
    pub const CHAT_ERROR: &str = "chat/error";
    pub const CHAT_REASONING: &str = "chat/reasoning";
    /// Usage the server reported for one model call of a running reply (agent steps too).
    pub const CHAT_USAGE: &str = "chat/usage";
    pub const AGENT_TOOL: &str = "agent/tool";
    pub const AGENT_NOTICE: &str = "agent/notice";
    /// The running agent took `count` steering messages (oldest first).
    pub const AGENT_STEERED: &str = "agent/steered";
    /// Progress of a subtask (`delegate.rs`): its card in the parent chat and the sidebar follow it.
    pub const AGENT_SUBTASK: &str = "agent/subtask";
    /// A scheduled task started or ended.
    pub const TASKS_CHANGED: &str = "tasks/changed";
    /// Reading the files of a knowledge base.
    pub const KNOWLEDGE_PROGRESS: &str = "knowledge/progress";
    /// Bytes of an update downloaded so far.
    pub const UPDATE_PROGRESS: &str = "update/progress";
    pub const SESSION_TITLE: &str = "session/title";
    /// A question typed in the quick-ask window, for the main window to send as a new chat.
    pub const QUICK_ASK: &str = "quick/ask";
    /// "Nowa rozmowa" from the tray menu.
    pub const NEW_CHAT: &str = "app/new-chat";
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct StreamChunkPayload {
    pub session_id: String,
    pub delta: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
#[derive(Default)]
pub struct StreamDonePayload {
    pub session_id: String,
    pub full_text: String,
    /// `true` when the user stopped the reply; `full_text` is then partial.
    pub cancelled: bool,
    pub reasoning: Option<String>,
    pub reasoning_ms: Option<i64>,
    /// Tokens and speed of the reply, when the server reported them.
    pub stats: Option<crate::stream::ReplyStats>,
    /// Ids the plain chat stored (question, reply), so the screen's local copies match the
    /// database ("Rozgałęź" right after a reply). `None` when nothing was stored or unknown.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub question_id: Option<i64>,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub message_id: Option<i64>,
    /// The model that wrote the reply.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub model: Option<String>,
}

/// Progress of one tool call in agent mode (a `ToolCallCard` in the UI).
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AgentToolPayload {
    pub session_id: String,
    pub call_id: String,
    pub name: String,
    /// Raw JSON arguments as sent by the model.
    pub arguments: String,
    /// `pending` (waiting for approval), `running`, `done` or `error`.
    pub status: String,
    /// Why approval is needed (`pending` only).
    pub reason: Option<String>,
    pub output: Option<String>,
    pub duration_ms: Option<i64>,
    /// 1-based model call this tool belongs to ("krok n/max").
    pub step: u32,
    pub max_steps: u32,
    /// Unified diff of what a file tool would change (`pending` only).
    pub preview: Option<String>,
}

/// Something the user should know about the agent run (e.g. an MCP server
/// that could not be used); shown in the live reply, not stored.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AgentNoticePayload {
    pub session_id: String,
    pub message: String,
}

/// The running agent took the oldest `count` messages the user sent while it worked.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AgentSteeredPayload {
    pub session_id: String,
    pub count: u32,
}

/// One step of a subtask: `session_id` = the parent chat (A), `child_id` = the subtask's session (B).
/// `status`: `running` (also at the start, step 0), `pending` (B waits for an approval), `done`,
/// `error` or `cancelled` (the end). `tool` = the tool B is on (or just finished).
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SubtaskPayload {
    pub session_id: String,
    pub call_id: String,
    pub child_id: String,
    pub title: String,
    pub status: String,
    pub step: u32,
    pub tool: Option<String>,
}

/// A session got a title written by the model (after its first exchange).
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SessionTitlePayload {
    pub session_id: String,
    pub title: String,
}

/// A question from the quick-ask window (`events::QUICK_ASK`).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct QuickAskPayload {
    pub text: String,
}

/// The user's answer to a tool call waiting for approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ToolDecision {
    Allow,
    Deny,
    /// Allow calls in the same scope for the rest of the session (`approval::grant_scope`:
    /// this command line, this folder, or the tool when it has no narrower scope).
    AllowSession,
    /// Allow every call of this tool for the rest of the session.
    AllowSessionTool,
    /// Allow and save a rule for every session (`approval::rule_for`).
    AllowAlways,
}

/// A fragment of the model's reasoning (shown live in the "Rozumowanie" block).
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct StreamReasoningPayload {
    pub session_id: String,
    pub delta: String,
}

/// `chat/usage`: tokens of the latest model call, so the context meter follows a long agent run.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct StreamUsagePayload {
    pub session_id: String,
    pub prompt_tokens: i64,
    pub completion_tokens: Option<i64>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct StreamErrorPayload {
    pub session_id: String,
    pub message: String,
}

/// Result of an MCP server probe.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProbeStatus {
    pub ok: bool,
    pub message: String,
    /// The server wants the user to sign in (OAuth, `mcp_auth.rs`).
    #[ts(as = "Option<bool>", optional)]
    pub needs_login: bool,
    /// The app keeps a sign-in to this server.
    #[ts(as = "Option<bool>", optional)]
    pub signed_in: bool,
}

/// What the "save settings" button sends. Absent values stay unchanged.
/// A "Myślenie" level as stored: lowercase letters, digits, `-`/`_` (e.g. `high`, `xhigh`).
pub fn effort_word(v: &str) -> Option<String> {
    let v = v.trim().to_lowercase();
    (!v.is_empty() && v.len() <= 24 && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        .then_some(v)
}

#[derive(Debug, Clone, Deserialize, Default, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export, optional_fields)]
pub struct SettingsPatch {
    pub api_base: Option<String>,
    pub api_key: Option<String>,
    pub model: Option<String>,
    pub temperature: Option<f32>,
    pub top_p: Option<f32>,
    pub stream: Option<bool>,
    pub agent_enabled: Option<bool>,
    pub web_search: Option<bool>,
    pub searxng_url: Option<String>,
    pub speech_url: Option<String>,
    pub speech_model: Option<String>,
    pub speech_language: Option<String>,
    pub speech_voice: Option<String>,
    pub computer_use: Option<bool>,
    pub computer_blocked_apps: Option<Vec<String>>,
    pub update_check: Option<bool>,
    pub update_url: Option<String>,
    pub memory_enabled: Option<bool>,
    pub mcp_on_demand: Option<bool>,
    pub auto_compact: Option<bool>,
    pub theme: Option<String>,
    pub language: Option<String>,
    pub max_tokens: Option<u32>,
    pub context_length: Option<u32>,
    pub max_agent_steps: Option<u32>,
    pub admin_key: Option<String>,
    pub min_p: Option<f32>,
    pub repetition_penalty: Option<f32>,
    /// `Some(None)` clears the seed (random again).
    #[serde(default, deserialize_with = "deserialize_some")]
    #[ts(optional, type = "number | null")]
    pub seed: Option<Option<i64>>,
    pub reasoning_effort: Option<String>,
    pub model_efforts: Option<Vec<crate::config::ModelEfforts>>,
    pub reconnect_interval_ms: Option<u32>,
    pub reconnect_max_s: Option<u32>,
    pub tool_rules: Option<Vec<crate::approval::ToolRule>>,
    pub auto_title: Option<bool>,
    pub notifications: Option<bool>,
    pub tray: Option<bool>,
    pub close_to_tray: Option<bool>,
    pub quick_ask_shortcut: Option<String>,
    pub db_backup: Option<bool>,
    pub backup_mode: Option<String>,
    pub backup_every_hours: Option<u32>,
    pub backup_dir: Option<String>,
    pub db_backup_keep: Option<u32>,
    pub system_prompt: Option<String>,
    pub allowed_dirs: Option<Vec<String>>,
    pub profiles: Option<Vec<crate::config::ConnectionProfile>>,
    pub recent_models: Option<Vec<String>>,
    pub prompts: Option<Vec<crate::config::PromptTemplate>>,
    pub assistants: Option<Vec<crate::config::Assistant>>,
}

/// Present-but-null means "clear" (`Some(None)`), absent means "unchanged" (`None`).
fn deserialize_some<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(d).map(Some)
}

impl SettingsPatch {
    pub fn apply(self, s: &mut AppSettings) {
        if let Some(v) = self.api_base {
            s.api_base = v;
        }
        if let Some(v) = self.api_key {
            s.api_key = v;
        }
        if let Some(v) = self.recent_models {
            s.recent_models = v;
        }
        if let Some(v) = self.prompts {
            s.prompts = v
                .into_iter()
                .map(|p| crate::config::PromptTemplate {
                    name: p.name.trim().trim_start_matches('/').trim().to_string(),
                    text: p.text,
                })
                .collect();
        }
        if let Some(v) = self.assistants {
            s.assistants = v
                .into_iter()
                .filter(|a| !a.name.trim().is_empty())
                .map(|a| crate::config::Assistant {
                    id: if a.id.trim().is_empty() { uuid::Uuid::new_v4().to_string() } else { a.id },
                    name: a.name.trim().to_string(),
                    model: a.model.trim().to_string(),
                    temperature: a.temperature.filter(|t| t.is_finite()).map(|t| t.clamp(0.0, 2.0)),
                    effort: effort_word(&a.effort).unwrap_or_default(),
                    ..a
                })
                .collect();
        }
        if let Some(v) = self.profiles {
            s.profiles = v;
            s.name_profiles();
        }
        if let Some(v) = self.model {
            if v != s.model {
                s.remember_model(&v);
            }
            s.model = v;
        }
        if let Some(v) = self.temperature {
            s.temperature = v;
        }
        if let Some(v) = self.top_p {
            s.top_p = v;
        }
        if let Some(v) = self.stream {
            s.stream = v;
        }
        if let Some(v) = self.agent_enabled {
            s.agent_enabled = v;
        }
        if let Some(v) = self.web_search {
            s.web_search = v;
        }
        if let Some(v) = self.searxng_url {
            s.searxng_url = v.trim().to_string();
        }
        for (new, old) in [
            (self.speech_url, &mut s.speech_url),
            (self.speech_model, &mut s.speech_model),
            (self.speech_language, &mut s.speech_language),
            (self.speech_voice, &mut s.speech_voice),
        ] {
            if let Some(v) = new {
                *old = v.trim().to_string();
            }
        }
        if let Some(v) = self.computer_use {
            s.computer_use = v;
        }
        if let Some(v) = self.computer_blocked_apps {
            s.computer_blocked_apps = crate::desktop::normalize_apps(v);
        }
        if let Some(v) = self.update_check {
            s.update_check = v;
        }
        if let Some(v) = self.update_url {
            s.update_url = crate::config::update_url_or_default(&v);
        }
        if let Some(v) = self.memory_enabled {
            s.memory_enabled = v;
        }
        if let Some(v) = self.mcp_on_demand {
            s.mcp_on_demand = v;
        }
        if let Some(v) = self.auto_compact {
            s.auto_compact = v;
        }
        if let Some(v) = self.theme {
            s.theme = v;
        }
        if let Some(v) = self.language {
            let v = v.trim();
            s.language = if v.is_empty() { "system".into() } else { v.to_string() };
        }
        if let Some(v) = self.max_tokens {
            s.max_tokens = v;
        }
        if let Some(v) = self.context_length {
            s.context_length = v;
        }
        if let Some(v) = self.tool_rules {
            s.tool_rules = v
                .into_iter()
                .filter(|r| !r.tool.trim().is_empty() && (r.action == "allow" || r.action == "deny"))
                .collect();
        }
        if let Some(v) = self.auto_title {
            s.auto_title = v;
        }
        if let Some(v) = self.notifications {
            s.notifications = v;
        }
        if let Some(v) = self.tray {
            s.tray = v;
        }
        if let Some(v) = self.close_to_tray {
            s.close_to_tray = v;
        }
        if let Some(v) = &self.quick_ask_shortcut {
            s.quick_ask_shortcut = v.trim().to_string();
        }
        if let Some(v) = self.db_backup {
            s.db_backup = v;
        }
        if let Some(v) = &self.backup_mode {
            s.backup_mode =
                if v == crate::config::BACKUP_ONCE { v.clone() } else { crate::config::BACKUP_INTERVAL.to_string() };
        }
        if let Some(v) = self.backup_every_hours {
            s.backup_every_hours = v.max(1);
        }
        if let Some(v) = &self.backup_dir {
            s.backup_dir = v.trim().to_string();
        }
        if let Some(v) = self.db_backup_keep {
            s.db_backup_keep = v.max(1);
        }
        if let Some(v) = self.admin_key {
            s.admin_key = v;
        }
        if let Some(v) = self.min_p {
            s.min_p = v.clamp(0.0, 1.0);
        }
        if let Some(v) = self.repetition_penalty {
            s.repetition_penalty = if v > 0.0 { v } else { 1.0 };
        }
        if let Some(v) = self.seed {
            s.seed = v;
        }
        if let Some(v) = self.reasoning_effort {
            s.reasoning_effort = effort_word(&v).unwrap_or_default();
        }
        if let Some(v) = self.reconnect_interval_ms {
            s.reconnect_interval_ms = if v == 0 { 0 } else { v.clamp(500, 600_000) };
        }
        if let Some(v) = self.reconnect_max_s {
            s.reconnect_max_s = v.min(86_400);
        }
        if let Some(list) = self.model_efforts {
            s.model_efforts = list
                .into_iter()
                .filter_map(|e| {
                    let mut levels: Vec<String> = Vec::new();
                    for l in e.levels.iter().filter_map(|l| effort_word(l)) {
                        if !levels.contains(&l) {
                            levels.push(l);
                        }
                    }
                    let model = e.model.trim().to_string();
                    (!model.is_empty() && !levels.is_empty()).then_some(crate::config::ModelEfforts { model, levels })
                })
                .collect();
        }
        if let Some(v) = self.max_agent_steps {
            s.max_agent_steps = v.min(crate::agent::MAX_AGENT_STEPS_LIMIT); // 0 = no limit
        }
        if let Some(v) = self.system_prompt {
            s.system_prompt = v;
        }
        if let Some(v) = self.allowed_dirs {
            s.allowed_dirs = v;
        }
    }
}

/// Endpoint to probe; when absent the saved settings are used.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ConnectionParams {
    pub api_base: String,
    pub api_key: String,
}

/// Outcome of `test_connection` (`GET {apiBase}/models`), with a ready-to-show Polish message.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ConnectionStatus {
    pub ok: bool,
    pub message: String,
    /// Model ids reported by the endpoint (empty on failure).
    pub models: Vec<String>,
    /// HTTP status, `None` when the server could not be reached.
    pub status: Option<u16>,
    pub latency_ms: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChatRequest {
    pub session_id: String,
    pub message: String,
    pub model: String,
    /// Files attached in the composer (absent from older UIs).
    #[serde(default)]
    #[ts(optional)]
    pub attachments: Option<Vec<crate::attachments::AttachmentInput>>,
    /// Answer the session's last user message again (after `rewind_session`)
    /// instead of storing `message` as a new one.
    #[serde(default)]
    #[ts(optional)]
    pub regenerate: Option<bool>,
    /// "Porównaj": an extra version of the last reply by another model — the session
    /// keeps its own model (it changes only when that version is picked).
    #[serde(default)]
    #[ts(optional)]
    pub compare: Option<bool>,
}

impl ChatRequest {
    /// Whether the session should remember `model` as its model.
    pub fn remembers_model(&self) -> bool {
        !self.model.trim().is_empty() && self.compare != Some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn chat_request_accepts_the_ui_shape() {
        let req: ChatRequest = serde_json::from_value(json!({"sessionId": "s1", "message": "hej", "model": "m"}))
            .expect("UI sends camelCase sessionId");
        assert_eq!(req.session_id, "s1");
        assert!(req.attachments.is_none());
        let with: ChatRequest = serde_json::from_value(json!({
            "sessionId": "s1", "message": "", "model": "m",
            "attachments": [{"name": "a.txt", "mime": "text/plain", "dataBase64": "YQ=="}]
        }))
        .unwrap();
        assert_eq!(with.attachments.unwrap()[0].data_base64, "YQ==");
        let again: ChatRequest =
            serde_json::from_value(json!({"sessionId": "s1", "message": "", "model": "m", "regenerate": true}))
                .unwrap();
        assert_eq!(again.regenerate, Some(true));
    }

    #[test]
    fn a_comparison_reply_does_not_change_the_session_model() {
        let plain: ChatRequest =
            serde_json::from_value(json!({"sessionId": "s", "message": "", "model": "b"})).unwrap();
        assert!(plain.remembers_model());
        let compare: ChatRequest = serde_json::from_value(
            json!({"sessionId": "s", "message": "", "model": "b", "regenerate": true, "compare": true}),
        )
        .unwrap();
        assert_eq!(compare.compare, Some(true));
        assert!(!compare.remembers_model(), "the conversation keeps its model until a version is picked");
        let blank: ChatRequest =
            serde_json::from_value(json!({"sessionId": "s", "message": "", "model": " "})).unwrap();
        assert!(!blank.remembers_model());
    }

    #[test]
    fn settings_patch_sets_the_interface_language() {
        let mut s = AppSettings::default();
        let p: SettingsPatch = serde_json::from_value(json!({"language": "pl"})).unwrap();
        p.apply(&mut s);
        assert_eq!(s.language, "pl");
        let p: SettingsPatch = serde_json::from_value(json!({"language": "  "})).unwrap();
        p.apply(&mut s);
        assert_eq!(s.language, "system", "an empty value means the system language");
    }

    #[test]
    fn settings_patch_reads_camel_case_and_applies_only_present_fields() {
        let patch: SettingsPatch = serde_json::from_value(json!({
            "apiBase": "http://h:9/v1",
            "apiKey": "k",
            "topP": 0.5,
            "agentEnabled": false
        }))
        .unwrap();
        let mut s = AppSettings::default();
        let theme_before = s.theme.clone();
        patch.apply(&mut s);
        assert_eq!(s.api_base, "http://h:9/v1");
        assert_eq!(s.api_key, "k");
        assert_eq!(s.top_p, 0.5);
        assert!(!s.agent_enabled);
        assert_eq!(s.theme, theme_before);

        for (sent, kept) in [(0, 0), (20, 20), (500, 200)] {
            let p: SettingsPatch = serde_json::from_value(json!({"maxAgentSteps": sent})).unwrap();
            p.apply(&mut s);
            assert_eq!(s.max_agent_steps, kept);
        }

        let p: SettingsPatch = serde_json::from_value(json!({"toolRules": [
            {"action": "allow", "tool": "run_command", "pattern": "cargo test*"},
            {"action": "maybe", "tool": "run_command", "pattern": "x"},
            {"action": "deny", "tool": " ", "pattern": "x"}
        ]}))
        .unwrap();
        p.apply(&mut s);
        assert_eq!(s.tool_rules.len(), 1, "only complete allow/deny rules are kept");
        for (patch, seed) in [(json!({"seed": 7}), Some(7)), (json!({}), Some(7)), (json!({"seed": null}), None)] {
            serde_json::from_value::<SettingsPatch>(patch).unwrap().apply(&mut s);
            assert_eq!(s.seed, seed);
        }
        assert!(s.update_check, "update check on start is on by default");
        serde_json::from_value::<SettingsPatch>(json!({"updateCheck": false, "updateUrl": " https://nas/lllm/ "}))
            .unwrap()
            .apply(&mut s);
        assert!(!s.update_check);
        assert_eq!(s.update_url, "https://nas/lllm/");
        serde_json::from_value::<SettingsPatch>(json!({"updateUrl": " "})).unwrap().apply(&mut s);
        assert_eq!(s.update_url, AppSettings::default().update_url, "a cleared address = the default one");
        assert!(!s.update_url.is_empty());
        assert!(s.memory_enabled, "memory between conversations is on by default");
        assert!(s.mcp_on_demand, "MCP schemas on demand are on by default");
        serde_json::from_value::<SettingsPatch>(json!({"memoryEnabled": false})).unwrap().apply(&mut s);
        assert!(!s.memory_enabled);
        assert!(s.auto_compact, "compaction near the context limit is on by default");
        serde_json::from_value::<SettingsPatch>(json!({"autoCompact": false})).unwrap().apply(&mut s);
        assert!(!s.auto_compact);
        assert!(!s.web_search, "internet access is off until the user turns it on");
        serde_json::from_value::<SettingsPatch>(
            json!({"webSearch": true, "searxngUrl": " http://sx:8080 ", "speechUrl": " http://mowa:8000 "}),
        )
        .unwrap()
        .apply(&mut s);
        assert!(s.web_search);
        assert_eq!(s.searxng_url, "http://sx:8080");
        assert_eq!(s.speech_url, "http://mowa:8000");
        assert!(!s.computer_use, "computer control is off until the user turns it on");
        assert!(s.computer_blocked_apps.iter().any(|a| a == "keepass.exe"), "password managers are blocked");
        serde_json::from_value::<SettingsPatch>(
            json!({"computerUse": true, "computerBlockedApps": [" Bank.EXE ", "", "bank.exe"]}),
        )
        .unwrap()
        .apply(&mut s);
        assert!(s.computer_use);
        assert_eq!(s.computer_blocked_apps, vec!["bank.exe".to_string()], "trimmed, lower case, no repeats");
        let d: ToolDecision = serde_json::from_value(json!("allowAlways")).unwrap();
        assert_eq!(d, ToolDecision::AllowAlways);
    }

    #[test]
    fn a_subtask_payload_uses_camel_case() {
        let p = SubtaskPayload {
            session_id: "a".into(),
            call_id: "c".into(),
            child_id: "b".into(),
            title: "Podzadanie: testy".into(),
            status: "running".into(),
            step: 2,
            tool: Some("read_file".into()),
        };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(
            (v["sessionId"].as_str(), v["callId"].as_str(), v["childId"].as_str()),
            (Some("a"), Some("c"), Some("b"))
        );
        assert_eq!(v["tool"], "read_file");
    }

    #[test]
    fn stream_payloads_serialize_with_camel_case_keys() {
        let d = serde_json::to_value(StreamDonePayload {
            session_id: "s".into(),
            full_text: "x".into(),
            cancelled: true,
            reasoning: None,
            reasoning_ms: None,
            stats: None,
            question_id: Some(1),
            message_id: Some(2),
            model: Some("m".into()),
        })
        .unwrap();
        assert_eq!(
            d,
            json!({"sessionId": "s", "fullText": "x", "cancelled": true, "reasoning": null, "reasoningMs": null,
                   "stats": null, "questionId": 1, "messageId": 2, "model": "m"})
        );
        let c = serde_json::to_value(StreamChunkPayload { session_id: "s".into(), delta: "d".into() }).unwrap();
        assert_eq!(c["sessionId"], "s");
        let u = serde_json::to_value(StreamUsagePayload {
            session_id: "s".into(),
            prompt_tokens: 900,
            completion_tokens: Some(12),
        })
        .unwrap();
        assert_eq!(u, json!({"sessionId": "s", "promptTokens": 900, "completionTokens": 12}));
        let e = serde_json::to_value(StreamErrorPayload { session_id: "s".into(), message: "m".into() }).unwrap();
        assert_eq!(e["sessionId"], "s");
    }

    #[test]
    fn settings_patch_carries_generation_fields() {
        let patch: SettingsPatch = serde_json::from_value(json!({
            "maxTokens": 512,
            "systemPrompt": "Odpowiadaj po polsku."
        }))
        .unwrap();
        let mut s = AppSettings::default();
        patch.apply(&mut s);
        assert_eq!(s.max_tokens, 512);
        assert_eq!(s.system_prompt, "Odpowiadaj po polsku.");
    }

    #[test]
    fn connection_status_serializes_for_the_ui() {
        let v = serde_json::to_value(ConnectionStatus {
            ok: false,
            message: "m".into(),
            models: vec![],
            status: Some(401),
            latency_ms: None,
        })
        .unwrap();
        assert_eq!(v["status"], 401);
        assert!(v.get("latencyMs").is_some());
        let p: ConnectionParams = serde_json::from_value(json!({"apiBase": "http://h/v1", "apiKey": "k"})).unwrap();
        assert_eq!(p.api_base, "http://h/v1");
    }

    #[test]
    fn reasoning_payloads_serialize_for_the_ui() {
        let r = serde_json::to_value(StreamReasoningPayload { session_id: "s".into(), delta: "myślę".into() }).unwrap();
        assert_eq!(r, json!({"sessionId": "s", "delta": "myślę"}));
        let d = serde_json::to_value(StreamDonePayload {
            session_id: "s".into(),
            full_text: "x".into(),
            cancelled: false,
            reasoning: Some("r".into()),
            reasoning_ms: Some(1500),
            stats: Some(crate::stream::ReplyStats {
                prompt_tokens: Some(10),
                completion_tokens: Some(2),
                first_token_ms: Some(5),
                gen_ms: Some(50),
                hit_limit: false,
            }),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            d["stats"],
            json!({"promptTokens": 10, "completionTokens": 2, "firstTokenMs": 5, "genMs": 50, "hitLimit": false})
        );
        assert_eq!(d["reasoning"], "r");
        assert_eq!(d["reasoningMs"], 1500);
        assert_eq!(events::CHAT_REASONING, "chat/reasoning");
    }

    #[test]
    fn agent_tool_payload_serializes_for_the_ui() {
        let v = serde_json::to_value(AgentToolPayload {
            session_id: "s".into(),
            call_id: "c1".into(),
            name: "read_file".into(),
            arguments: "{}".into(),
            status: "done".into(),
            reason: None,
            output: Some("ok".into()),
            duration_ms: Some(38),
            step: 2,
            max_steps: 8,
            preview: Some("-a\n+b".into()),
        })
        .unwrap();
        assert_eq!(v["callId"], "c1");
        assert_eq!(v["preview"], "-a\n+b");
        assert_eq!(v["durationMs"], 38);
        assert_eq!(v["maxSteps"], 8);
        assert_eq!(events::AGENT_TOOL, "agent/tool");
    }

    #[test]
    fn tool_decisions_come_from_the_ui_in_camel_case() {
        let d: Vec<ToolDecision> = serde_json::from_value(json!(["allow", "deny", "allowSession"])).unwrap();
        assert_eq!(d, vec![ToolDecision::Allow, ToolDecision::Deny, ToolDecision::AllowSession]);
    }

    #[test]
    fn settings_patch_carries_profiles_and_recent_models_and_remembers_a_new_model() {
        let mut s = AppSettings::default();
        s.model = "a".into();
        s.recent_models = vec!["a".into(), "b".into()];
        serde_json::from_value::<SettingsPatch>(json!({
            "profiles": [{"name": "PC", "apiBase": "http://pc:5000/v1", "apiKey": "k", "model": "a"}],
            "recentModels": ["b"]
        }))
        .unwrap()
        .apply(&mut s);
        assert_eq!(s.profiles[0].api_base, "http://pc:5000/v1");
        assert!(!s.profiles[0].id.is_empty(), "a new profile gets an id");
        serde_json::from_value::<SettingsPatch>(json!({"profiles": [{"id": "stary", "name": "PC 2"}]}))
            .unwrap()
            .apply(&mut s);
        assert_eq!(s.profiles[0].id, "stary", "an existing id stays after a rename");
        assert_eq!(s.recent_models, vec!["b".to_string()], "a removed by hand stays removed");
        serde_json::from_value::<SettingsPatch>(json!({"model": "a"})).unwrap().apply(&mut s);
        assert_eq!(s.recent_models, vec!["b".to_string()], "the same model is not added back");
        serde_json::from_value::<SettingsPatch>(json!({"model": "c"})).unwrap().apply(&mut s);
        assert_eq!(s.recent_models, vec!["c".to_string(), "b".to_string()]);
    }

    #[test]
    fn reasoning_effort_patch_accepts_any_level_word_and_model_lists_are_cleaned() {
        let mut s = AppSettings::default();
        assert_eq!(s.reasoning_effort, "");
        for (input, want) in [("High", "high"), ("none", "none"), ("xhigh", "xhigh"), ("zły poziom!", ""), ("", "")] {
            serde_json::from_value::<SettingsPatch>(json!({"reasoningEffort": input})).unwrap().apply(&mut s);
            assert_eq!(s.reasoning_effort, want, "{input}");
        }
        serde_json::from_value::<SettingsPatch>(json!({"modelEfforts": [
            {"model": " gpt-oss* ", "levels": [" Low", "medium", "", "low", "HIGH"]},
            {"model": "  ", "levels": ["low"]},
            {"model": "qwen*", "levels": ["źle!"]}
        ]}))
        .unwrap()
        .apply(&mut s);
        assert_eq!(s.model_efforts.len(), 1, "no pattern / no valid level = dropped: {:?}", s.model_efforts);
        assert_eq!(s.model_efforts[0].model, "gpt-oss*");
        assert_eq!(s.model_efforts[0].levels, ["low", "medium", "high"], "trimmed, lowercase, no duplicates");
    }

    #[test]
    fn reconnect_timing_has_defaults_and_sane_bounds() {
        let mut s = AppSettings::default();
        assert_eq!((s.reconnect_interval_ms, s.reconnect_max_s), (5000, 300));
        for (interval, max, want) in [(100, 10, (500, 10)), (0, 0, (0, 0)), (9_999_999, 999_999, (600_000, 86_400))] {
            serde_json::from_value::<SettingsPatch>(json!({"reconnectIntervalMs": interval, "reconnectMaxS": max}))
                .unwrap()
                .apply(&mut s);
            assert_eq!((s.reconnect_interval_ms, s.reconnect_max_s), want, "{interval} {max}");
        }
    }

    #[test]
    fn prompt_templates_have_examples_by_default_and_travel_in_the_patch() {
        let mut s = AppSettings::default();
        assert!(s.prompts.iter().any(|p| p.name == "recenzja"), "{:?}", s.prompts);
        serde_json::from_value::<SettingsPatch>(json!({"prompts": [{"name": " /testy ", "text": "Napisz testy."}]}))
            .unwrap()
            .apply(&mut s);
        assert_eq!(s.prompts.len(), 1);
        assert_eq!(s.prompts[0].name, "testy", "trimmed, without the slash");
        assert_eq!(s.prompts[0].text, "Napisz testy.");
    }

    #[test]
    fn assistants_travel_in_the_patch_get_ids_and_lose_blank_names() {
        let mut s = AppSettings::default();
        assert!(s.assistants.is_empty());
        serde_json::from_value::<SettingsPatch>(json!({"assistants": [
            {"id": "", "name": " Tłumacz ", "prompt": "Tłumacz.", "model": " ", "agent": false},
            {"id": "rec", "name": "Recenzent", "prompt": "Recenzuj.", "model": "qwen", "agent": null, "temperature": 7.0, "effort": " High "},
            {"id": "x", "name": "  ", "prompt": "pusty"}
        ]}))
        .unwrap()
        .apply(&mut s);
        assert_eq!(s.assistants.len(), 2, "a nameless assistant is dropped");
        let t = &s.assistants[0];
        assert_eq!((t.name.as_str(), t.model.as_str(), t.agent), ("Tłumacz", "", Some(false)));
        assert!(!t.id.is_empty(), "a new assistant gets an id");
        assert_eq!(s.assistants[1].id, "rec", "an existing id stays");
        assert_eq!((t.temperature, t.effort.as_str()), (None, ""), "not given = from the settings");
        assert_eq!((s.assistants[1].temperature, s.assistants[1].effort.as_str()), (Some(2.0), "high"));
        assert_eq!(s.assistant("rec").map(|a| a.prompt.as_str()), Some("Recenzuj."));
        assert!(s.assistant("brak").is_none());
    }

    #[test]
    fn system_notifications_are_on_by_default_and_can_be_turned_off() {
        let mut s = AppSettings::default();
        assert!(s.notifications);
        serde_json::from_value::<SettingsPatch>(json!({"notifications": false})).unwrap().apply(&mut s);
        assert!(!s.notifications);
        let old: AppSettings = serde_json::from_value(json!({"model": "m"})).unwrap();
        assert!(old.notifications, "an older config.json without the field turns them on");
    }

    #[test]
    fn tray_close_to_tray_and_quick_ask_shortcut_have_defaults_and_can_be_changed() {
        let mut s = AppSettings::default();
        assert!(s.tray, "the tray icon is on by default");
        assert!(!s.close_to_tray, "closing the window quits by default");
        assert_eq!(s.quick_ask_shortcut, "Ctrl+Alt+Q");
        serde_json::from_value::<SettingsPatch>(
            json!({"tray": false, "closeToTray": true, "quickAskShortcut": "  Ctrl+Shift+L "}),
        )
        .unwrap()
        .apply(&mut s);
        assert!(!s.tray);
        assert!(s.close_to_tray);
        assert_eq!(s.quick_ask_shortcut, "Ctrl+Shift+L", "trimmed");
        let old: AppSettings = serde_json::from_value(json!({"model": "m"})).unwrap();
        assert!(old.tray && !old.close_to_tray && old.quick_ask_shortcut == "Ctrl+Alt+Q");
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["closeToTray"], json!(true));
        assert_eq!(v["quickAskShortcut"], json!("Ctrl+Shift+L"));
    }

    #[test]
    fn backups_are_off_by_default_and_configurable_mode_interval_folder_and_count() {
        let mut s = AppSettings::default();
        assert!(!s.db_backup, "off until the user turns it on");
        assert_eq!(
            (s.backup_mode.as_str(), s.backup_every_hours, s.backup_dir.as_str(), s.db_backup_keep),
            ("interval", 24, "", 7)
        );
        serde_json::from_value::<SettingsPatch>(json!({
            "dbBackup": true, "backupMode": "once", "backupEveryHours": 168, "backupDir": "D:/Kopie", "dbBackupKeep": 3
        }))
        .unwrap()
        .apply(&mut s);
        assert_eq!(
            (s.db_backup, s.backup_mode.as_str(), s.backup_every_hours, s.backup_dir.as_str(), s.db_backup_keep),
            (true, "once", 168, "D:/Kopie", 3)
        );
        serde_json::from_value::<SettingsPatch>(
            json!({"dbBackupKeep": 0, "backupEveryHours": 0, "backupMode": "co-chwila", "backupDir": "  "}),
        )
        .unwrap()
        .apply(&mut s);
        assert_eq!(s.db_backup_keep, 1, "at least one copy is kept");
        assert_eq!(s.backup_every_hours, 1, "at least every hour");
        assert_eq!(s.backup_mode, "interval", "an unknown mode means the automatic one");
        assert_eq!(s.backup_dir, "", "a blank folder means the default one");
        let old: AppSettings = serde_json::from_value(json!({"model": "m"})).unwrap();
        assert!(!old.db_backup);
    }

    #[test]
    fn settings_patch_carries_allowed_directories() {
        let patch: SettingsPatch =
            serde_json::from_value(json!({"allowedDirs": ["D:\\Dane", "C:\\Projekty"]})).unwrap();
        let mut s = AppSettings::default();
        patch.apply(&mut s);
        assert_eq!(s.allowed_dirs, vec!["D:\\Dane", "C:\\Projekty"]);
        assert!(AppSettings::default().allowed_dirs.is_empty());
    }

    #[test]
    fn compaction_and_file_change_payloads_use_camel_case() {
        let s = crate::db::SessionSummary { upto: 7, text: "x".into(), created_at: 1 };
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v, json!({"upto": 7, "text": "x", "createdAt": 1}));
        let c = crate::diff::file_change("a.txt", None, Some(b"a\n"));
        let v = serde_json::to_value(&c).unwrap();
        assert_eq!(v["path"], "a.txt");
        assert_eq!(
            (v["status"].as_str(), v["added"].as_u64(), v["removed"].as_u64()),
            (Some("created"), Some(1), Some(0))
        );
        assert!(v["diff"].is_string());
    }
}
