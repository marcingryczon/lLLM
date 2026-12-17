use crate::config::AppSettings;
use crate::ipc::ConnectionStatus;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    #[serde(default)]
    pub object: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelList {
    #[serde(default)]
    pub data: Vec<ModelInfo>,
}

/// A single chat message in the OpenAI wire form.
/// With `images` the content is sent as parts (`text` + `image_url`), the vision format.
#[derive(Debug, Clone, PartialEq, Deserialize, Default)]
pub struct ChatMessage {
    pub role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// Image `data:` URLs attached to a user message.
    #[serde(skip)]
    pub images: Vec<String>,
}

impl Serialize for ChatMessage {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Wire<'a> {
            role: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            content: Option<serde_json::Value>,
            #[serde(skip_serializing_if = "Option::is_none")]
            name: &'a Option<String>,
            #[serde(skip_serializing_if = "Option::is_none")]
            tool_calls: &'a Option<serde_json::Value>,
            #[serde(skip_serializing_if = "Option::is_none")]
            tool_call_id: &'a Option<String>,
        }
        let content = if self.images.is_empty() {
            self.content.clone().map(serde_json::Value::String)
        } else {
            let mut parts = Vec::new();
            if let Some(text) = self.content.as_deref().filter(|t| !t.is_empty()) {
                parts.push(serde_json::json!({"type": "text", "text": text}));
            }
            for url in &self.images {
                parts.push(serde_json::json!({"type": "image_url", "image_url": {"url": url}}));
            }
            Some(serde_json::Value::Array(parts))
        };
        Wire {
            role: &self.role,
            content,
            name: &self.name,
            tool_calls: &self.tool_calls,
            tool_call_id: &self.tool_call_id,
        }
        .serialize(serializer)
    }
}

impl ChatMessage {
    pub fn user(content: &str) -> Self {
        Self {
            role: "user".into(),
            content: Some(content.to_string()),
            name: None,
            tool_calls: None,
            tool_call_id: None,
            images: Vec::new(),
        }
    }

    pub fn assistant(content: &str) -> Self {
        Self {
            role: "assistant".into(),
            content: Some(content.to_string()),
            name: None,
            tool_calls: None,
            tool_call_id: None,
            images: Vec::new(),
        }
    }
}

/// Body sent to `/v1/chat/completions`.
#[derive(Debug, Clone, Serialize, Default)]
pub struct ChatCompletionRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    pub stream: bool,
    pub temperature: f32,
    pub top_p: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<ToolSpec>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<serde_json::Value>,
    /// `{"include_usage": true}`: token counts in the last chunk.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream_options: Option<serde_json::Value>,
    /// Extra samplers (TabbyAPI, vLLM, llama.cpp); sent only when set in the settings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_p: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repetition_penalty: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed: Option<i64>,
    /// "low" / "medium" / "high" (gpt-oss, vLLM, LM Studio, Ollama, llama.cpp); only when chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    /// `{"enable_thinking": false}` for hybrid models (Qwen3 …) when thinking is turned off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_template_kwargs: Option<serde_json::Value>,
}

impl ChatCompletionRequest {
    /// Adds the optional samplers from the settings (off values are left out).
    pub fn with_sampling(mut self, s: &AppSettings) -> Self {
        self.min_p = (s.min_p > 0.0).then_some(s.min_p);
        self.repetition_penalty = ((s.repetition_penalty - 1.0).abs() > f32::EPSILON && s.repetition_penalty > 0.0)
            .then_some(s.repetition_penalty);
        self.seed = s.seed;
        // Only a level the model offers (its own list from the settings, or the defaults).
        let effort = s.reasoning_effort.as_str();
        if !effort.is_empty() && crate::config::effort_levels_for(s, &self.model).iter().any(|l| l == effort) {
            if effort == "none" {
                self.chat_template_kwargs = Some(serde_json::json!({"enable_thinking": false}));
            } else {
                self.reasoning_effort = Some(effort.to_string());
            }
        }
        self
    }
}

/// Asks the server for token counts at the end of the stream.
pub fn usage_option() -> Option<serde_json::Value> {
    Some(serde_json::json!({"include_usage": true}))
}

/// Function definition as sent to the API.
#[derive(Debug, Clone, Serialize)]
pub struct ToolSpec {
    pub r#type: String,
    pub function: ToolFunctionSpec,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolFunctionSpec {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub parameters: serde_json::Value,
}

pub struct OpenAiClient {
    http: reqwest::Client,
}

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("{}", http_error(.0))]
    Http(#[from] reqwest::Error),
    /// `body` is what the server sent; the text shown is taken out of it.
    #[error("{}", api_error(*.status, .body))]
    Api { status: u16, body: String },
    #[error("{0}")]
    Config(String),
}

/// Why there was no answer at all, for the user.
fn http_error(e: &reqwest::Error) -> String {
    let base = e.url().map_or_else(String::new, |u| u.origin().ascii_serialization());
    if e.is_connect() || e.is_timeout() {
        tr!("client.unreachable", base)
    } else {
        log::warn!("request failed: {e:?}");
        tr!("client.request-failed", base)
    }
}

/// Longest server message shown in the chat.
const ERROR_CHARS: usize = 400;

/// An error status with the server's explanation: the message of a JSON body, the title of an
/// HTML page (a proxy's "502 Bad Gateway"), or short plain text.
fn api_error(status: u16, body: &str) -> String {
    let body = body.trim();
    let message = match serde_json::from_str::<serde_json::Value>(body) {
        Ok(v) => error_in(&v).or_else(|| {
            // FastAPI (`detail`) and plain `{"message": …}`
            [&v["detail"], &v["message"]].iter().find_map(|m| m.as_str()).map(str::to_string)
        }),
        Err(_) if body.starts_with('<') => html_title(body),
        Err(_) => Some(body.to_string()),
    };
    let message = message.map(|m| m.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|m| !m.is_empty());
    let shown = match message {
        Some(m) if m.chars().count() > ERROR_CHARS => format!("{}…", m.chars().take(ERROR_CHARS).collect::<String>()),
        Some(m) => m,
        None if matches!(status, 401 | 403) => return tr!("client.key-refused", status),
        None => return tr!("client.status", status),
    };
    match status {
        401 | 403 => format!("{} ({shown})", tr!("client.key-refused", status)),
        _ => tr!("client.status-message", status, message = shown),
    }
}

fn html_title(page: &str) -> Option<String> {
    let lower = page.to_ascii_lowercase();
    let start = lower.find("<title>")? + "<title>".len();
    let end = start + lower[start..].find("</title>")?;
    Some(page[start..end].trim().to_string())
}

fn no_api_base() -> String {
    tr!("client.no-api-base")
}

fn require_api_base(base: &str) -> Result<(), ClientError> {
    if base.trim().is_empty() {
        return Err(ClientError::Config(no_api_base()));
    }
    Ok(())
}

impl OpenAiClient {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        // Local LLM servers (TabbyAPI & friends) must never be routed through
        // a system/env proxy — `reqwest` picks up env + Windows proxies by default.
        Self {
            http: reqwest::ClientBuilder::new()
                .no_proxy()
                // No overall timeout: long prompts and replies legitimately take minutes.
                .connect_timeout(CONNECT_TIMEOUT)
                .tcp_keepalive(TCP_KEEPALIVE)
                .build()
                .expect("static client must build"),
        }
    }

    /// The shared HTTP client (connection pool) for other server endpoints.
    pub(crate) fn http(&self) -> &reqwest::Client {
        &self.http
    }

    fn authed(&self, base: &str, key: &str) -> reqwest::RequestBuilder {
        let url = normalize_api_base(base);
        self.http
            .post(format!("{url}/chat/completions"))
            .header("Authorization", format!("Bearer {key}"))
            .header("Accept", "text/event-stream")
            .header("Cache-Control", "no-cache")
    }

    /// `GET {base}/models` — list models usable by the endpoint.
    pub async fn list_models(&self, settings: &AppSettings) -> Result<ModelList, ClientError> {
        require_api_base(&settings.api_base)?;
        let url = format!("{}/models", normalize_api_base(&settings.api_base));
        let res = self.http.get(&url).header("Authorization", format!("Bearer {}", settings.api_key)).send().await?;
        let status = res.status();
        if !status.is_success() {
            let body = res.text().await.unwrap_or_default();
            return Err(ClientError::Api { status: status.as_u16(), body });
        }
        Ok(res.json::<ModelList>().await?)
    }

    /// Context window of `model` as reported by `GET {base}/models` (`None` when not reported).
    pub async fn model_context(&self, settings: &AppSettings, model: &str) -> Result<Option<u32>, ClientError> {
        require_api_base(&settings.api_base)?;
        let url = format!("{}/models", normalize_api_base(&settings.api_base));
        let res = self
            .http
            .get(&url)
            .header("Authorization", format!("Bearer {}", settings.api_key))
            .timeout(CONNECTION_TIMEOUT)
            .send()
            .await?;
        let status = res.status();
        if !status.is_success() {
            return Err(ClientError::Api { status: status.as_u16(), body: res.text().await.unwrap_or_default() });
        }
        Ok(crate::context::context_length_in(&res.json().await?, model))
    }

    /// `POST chat/completions` with `stream: true`.
    /// Returns the raw async body stream (callers parse SSE).
    pub async fn start_chat_stream(
        &self,
        settings: &AppSettings,
        req: ChatCompletionRequest,
    ) -> Result<reqwest::Response, ClientError> {
        require_api_base(&settings.api_base)?;
        let res = self.authed(&settings.api_base, &settings.api_key).json(&req).send().await?;
        let status = res.status();
        if !status.is_success() {
            let body = res.text().await.unwrap_or_default();
            return Err(ClientError::Api { status: status.as_u16(), body });
        }
        Ok(res)
    }
}

/// A bare `http://host:port` gets `/v1`: TabbyAPI, LM Studio, Ollama, vLLM and
/// llama.cpp all serve the OpenAI API there. A URL with a path is kept as is.
pub fn normalize_api_base(base: &str) -> String {
    let trimmed = base.trim().trim_end_matches('/');
    let after_scheme = trimmed.split_once("://").map_or(trimmed, |(_, rest)| rest);
    if after_scheme.contains('/') {
        trimmed.to_string()
    } else {
        format!("{trimmed}/v1")
    }
}

/// Text of an OpenAI-style error body: `{"error": "…"}` or `{"error": {"message": "…"}}`.
pub fn error_message(body: &serde_json::Value) -> String {
    let e = &body["error"];
    e.as_str().or_else(|| e["message"].as_str()).map(str::to_string).unwrap_or_else(|| e.to_string())
}

/// The error a server reports in a body or stream event. Some always send the field and leave
/// it empty (`"error": null`): that is no error.
pub fn error_in(body: &serde_json::Value) -> Option<String> {
    match body.get("error")? {
        serde_json::Value::Null | serde_json::Value::Bool(false) => None,
        serde_json::Value::String(s) if s.is_empty() => None,
        _ => Some(error_message(body)),
    }
}

/// `0` in the settings means "let the server decide".
pub fn max_tokens_limit(max_tokens: u32) -> Option<u32> {
    (max_tokens > 0).then_some(max_tokens)
}

const CONNECTION_TIMEOUT: Duration = Duration::from_secs(8);
/// TCP handshake limit for every request (a server machine that is off must not hang a send).
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Detects a dead connection while a long prompt is processed (no bytes for minutes is normal).
const TCP_KEEPALIVE: Duration = Duration::from_secs(30);

impl OpenAiClient {
    /// Probes `GET {api_base}/models` and explains the result in Polish.
    pub async fn test_connection(&self, api_base: &str, api_key: &str) -> ConnectionStatus {
        if api_base.trim().is_empty() {
            return ConnectionStatus {
                ok: false,
                message: no_api_base(),
                models: Vec::new(),
                status: None,
                latency_ms: None,
            };
        }
        let base = normalize_api_base(api_base);
        let fail = |message: String, status: Option<u16>| ConnectionStatus {
            ok: false,
            message,
            models: Vec::new(),
            status,
            latency_ms: None,
        };
        let started = Instant::now();
        let res = self
            .http
            .get(format!("{base}/models"))
            .header("Authorization", format!("Bearer {api_key}"))
            .timeout(CONNECTION_TIMEOUT)
            .send()
            .await;
        let res = match res {
            Ok(r) => r,
            Err(e) if e.is_timeout() => {
                return fail(tr!("client.timeout", base, seconds = CONNECTION_TIMEOUT.as_secs()), None)
            }
            Err(_) => return fail(tr!("client.unreachable", base), None),
        };
        let status = res.status().as_u16();
        if status == 401 || status == 403 {
            return fail(tr!("client.unauthorized", base, status), Some(status));
        }
        if !res.status().is_success() {
            return fail(tr!("client.status", status), Some(status));
        }
        // Some servers (LM Studio) answer unknown endpoints with 200 and an error body.
        let body: serde_json::Value = res.json().await.unwrap_or_default();
        if let Some(message) = error_in(&body) {
            return fail(tr!("client.error", message), Some(status));
        }
        match body
            .get("data")
            .filter(|d| d.is_array())
            .and_then(|_| serde_json::from_value::<ModelList>(body.clone()).ok())
        {
            Some(list) => {
                let latency = started.elapsed().as_millis().min(u32::MAX as u128) as u32;
                let models: Vec<String> = list.data.into_iter().map(|m| m.id).collect();
                ConnectionStatus {
                    ok: true,
                    message: tr!("client.connected", models = tr!("client.models", count = models.len()), latency),
                    models,
                    status: Some(status),
                    latency_ms: Some(latency),
                }
            }
            None => fail(tr!("client.not-openai"), Some(status)),
        }
    }
}

impl Default for OpenAiClient {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sse::{is_done, SseParser};

    fn settings(base: &str) -> AppSettings {
        let mut s = AppSettings::default();
        s.api_base = base.to_string();
        s.api_key = "test-key".into();
        s.models = vec!["qwen3-27b".into()];
        s
    }

    #[test]
    fn server_errors_are_shown_as_readable_text() {
        let text = |status: u16, body: &str| ClientError::Api { status, body: body.into() }.to_string();
        assert_eq!(
            text(400, r#"{"error": {"message": "Prompt is too long", "type": "x"}}"#),
            "Serwer odpowiedział błędem 400: Prompt is too long"
        );
        assert_eq!(text(422, r#"{"detail": "bad field"}"#), "Serwer odpowiedział błędem 422: bad field");
        assert_eq!(
            text(502, "<html><head><title>502 Bad Gateway</title></head><body><h1>nginx</h1></body></html>"),
            "Serwer odpowiedział błędem 502: 502 Bad Gateway"
        );
        assert_eq!(text(500, "<html><body>x</body></html>"), tr!("client.status", status = 500));
        assert_eq!(text(500, ""), tr!("client.status", status = 500));
        assert!(text(401, "").contains("klucz"), "{}", text(401, ""));
        let long = text(500, &"a".repeat(5000));
        assert!(long.chars().count() < 500 && long.ends_with('…'), "{long}");
    }

    #[test]
    fn an_empty_error_field_is_no_error() {
        use serde_json::json;
        assert_eq!(error_in(&json!({ "error": null, "data": [] })), None);
        assert_eq!(error_in(&json!({ "error": "" })), None);
        assert_eq!(error_in(&json!({ "data": [] })), None);
        assert_eq!(error_in(&json!({ "error": "brak modelu" })).as_deref(), Some("brak modelu"));
        assert_eq!(error_in(&json!({ "error": { "message": "x" } })).as_deref(), Some("x"));
    }

    #[tokio::test]
    async fn an_unreachable_server_is_named() {
        let e = OpenAiClient::new().list_models(&settings("http://127.0.0.1:9/v1")).await.unwrap_err().to_string();
        assert!(e.contains("http://127.0.0.1:9") && e.contains("Nie można połączyć"), "{e}");
    }

    #[tokio::test]
    async fn model_context_reads_the_window_from_models() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({"data":[{"id":"qwen","parameters":{"max_seq_len":262144}}]})),
            )
            .mount(&server)
            .await;
        let client = OpenAiClient::new();
        let s = settings(&format!("{}/v1", server.uri()));
        assert_eq!(client.model_context(&s, "qwen").await.unwrap(), Some(262144));
        assert_eq!(client.model_context(&s, "other").await.unwrap(), None, "the server does not say");
        assert!(client.model_context(&settings("http://127.0.0.1:9/v1"), "qwen").await.is_err(), "unreachable");
    }

    #[tokio::test]
    async fn list_models_returns_ids() {
        use wiremock::matchers::{header, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .and(header("authorization", "Bearer test-key"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({"data":[{"id":"qwen3-27b"},{"id":"gemma3:e4b"}]})),
            )
            .expect(1)
            .mount(&server)
            .await;

        let client = OpenAiClient::new();
        let list = client.list_models(&settings(&format!("{}/v1", server.uri()))).await.unwrap();
        assert_eq!(list.data.len(), 2);
        assert_eq!(list.data[0].id, "qwen3-27b");
        assert_eq!(list.data[1].id, "gemma3:e4b");
    }

    #[tokio::test]
    async fn stream_parses_sse_deltas_to_full_text() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        let sse_body = "\
data: {\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"he\"}}]}

data: {\"choices\":[{\"delta\":{\"content\":\"ll\"}}]}

data: {\"choices\":[{\"delta\":{\"content\":\"o\"},\"finish_reason\":\"stop\"}]}

data: [DONE]

";
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(
                ResponseTemplate::new(200).insert_header("Content-Type", "text/event-stream").set_body_string(sse_body),
            )
            .expect(1)
            .mount(&server)
            .await;

        let client = OpenAiClient::new();
        let req = ChatCompletionRequest {
            model: "qwen3-27b".into(),
            messages: vec![ChatMessage::user("hi")],
            stream: true,
            temperature: 0.7,
            top_p: 0.95,
            tools: None,
            tool_choice: None,
            stream_options: None,
            max_tokens: None,
            ..Default::default()
        };
        let res = client.start_chat_stream(&settings(&format!("{}/v1", server.uri())), req).await.unwrap();

        // Read the body to the end, parse the SSE stream.
        let mut stream = res.bytes_stream();
        let mut parser = SseParser::new();
        let mut text = String::new();
        let mut finish = String::new();
        let mut done = false;

        use futures_util::StreamExt;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.unwrap();
            for ev in parser.feed(&chunk) {
                if ev.data.is_empty() {
                    continue;
                }
                if is_done(&ev.data) {
                    done = true;
                    continue;
                }
                let v: serde_json::Value = serde_json::from_str(&ev.data).unwrap();
                let delta = &v["choices"][0]["delta"];
                if let Some(c) = delta["content"].as_str() {
                    text.push_str(c);
                }
                if let Some(f) = v["choices"][0]["finish_reason"].as_str() {
                    finish = f.to_string();
                }
            }
        }
        assert!(done, "stream must terminate with [DONE]");
        assert_eq!(text, "hello");
        assert_eq!(finish, "stop");
    }

    #[tokio::test]
    async fn bad_key_returns_api_error() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(401).set_body_string("unauthorized"))
            .expect(1)
            .mount(&server)
            .await;

        let client = OpenAiClient::new();
        let err = client.list_models(&settings(&format!("{}/v1", server.uri()))).await.unwrap_err();
        match err {
            ClientError::Api { status, .. } => assert_eq!(status, 401),
            other => panic!("expected Api error, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn test_connection_ok_lists_models_and_latency() {
        use wiremock::matchers::{header, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .and(header("authorization", "Bearer k"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({"data":[{"id":"qwen3-27b"},{"id":"gemma3"}]})),
            )
            .mount(&server)
            .await;

        let st = OpenAiClient::new().test_connection(&format!("{}/v1", server.uri()), "k").await;
        assert!(st.ok, "{}", st.message);
        assert_eq!(st.models, vec!["qwen3-27b", "gemma3"]);
        assert_eq!(st.status, Some(200));
        assert!(st.latency_ms.is_some());
        assert!(st.message.contains("2 modele"), "{}", st.message);
    }

    #[tokio::test]
    async fn test_connection_401_points_at_the_api_key() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(401).set_body_string("unauthorized"))
            .mount(&server)
            .await;

        let st = OpenAiClient::new().test_connection(&format!("{}/v1", server.uri()), "").await;
        assert!(!st.ok);
        assert_eq!(st.status, Some(401));
        assert!(st.message.contains("klucz"), "{}", st.message);
    }

    /// A chat request to a host that never answers the TCP handshake (a server machine that is
    /// off) fails after `CONNECT_TIMEOUT`, not after the OS default (~21 s on Windows).
    /// Network-dependent (needs an unroutable address that drops packets): run with `--ignored`.
    #[tokio::test]
    #[ignore]
    async fn connecting_to_a_dead_host_gives_up_quickly() {
        let started = Instant::now();
        let req = ChatCompletionRequest {
            model: "m".into(),
            messages: vec![ChatMessage::user("x")],
            stream: true,
            ..Default::default()
        };
        let res = OpenAiClient::new().start_chat_stream(&settings("http://10.255.255.1:5000/v1"), req).await;
        assert!(res.is_err());
        assert!(started.elapsed() < CONNECT_TIMEOUT + Duration::from_secs(3), "{:?}", started.elapsed());
    }

    #[tokio::test]
    async fn test_connection_unreachable_server() {
        let st = OpenAiClient::new().test_connection("http://127.0.0.1:1/v1", "k").await;
        assert!(!st.ok);
        assert_eq!(st.status, None);
        assert!(st.message.contains("Nie można połączyć"), "{}", st.message);
    }

    #[test]
    fn extra_sampler_settings_are_sent_only_when_set() {
        let mut s = AppSettings::default();
        let base = serde_json::to_value(ChatCompletionRequest::default().with_sampling(&s)).unwrap();
        for key in ["min_p", "repetition_penalty", "seed"] {
            assert!(base.get(key).is_none(), "{key} must not reach servers that do not know it");
        }
        s.min_p = 0.05;
        s.repetition_penalty = 1.1;
        s.seed = Some(42);
        let set = serde_json::to_value(ChatCompletionRequest::default().with_sampling(&s)).unwrap();
        assert!((set["min_p"].as_f64().unwrap() - 0.05).abs() < 1e-6);
        assert!((set["repetition_penalty"].as_f64().unwrap() - 1.1).abs() < 1e-6);
        assert_eq!(set["seed"], 42);
    }

    #[test]
    fn only_a_level_from_the_models_own_list_is_sent() {
        let mut s = AppSettings::default();
        s.model_efforts =
            vec![crate::config::ModelEfforts { model: "gpt-oss*".into(), levels: vec!["low".into(), "xhigh".into()] }];
        let req = |s: &AppSettings, model: &str| {
            serde_json::to_value(ChatCompletionRequest { model: model.into(), ..Default::default() }.with_sampling(s))
                .unwrap()
        };
        s.reasoning_effort = "xhigh".into();
        assert_eq!(req(&s, "gpt-oss-120b")["reasoning_effort"], "xhigh");
        assert!(req(&s, "qwen3").get("reasoning_effort").is_none(), "not in the default list");
        s.reasoning_effort = "high".into();
        assert!(req(&s, "gpt-oss-120b").get("reasoning_effort").is_none(), "not in this model's list");
        assert_eq!(req(&s, "qwen3")["reasoning_effort"], "high");
    }

    #[test]
    fn reasoning_effort_is_sent_only_when_chosen_and_none_turns_thinking_off() {
        let mut s = AppSettings::default();
        let base = serde_json::to_value(ChatCompletionRequest::default().with_sampling(&s)).unwrap();
        assert!(base.get("reasoning_effort").is_none() && base.get("chat_template_kwargs").is_none(), "{base}");
        s.reasoning_effort = "high".into();
        let high = serde_json::to_value(ChatCompletionRequest::default().with_sampling(&s)).unwrap();
        assert_eq!(high["reasoning_effort"], "high");
        assert!(high.get("chat_template_kwargs").is_none());
        s.reasoning_effort = "none".into();
        let off = serde_json::to_value(ChatCompletionRequest::default().with_sampling(&s)).unwrap();
        assert!(off.get("reasoning_effort").is_none(), "{off}");
        assert_eq!(off["chat_template_kwargs"], serde_json::json!({"enable_thinking": false}));
    }

    #[test]
    fn a_message_with_images_is_sent_as_vision_parts() {
        let mut m = ChatMessage::user("co widać?");
        assert_eq!(serde_json::to_value(&m).unwrap(), serde_json::json!({"role": "user", "content": "co widać?"}));
        m.images = vec!["data:image/png;base64,AAA".into()];
        assert_eq!(
            serde_json::to_value(&m).unwrap(),
            serde_json::json!({"role": "user", "content": [
                {"type": "text", "text": "co widać?"},
                {"type": "image_url", "image_url": {"url": "data:image/png;base64,AAA"}}
            ]})
        );
    }

    #[test]
    fn model_count_uses_polish_plurals() {
        assert_eq!(tr!("client.models", count = 1), "1 model");
        assert_eq!(tr!("client.models", count = 3), "3 modele");
        assert_eq!(tr!("client.models", count = 5), "5 modeli");
        assert_eq!(tr!("client.models", count = 22), "22 modele");
        assert_eq!(tr!("client.models", count = 0), "0 modeli");
    }

    #[test]
    fn bare_host_gets_the_v1_path() {
        assert_eq!(normalize_api_base("http://127.0.0.1:1234"), "http://127.0.0.1:1234/v1");
        assert_eq!(normalize_api_base(" http://127.0.0.1:1234/ "), "http://127.0.0.1:1234/v1");
        assert_eq!(normalize_api_base("http://localhost:5000/v1"), "http://localhost:5000/v1");
        assert_eq!(normalize_api_base("http://localhost:5000/v1/"), "http://localhost:5000/v1");
        assert_eq!(normalize_api_base("https://host/api/openai"), "https://host/api/openai");
    }

    #[tokio::test]
    async fn connection_to_a_bare_host_uses_v1() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"data":[{"id":"gemma"}]})))
            .mount(&server)
            .await;
        let st = OpenAiClient::new().test_connection(&server.uri(), "").await;
        assert!(st.ok, "{}", st.message);
        assert_eq!(st.models, vec!["gemma"]);
    }

    /// LM Studio answers unknown endpoints with 200 and an error body.
    #[tokio::test]
    async fn a_200_with_an_error_body_is_not_a_connection() {
        use wiremock::matchers::method;
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({"error": "Unexpected endpoint or method. (GET /x/models)"})),
            )
            .mount(&server)
            .await;
        let st = OpenAiClient::new().test_connection(&format!("{}/x", server.uri()), "").await;
        assert!(!st.ok);
        assert!(st.message.contains("Unexpected endpoint"), "{}", st.message);
    }

    /// Against a real server: `LLLM_LIVE_BASE=http://127.0.0.1:1234 LLLM_LIVE_MODEL=<id>
    /// cargo test live_server -- --ignored`
    #[tokio::test]
    #[ignore]
    async fn live_server_chat_reasoning_and_tool_call() {
        use crate::cancel::CancelToken;
        use crate::stream::{consume_stream, StreamOutcome};
        let base = std::env::var("LLLM_LIVE_BASE").expect("set LLLM_LIVE_BASE");
        let model = std::env::var("LLLM_LIVE_MODEL").expect("set LLLM_LIVE_MODEL");
        let client = OpenAiClient::new();
        let mut s = settings(&base);
        s.api_key = String::new();

        let st = client.test_connection(&base, "").await;
        assert!(st.ok && st.models.contains(&model), "{}", st.message);

        let ask = |tools: Option<Vec<ToolSpec>>, text: &str| ChatCompletionRequest {
            model: model.clone(),
            messages: vec![ChatMessage::user(text)],
            stream: true,
            temperature: 0.2,
            top_p: 0.95,
            max_tokens: Some(600),
            tools,
            tool_choice: None,
            stream_options: None,
            ..Default::default()
        };
        let res = client.start_chat_stream(&s, ask(None, "Odpowiedz jednym słowem: cześć")).await.unwrap();
        let StreamOutcome::Completed(reply) =
            consume_stream(res.bytes_stream(), &CancelToken::new(), |_| {}).await.unwrap()
        else {
            panic!("cancelled")
        };
        println!(
            "reply: {:?} | reasoning: {} chars, {:?} ms",
            reply.content,
            reply.reasoning.len(),
            reply.reasoning_ms
        );
        assert!(!reply.content.trim().is_empty());

        let res = client
            .start_chat_stream(
                &s,
                ask(Some(crate::tools::tool_specs()), "Która jest godzina? Użyj narzędzia get_local_time."),
            )
            .await
            .unwrap();
        let StreamOutcome::Completed(reply) =
            consume_stream(res.bytes_stream(), &CancelToken::new(), |_| {}).await.unwrap()
        else {
            panic!("cancelled")
        };
        println!("tool calls: {:?}", reply.tool_calls);
        assert_eq!(reply.tool_calls.first().map(|c| c.name.as_str()), Some("get_local_time"));
        assert!(!reply.tool_calls[0].id.is_empty());
    }

    /// Full agent run against a real server (tool result sent back and accepted).
    #[tokio::test]
    #[ignore]
    async fn live_server_full_agent_run() {
        use crate::agent::{run_agent, Approval};
        use crate::cancel::CancelToken;
        use crate::mcp_client::AgentTools;
        use crate::stream::consume_stream;
        let base = std::env::var("LLLM_LIVE_BASE").expect("set LLLM_LIVE_BASE");
        let model = std::env::var("LLLM_LIVE_MODEL").expect("set LLLM_LIVE_MODEL");
        let client = OpenAiClient::new();
        let mut s = settings(&base);
        s.api_key = String::new();
        let tools = AgentTools::new(vec![]);
        let run = run_agent(
            &[ChatMessage::user("Która jest teraz godzina? Użyj narzędzia get_local_time i podaj wynik.")],
            &tools,
            crate::agent::Limits { steps: crate::agent::MAX_AGENT_STEPS, context: None },
            |messages, specs| {
                let (client, s, model) = (&client, s.clone(), model.clone());
                async move {
                    let req = ChatCompletionRequest {
                        model,
                        messages,
                        stream: true,
                        temperature: 0.2,
                        top_p: 0.95,
                        max_tokens: Some(800),
                        tools: Some(specs),
                        tool_choice: None,
                        stream_options: None,
                        ..Default::default()
                    };
                    let res = client.start_chat_stream(&s, req).await.map_err(|e| e.to_string())?;
                    consume_stream(res.bytes_stream(), &CancelToken::new(), |_| {}).await
                }
            },
            |_, _| async { Approval::Allow },
            Vec::new,
            |e| println!("event: {e:?}"),
        )
        .await;
        assert_eq!(run.error, None);
        let roles: Vec<_> = run.transcript.iter().map(|e| e.message.role.as_str()).collect();
        println!("roles: {roles:?}\nanswer: {:?}", run.text);
        assert_eq!(roles.first(), Some(&"assistant"));
        assert!(roles.contains(&"tool"));
        assert!(!run.text.trim().is_empty());
    }

    #[tokio::test]
    async fn an_empty_api_address_is_explained() {
        let st = OpenAiClient::new().test_connection("   ", "").await;
        assert!(!st.ok);
        assert!(st.message.contains("Nie podano adresu API"), "{}", st.message);

        let req = ChatCompletionRequest {
            model: "m".into(),
            messages: vec![ChatMessage::user("x")],
            stream: true,
            temperature: 0.7,
            top_p: 0.95,
            max_tokens: None,
            tools: None,
            tool_choice: None,
            stream_options: None,
            ..Default::default()
        };
        let err = OpenAiClient::new().start_chat_stream(&settings(""), req).await.err().unwrap();
        assert!(err.to_string().contains("Nie podano adresu API"), "{err}");
    }
}
