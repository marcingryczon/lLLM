//! TabbyAPI extras: which model is loaded, loading/unloading models (admin key) and counting
//! tokens. Other servers answer these endpoints with 404 — reported as "not supported".

use crate::client::{normalize_api_base, OpenAiClient};
use crate::config::AppSettings;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The model panel's content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ServerModels {
    /// Model currently in memory (`None` when nothing is loaded).
    pub loaded: Option<String>,
    /// Models in the server's model folder.
    pub available: Vec<String>,
}

fn not_supported() -> String {
    tr!("tabby.not-supported")
}

fn url(settings: &AppSettings, path: &str) -> String {
    format!("{}/{path}", normalize_api_base(&settings.api_base))
}

/// Error text from a TabbyAPI/OpenAI error body, or the raw body.
fn error_text(status: u16, body: &str) -> String {
    let detail = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| {
            v["detail"]
                .as_str()
                .map(str::to_string)
                .or_else(|| v["error"]["message"].as_str().map(str::to_string))
                .or_else(|| v["detail"]["message"].as_str().map(str::to_string))
        })
        .unwrap_or_else(|| body.chars().take(200).collect());
    match status {
        401 | 403 => tr!("tabby.forbidden", status, detail),
        _ => tr!("tabby.status", status, detail),
    }
}

impl OpenAiClient {
    /// The loaded model and the models available on a TabbyAPI server.
    pub async fn server_models(&self, settings: &AppSettings) -> Result<ServerModels, String> {
        let list = self
            .http()
            .get(url(settings, "model/list"))
            .bearer_auth(&settings.api_key)
            .send()
            .await
            .map_err(|e| tr!("tabby.unreachable", e))?;
        if list.status().as_u16() == 404 {
            return Err(not_supported());
        }
        let status = list.status();
        let body = list.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(error_text(status.as_u16(), &body));
        }
        let parsed: serde_json::Value = serde_json::from_str(&body).map_err(|_| not_supported())?;
        let mut available: Vec<String> = parsed["data"]
            .as_array()
            .ok_or_else(not_supported)?
            .iter()
            .filter_map(|m| m["id"].as_str().map(str::to_string))
            .collect();
        available.sort();
        let loaded = match self.http().get(url(settings, "model")).bearer_auth(&settings.api_key).send().await {
            Ok(r) if r.status().is_success() => {
                r.json::<serde_json::Value>().await.ok().and_then(|v| v["id"].as_str().map(str::to_string))
            }
            _ => None,
        };
        Ok(ServerModels { loaded, available })
    }

    /// Loads a model (TabbyAPI admin endpoint). The server streams progress; this waits for the end.
    pub async fn load_model(&self, settings: &AppSettings, name: &str) -> Result<(), String> {
        self.admin_post(settings, "model/load", serde_json::json!({ "model_name": name })).await
    }

    /// Frees the server's memory (TabbyAPI admin endpoint).
    pub async fn unload_model(&self, settings: &AppSettings) -> Result<(), String> {
        self.admin_post(settings, "model/unload", serde_json::json!({})).await
    }

    async fn admin_post(&self, settings: &AppSettings, path: &str, body: serde_json::Value) -> Result<(), String> {
        let key = if settings.admin_key.is_empty() { &settings.api_key } else { &settings.admin_key };
        let res = self
            .http()
            .post(url(settings, path))
            .bearer_auth(key)
            .header("x-admin-key", key)
            .json(&body)
            .send()
            .await
            .map_err(|e| tr!("tabby.unreachable", e))?;
        let status = res.status();
        let text = res.text().await.unwrap_or_default();
        if status.as_u16() == 404 {
            return Err(not_supported());
        }
        if !status.is_success() {
            return Err(error_text(status.as_u16(), &text));
        }
        // Progress comes as SSE; a failure mid-way arrives as an error event.
        for line in text.lines() {
            let data = line.strip_prefix("data:").map(str::trim).unwrap_or(line.trim());
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(data) {
                if let Some(message) = crate::client::error_in(&v) {
                    return Err(tr!("tabby.load-failed", message));
                }
            }
        }
        Ok(())
    }

    /// Exact token count of `text` for the loaded model; `None` when the server cannot tell.
    pub async fn count_tokens(&self, settings: &AppSettings, text: &str) -> Option<u32> {
        let endpoint = url(settings, "token/encode");
        if self.known_missing(&endpoint) {
            return None;
        }
        let res = self
            .http()
            .post(&endpoint)
            .bearer_auth(&settings.api_key)
            .json(&serde_json::json!({ "text": text }))
            .timeout(crate::client::METADATA_TIMEOUT)
            .send()
            .await
            .ok()?;
        if !res.status().is_success() {
            // Servers without it (all but TabbyAPI) are not asked at every pause in typing.
            if matches!(res.status().as_u16(), 404 | 405 | 501) {
                self.mark_missing(&endpoint);
            }
            return None;
        }
        let v: serde_json::Value = res.json().await.ok()?;
        v["length"].as_u64().map(|n| n as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{body_partial_json, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn settings(server: &MockServer) -> AppSettings {
        AppSettings {
            api_base: format!("{}/v1", server.uri()),
            api_key: "api".into(),
            admin_key: "admin".into(),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn lists_the_loaded_and_available_models() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/model/list"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({"data": [{"id": "gemma"}, {"id": "Qwen"}]})),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/model"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"id": "Qwen"})))
            .mount(&server)
            .await;
        let m = OpenAiClient::new().server_models(&settings(&server)).await.unwrap();
        assert_eq!(m, ServerModels { loaded: Some("Qwen".into()), available: vec!["Qwen".into(), "gemma".into()] });
    }

    #[tokio::test]
    async fn other_servers_are_reported_as_not_supported() {
        let server = MockServer::start().await;
        let err = OpenAiClient::new().server_models(&settings(&server)).await.unwrap_err();
        assert!(err.contains("TabbyAPI"), "{err}");
        assert_eq!(OpenAiClient::new().count_tokens(&settings(&server), "x").await, None);
    }

    #[tokio::test]
    async fn loading_uses_the_admin_key_and_reports_stream_errors() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/model/load"))
            .and(header("x-admin-key", "admin"))
            .and(body_partial_json(serde_json::json!({"model_name": "gemma"})))
            .respond_with(ResponseTemplate::new(200).set_body_raw(
                "data: {\"status\":\"processing\"}\n\ndata: {\"status\":\"finished\"}\n\n",
                "text/event-stream",
            ))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/model/load"))
            .and(body_partial_json(serde_json::json!({"model_name": "zly"})))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_raw("data: {\"error\":{\"message\":\"Out of memory\"}}\n\n", "text/event-stream"),
            )
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/model/unload"))
            .respond_with(ResponseTemplate::new(403).set_body_json(serde_json::json!({"detail": "Invalid admin key"})))
            .mount(&server)
            .await;
        let c = OpenAiClient::new();
        let s = settings(&server);
        c.load_model(&s, "gemma").await.unwrap();
        assert!(c.load_model(&s, "zly").await.unwrap_err().contains("Out of memory"));
        let denied = c.unload_model(&s).await.unwrap_err();
        assert!(denied.contains("klucz administratora") && denied.contains("Invalid admin key"), "{denied}");
    }

    #[tokio::test]
    async fn tokens_are_counted_by_the_server() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/token/encode"))
            .and(body_partial_json(serde_json::json!({"text": "Ala ma kota"})))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({"tokens": [1, 2, 3, 4], "length": 4})),
            )
            .mount(&server)
            .await;
        assert_eq!(OpenAiClient::new().count_tokens(&settings(&server), "Ala ma kota").await, Some(4));
    }

    #[tokio::test]
    async fn a_server_that_cannot_count_is_not_asked_at_every_pause_in_typing() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/token/encode"))
            .respond_with(ResponseTemplate::new(404))
            .expect(1)
            .mount(&server)
            .await;
        let client = OpenAiClient::new();
        assert_eq!(client.count_tokens(&settings(&server), "a").await, None);
        assert_eq!(client.count_tokens(&settings(&server), "ab").await, None);
    }
}
