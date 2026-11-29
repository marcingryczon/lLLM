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
pub struct StreamDonePayload {
    pub session_id: String,
    pub full_text: String,
    /// `true` when the user stopped the reply; `full_text` is then partial.
    pub cancelled: bool,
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
#[ts(export)]
pub struct ProbeStatus {
    pub ok: bool,
    pub message: String,
}

/// What the "save settings" button sends. Absent values stay unchanged.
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
    pub theme: Option<String>,
}

impl SettingsPatch {
    pub fn apply(self, s: &mut AppSettings) {
        if let Some(v) = self.api_base {
            s.api_base = v;
        }
        if let Some(v) = self.api_key {
            s.api_key = v;
        }
        if let Some(v) = self.model {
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
        if let Some(v) = self.theme {
            s.theme = v;
        }
    }
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChatRequest {
    pub session_id: String,
    pub message: String,
    pub model: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn chat_request_accepts_the_ui_shape() {
        let req: ChatRequest =
            serde_json::from_value(json!({"sessionId": "s1", "message": "hej", "model": "m"}))
                .expect("UI sends camelCase sessionId");
        assert_eq!(req.session_id, "s1");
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
    }

    #[test]
    fn stream_payloads_serialize_with_camel_case_keys() {
        let d = serde_json::to_value(StreamDonePayload {
            session_id: "s".into(),
            full_text: "x".into(),
            cancelled: true,
        })
        .unwrap();
        assert_eq!(d, json!({"sessionId": "s", "fullText": "x", "cancelled": true}));
        let c = serde_json::to_value(StreamChunkPayload {
            session_id: "s".into(),
            delta: "d".into(),
        })
        .unwrap();
        assert_eq!(c["sessionId"], "s");
        let e = serde_json::to_value(StreamErrorPayload {
            session_id: "s".into(),
            message: "m".into(),
        })
        .unwrap();
        assert_eq!(e["sessionId"], "s");
    }
}
