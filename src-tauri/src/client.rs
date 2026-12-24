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
    /// The model's reasoning in this turn. Sent (`reasoning_content`) only to families whose
    /// template wants it back (`model_family::Family::keeps_reasoning`), cleared otherwise.
    #[serde(skip)]
    pub reasoning: Option<String>,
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
            #[serde(skip_serializing_if = "Option::is_none")]
            reasoning_content: &'a Option<String>,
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
            reasoning_content: &self.reasoning,
        }
        .serialize(serializer)
    }
}

impl ChatMessage {
    /// A user message the agent adds itself to show a tool's picture (`agent::show_pictures`) or
    /// the note that replaced such a picture: not something the user asked.
    pub fn is_tool_picture(&self) -> bool {
        self.role == "user"
            && self.content.as_deref().is_some_and(|c| c == tr!("agent.picture") || c == tr!("agent.picture-old"))
    }

    pub fn user(content: &str) -> Self {
        Self {
            role: "user".into(),
            content: Some(content.to_string()),
            name: None,
            tool_calls: None,
            tool_call_id: None,
            images: Vec::new(),
            reasoning: None,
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
            reasoning: None,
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
    pub top_k: Option<u32>,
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
    /// The tools are only a convenience (memory notes with agent and internet off): a server
    /// that refuses tools gets the request without them. Never sent.
    #[serde(skip)]
    pub optional_tools: bool,
}

/// What a request is for: each has its own budget and sampling (one builder for all of them).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// A reply in the chat or a step of the agent: the user's generation settings.
    Answer,
    /// The few words of a chat's title: short, calm, without thinking where the model can skip it.
    Title,
    /// The summary that replaces older turns (compaction): calm, long enough, the model's own mode.
    Summary,
}

impl ChatCompletionRequest {
    /// The request for `purpose` (streamed). Tools, when a run has them, are set by the caller.
    pub fn build(purpose: Purpose, s: &AppSettings, model: &str, messages: Vec<ChatMessage>) -> Self {
        let base = ChatCompletionRequest {
            model: model.to_string(),
            messages,
            stream: true,
            top_p: s.top_p,
            ..Default::default()
        };
        match purpose {
            Purpose::Answer => ChatCompletionRequest {
                temperature: s.temperature,
                max_tokens: max_tokens_limit(s.max_tokens),
                stream_options: usage_option(),
                ..base
            }
            .with_sampling(s),
            Purpose::Title => {
                // Thinking off only where it is known to work (the user's list or the family's
                // rule offers "none" — never by the defaults for an unknown model); no samplers.
                let thinking = crate::capability::thinking_for(s, &s.model_efforts, model);
                let offered = thinking.source != crate::capability::Source::Default
                    && thinking.levels.iter().any(|l| l == "none");
                let quiet = AppSettings {
                    reasoning_effort: if offered { "none".into() } else { String::new() },
                    min_p: 0.0,
                    repetition_penalty: 1.0,
                    seed: None,
                    ..s.clone()
                };
                ChatCompletionRequest {
                    temperature: crate::title::TITLE_TEMPERATURE,
                    max_tokens: Some(crate::title::TITLE_MAX_TOKENS),
                    ..base
                }
                .with_sampling(&quiet)
            }
            Purpose::Summary => ChatCompletionRequest {
                temperature: crate::compact::SUMMARY_TEMPERATURE,
                max_tokens: Some(crate::compact::SUMMARY_MAX_TOKENS),
                ..base
            },
        }
    }
}

/// Optional parts of a chat request that a server may refuse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Optional {
    /// `stream_options.include_usage` (token counts at the end of the stream).
    StreamOptions,
    /// Tools the run can do without (`ChatCompletionRequest::optional_tools`).
    Tools,
    /// Pictures from tool results, for a model that does not see them. The user's own stay.
    ToolPictures,
}

/// The optional part a server's answer clearly refuses: status 400 or 422 and the part named in
/// the body, and only a part this request sent. Anything else is an ordinary error.
pub fn declined_part(status: u16, body: &str, req: &ChatCompletionRequest) -> Option<Optional> {
    // llama.cpp without a vision projector answers 500, not 400.
    let body_lower = body.to_lowercase();
    if matches!(status, 400 | 422 | 500) && only_tool_pictures(req) && names_pictures(&body_lower) {
        return Some(Optional::ToolPictures);
    }
    if !matches!(status, 400 | 422) {
        return None;
    }
    let body = body.to_lowercase();
    if req.stream_options.is_some() && body.contains("stream_options") {
        return Some(Optional::StreamOptions);
    }
    if req.optional_tools && req.tools.is_some() && body.contains("tool") {
        return Some(Optional::Tools);
    }
    None
}

/// What a clear refusal (400/422) of something the reply cannot do without means for the user, and
/// what they can do: tools the agent needs, or a picture for a model without vision. `None` = the
/// server's own message stays (also for optional tools, which are asked again without them).
pub fn refusal_hint(status: u16, body: &str, req: &ChatCompletionRequest) -> Option<String> {
    if !matches!(status, 400 | 422) {
        return None;
    }
    let body = body.to_lowercase();
    if req.tools.is_some() && !req.optional_tools && body.contains("tool") {
        return Some(tr!("chat.tools-refused", model = req.model));
    }
    let pictures = req.messages.iter().any(|m| !m.images.is_empty());
    if pictures && names_pictures(&body) {
        return Some(tr!("chat.images-refused", model = req.model));
    }
    None
}

fn names_pictures(body: &str) -> bool {
    ["image", "vision", "multimodal"].iter().any(|w| body.contains(w))
}

/// A picture a tool returned, as `agent::show_pictures` puts it into the conversation.
fn is_tool_picture(message: &ChatMessage) -> bool {
    !message.images.is_empty() && message.content.as_deref() == Some(tr!("agent.picture").as_str())
}

fn only_tool_pictures(req: &ChatCompletionRequest) -> bool {
    let mut pictured = req.messages.iter().filter(|m| !m.images.is_empty()).peekable();
    pictured.peek().is_some() && pictured.all(is_tool_picture)
}

impl ChatCompletionRequest {
    /// Leaves out what the user confirmed does not work for this model on this server: token
    /// counts, and tools a run can do without (the agent's tools stay; their refusal is shown).
    pub fn with_checks(mut self, settings: &AppSettings) -> Self {
        use crate::probe::Part;
        if settings.checked(&self.model, Part::Usage) == Some(false) {
            self = self.without(Optional::StreamOptions);
        }
        if settings.checked(&self.model, Part::Tools) == Some(false) {
            self = self.without(Optional::Tools);
        }
        if settings.checked(&self.model, Part::Vision) == Some(false) {
            self = self.without(Optional::ToolPictures);
        }
        self
    }

    /// The request without `part`.
    pub fn without(mut self, part: Optional) -> Self {
        match part {
            Optional::StreamOptions => self.stream_options = None,
            Optional::Tools if self.optional_tools => {
                self.tools = None;
                self.tool_choice = None;
            }
            Optional::Tools => {}
            Optional::ToolPictures => {
                for message in self.messages.iter_mut().filter(|m| is_tool_picture(m)) {
                    message.images.clear();
                    message.content = Some(tr!("agent.picture-unseen"));
                }
            }
        }
        self
    }
}

impl ChatCompletionRequest {
    /// Adds the optional samplers from the settings (off values are left out).
    pub fn with_sampling(mut self, s: &AppSettings) -> Self {
        self.min_p = (s.min_p > 0.0).then_some(s.min_p);
        self.repetition_penalty = ((s.repetition_penalty - 1.0).abs() > f32::EPSILON && s.repetition_penalty > 0.0)
            .then_some(s.repetition_penalty);
        self.seed = s.seed;
        let family = crate::model_family::family(&self.model);
        // Only a level the model offers (its own list from the settings, or the defaults).
        let effort = s.reasoning_effort.as_str();
        let offered =
            !effort.is_empty() && crate::config::effort_levels_for(s, &self.model).iter().any(|l| l == effort);
        if offered && family.is_some_and(|f| f.thinking_switch()) {
            self.chat_template_kwargs = Some(serde_json::json!({ "enable_thinking": effort != "none" }));
        } else if offered {
            let mut template = serde_json::Map::new();
            if effort == "none" {
                template.insert("enable_thinking".into(), false.into());
            }
            if let Some(word) = family.filter(|f| f.effort_in_template()).and_then(|f| f.template_effort(effort)) {
                template.insert("reasoning_effort".into(), word.into());
            }
            // `none` lives only in the template: as a top-level field some servers hand it on to
            // a template that does not know the word.
            if effort != "none" {
                self.reasoning_effort = Some(effort.to_string());
            }
            self.chat_template_kwargs = (!template.is_empty()).then_some(serde_json::Value::Object(template));
        }
        self.top_k = family.and_then(|f| f.top_k());
        // Reasoning goes back only where the template wants it, and only for this reply's steps
        // (after the last question): the template drops older turns' thinking anyway.
        let keeps = family.is_some_and(|f| f.keeps_reasoning());
        // A picture the agent shows after a tool result is no new question: counting it would take
        // away the thinking of every step so far, and the server would read the whole prompt again.
        let since = self.messages.iter().rposition(|m| m.role == "user" && !m.is_tool_picture()).map_or(0, |i| i + 1);
        for (i, m) in self.messages.iter_mut().enumerate() {
            if !keeps || i < since || m.reasoning.as_deref().is_some_and(|r| r.trim().is_empty()) {
                m.reasoning = None;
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
    /// Servers that answered an optional endpoint (token counting) with "not found", and when:
    /// not asked again for `NOT_SUPPORTED_FOR`.
    not_supported: std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>>,
    /// Optional request parts a server refused, by (server, model): left out from then on.
    declined: std::sync::Mutex<std::collections::HashSet<(String, String, Optional)>>,
    /// Which addresses turned out to be Ollama (`is_ollama`).
    ollama: std::sync::Mutex<std::collections::HashMap<String, bool>>,
}

/// How long an optional endpoint the server lacks is not asked for again.
pub const NOT_SUPPORTED_FOR: Duration = Duration::from_secs(10 * 60);
/// Limit for metadata requests (model list, token count); generation itself has none.
pub const METADATA_TIMEOUT: Duration = Duration::from_secs(15);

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
            not_supported: Default::default(),
            declined: Default::default(),
            ollama: Default::default(),
        }
    }

    /// `request` without the optional parts its server already refused for this model.
    pub fn without_declined(&self, base: &str, mut request: ChatCompletionRequest) -> ChatCompletionRequest {
        use crate::sync::LockExt;
        let key = |part| (normalize_api_base(base), request.model.clone(), part);
        let refused: Vec<Optional> = {
            let declined = self.declined.lock_ok();
            [Optional::StreamOptions, Optional::Tools, Optional::ToolPictures]
                .into_iter()
                .filter(|p| declined.contains(&key(*p)))
                .collect()
        };
        for part in refused {
            request = request.without(part);
        }
        request
    }

    /// The server already refused `part` for `model`.
    pub fn declined(&self, base: &str, model: &str, part: Optional) -> bool {
        use crate::sync::LockExt;
        self.declined.lock_ok().contains(&(normalize_api_base(base), model.to_string(), part))
    }

    /// Forgets what the server refused for `model` in this run (the user resets the check).
    pub fn forget_declined(&self, base: &str, model: &str) {
        use crate::sync::LockExt;
        let base = normalize_api_base(base);
        self.declined.lock_ok().retain(|(b, m, _)| !(*b == base && m == model));
    }

    /// Remembers that the server refused `part` for `model` (this run of the app).
    pub fn remember_declined(&self, base: &str, model: &str, part: Optional) {
        use crate::sync::LockExt;
        self.declined.lock_ok().insert((normalize_api_base(base), model.to_string(), part));
    }

    /// `url` answered "not found" a moment ago (see `NOT_SUPPORTED_FOR`).
    pub(crate) fn known_missing(&self, url: &str) -> bool {
        use crate::sync::LockExt;
        self.not_supported.lock_ok().get(url).is_some_and(|at| at.elapsed() < NOT_SUPPORTED_FOR)
    }

    pub(crate) fn mark_missing(&self, url: &str) {
        use crate::sync::LockExt;
        self.not_supported.lock_ok().insert(url.to_string(), std::time::Instant::now());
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
        let res = self
            .http
            .get(&url)
            .header("Authorization", format!("Bearer {}", settings.api_key))
            .timeout(METADATA_TIMEOUT)
            .send()
            .await?;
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
        if let Some(length) = crate::context::context_length_in(&res.json().await?, model) {
            return Ok(Some(length));
        }
        Ok(self.loaded_context(settings, model).await)
    }

    /// TabbyAPI's `/model` (the loaded model) has the window its list leaves out. Anything else —
    /// an unknown endpoint, another model loaded — means the server does not tell.
    async fn loaded_context(&self, settings: &AppSettings, model: &str) -> Option<u32> {
        let url = format!("{}/model", normalize_api_base(&settings.api_base));
        let res = self
            .http
            .get(&url)
            .header("Authorization", format!("Bearer {}", settings.api_key))
            .timeout(CONNECTION_TIMEOUT)
            .send()
            .await
            .ok()?;
        if !res.status().is_success() {
            return None;
        }
        let loaded: serde_json::Value = res.json().await.ok()?;
        crate::context::context_length_in(&serde_json::json!({ "data": [loaded] }), model)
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

impl ChatCompletionRequest {
    /// Puts each picture of a tool into the tool result it follows, for Ollama. Its templates take
    /// a user message for a new question and drop the thinking and the empty think blocks of every
    /// step before it, so the server reads the whole conversation again (measured with Qwen3.5,
    /// 0.40.25). OpenAI-style servers take only text in a `tool` message, so only Ollama gets this.
    fn with_pictures_in_tool_results(mut self) -> Self {
        let mut messages: Vec<ChatMessage> = Vec::with_capacity(self.messages.len());
        for message in self.messages {
            match messages.last_mut() {
                Some(result) if result.role == "tool" && message.is_tool_picture() => {
                    let text = [result.content.take(), message.content].into_iter().flatten();
                    result.content = Some(text.collect::<Vec<_>>().join("\n"));
                    result.images.extend(message.images);
                }
                _ => messages.push(message),
            }
        }
        self.messages = messages;
        self
    }
}

impl OpenAiClient {
    /// `request` shaped for the server at `base`, just before it goes out.
    pub async fn for_server(&self, base: &str, request: ChatCompletionRequest) -> ChatCompletionRequest {
        if request.messages.iter().any(ChatMessage::is_tool_picture) && self.is_ollama(base).await {
            request.with_pictures_in_tool_results()
        } else {
            request
        }
    }

    /// Only Ollama answers `GET /api/version` next to its `/v1` with a version.
    async fn is_ollama(&self, base: &str) -> bool {
        use crate::sync::LockExt;
        let base = normalize_api_base(base);
        let Some(root) = base.strip_suffix("/v1") else { return false };
        if let Some(known) = self.ollama.lock_ok().get(&base) {
            return *known;
        }
        let request = self.http.get(format!("{root}/api/version")).timeout(METADATA_TIMEOUT);
        // No answer says nothing about the server: it is asked again next time.
        let Ok(response) = request.send().await else { return false };
        let ok = response.status().is_success();
        let ollama = ok && response.json::<serde_json::Value>().await.is_ok_and(|v| v["version"].is_string());
        self.ollama.lock_ok().insert(base, ollama);
        ollama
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

    fn with_tool_picture() -> ChatCompletionRequest {
        let mut picture = ChatMessage::user(&tr!("agent.picture"));
        picture.images = vec!["data:image/jpeg;base64,AA==".into()];
        ChatCompletionRequest { model: "m".into(), messages: vec![picture], ..Default::default() }
    }

    #[test]
    fn a_model_that_refuses_a_picture_from_a_tool_is_asked_again_without_it() {
        let req = with_tool_picture();
        for (status, body) in [(400, "Model does not support image input"), (500, "image input is not supported")] {
            assert_eq!(declined_part(status, body, &req), Some(Optional::ToolPictures), "{body}");
        }
        assert_eq!(declined_part(500, "out of memory", &req), None);
        let sent = req.without(Optional::ToolPictures);
        assert!(sent.messages[0].images.is_empty());
        assert_eq!(sent.messages[0].content.as_deref(), Some(tr!("agent.picture-unseen").as_str()));
    }

    #[test]
    fn the_users_own_picture_is_never_dropped() {
        let mut user = ChatMessage::user("co to?");
        user.images = vec!["data:image/png;base64,AA==".into()];
        let mut req = with_tool_picture();
        req.messages.insert(0, user);
        assert_eq!(declined_part(400, "Model does not support image input", &req), None);
        assert_eq!(req.without(Optional::ToolPictures).messages[0].images.len(), 1);
    }

    #[test]
    fn a_model_checked_as_blind_gets_no_pictures_from_tools() {
        let mut settings = AppSettings::default();
        settings.set_check("m", crate::probe::Part::Vision, Some(false));
        assert!(with_tool_picture().with_checks(&settings).messages[0].images.is_empty());
    }

    fn settings(base: &str) -> AppSettings {
        let mut s = AppSettings::default();
        s.api_base = base.to_string();
        s.api_key = "test-key".into();
        s.models = vec!["qwen3-27b".into()];
        s
    }

    fn built(purpose: Purpose, s: &AppSettings, model: &str) -> serde_json::Value {
        serde_json::to_value(ChatCompletionRequest::build(purpose, s, model, vec![ChatMessage::user("q")])).unwrap()
    }

    #[test]
    fn an_answer_is_built_as_every_answer_was_before() {
        let mut s = AppSettings { temperature: 0.6, top_p: 0.9, max_tokens: 2048, ..Default::default() };
        s.min_p = 0.05;
        s.reasoning_effort = "high".into();
        let sent = built(Purpose::Answer, &s, "llama-3.3");
        assert_eq!(sent["stream"], true);
        assert_eq!((sent["temperature"].as_f64(), sent["max_tokens"].as_u64()), (Some(0.6_f32 as f64), Some(2048)));
        assert_eq!(sent["stream_options"], serde_json::json!({"include_usage": true}));
        assert_eq!(sent["reasoning_effort"], "high");
        assert!((sent["min_p"].as_f64().unwrap() - 0.05).abs() < 1e-6);
        assert!(sent.get("tools").is_none());
        let unlimited = built(Purpose::Answer, &AppSettings { max_tokens: 0, ..s }, "llama-3.3");
        assert!(unlimited.get("max_tokens").is_none(), "0 = the server's own limit");
    }

    #[test]
    fn a_title_has_its_own_budget_and_skips_thinking_where_the_model_can() {
        let mut s = AppSettings { temperature: 1.2, max_tokens: 0, ..Default::default() };
        s.min_p = 0.05;
        s.reasoning_effort = "high".into();
        let qwen = built(Purpose::Title, &s, "Qwen3.6-27B");
        assert_eq!(
            (qwen["temperature"].as_f64(), qwen["max_tokens"].as_u64()),
            (Some(0.3_f32 as f64), Some(crate::title::TITLE_MAX_TOKENS as u64))
        );
        assert_eq!(qwen["chat_template_kwargs"], serde_json::json!({"enable_thinking": false}));
        assert!(qwen.get("reasoning_effort").is_none() && qwen.get("min_p").is_none(), "{qwen}");
        assert!(qwen.get("stream_options").is_none());
        let gemma = built(Purpose::Title, &s, "gemma-4-31b-it");
        assert_eq!(gemma["chat_template_kwargs"], serde_json::json!({"enable_thinking": false}));
        // A model with one mode, or one the app knows nothing about: nothing about thinking.
        for model in ["Qwen3-Coder-30B-A3B-Instruct", "llama-3.3"] {
            let sent = built(Purpose::Title, &s, model);
            assert!(
                sent.get("chat_template_kwargs").is_none() && sent.get("reasoning_effort").is_none(),
                "{model}: {sent}"
            );
        }
        // The user's own list without "none": thinking cannot be turned off, nothing is sent.
        s.model_efforts = vec![crate::config::ModelEfforts { model: "qwen3.6*".into(), levels: vec!["high".into()] }];
        assert!(built(Purpose::Title, &s, "Qwen3.6-27B").get("chat_template_kwargs").is_none());
    }

    #[test]
    fn a_summary_keeps_the_models_own_thinking_and_has_its_own_budget() {
        let mut s = AppSettings { temperature: 1.2, ..Default::default() };
        s.reasoning_effort = "none".into();
        s.seed = Some(7);
        let sent = built(Purpose::Summary, &s, "Qwen3.6-27B");
        assert_eq!(
            (sent["temperature"].as_f64(), sent["max_tokens"].as_u64()),
            (Some(0.2_f32 as f64), Some(crate::compact::SUMMARY_MAX_TOKENS as u64))
        );
        for key in ["chat_template_kwargs", "reasoning_effort", "seed", "stream_options", "top_k"] {
            assert!(sent.get(key).is_none(), "{key}: {sent}");
        }
    }

    #[test]
    fn a_clear_refusal_of_an_optional_part_is_recognized_and_nothing_else_is() {
        let req = ChatCompletionRequest {
            model: "m".into(),
            stream_options: usage_option(),
            tools: Some(vec![]),
            optional_tools: true,
            ..Default::default()
        };
        let named = r#"{"error":{"message":"Unrecognized field: stream_options"}}"#;
        assert_eq!(declined_part(400, named, &req), Some(Optional::StreamOptions));
        assert_eq!(declined_part(422, "extra inputs: stream_options", &req), Some(Optional::StreamOptions));
        assert_eq!(declined_part(400, "tools unsupported", &req), Some(Optional::Tools));
        // Not a refusal of an optional part: auth, a server error, other words, or tools the run needs.
        assert_eq!(declined_part(401, "stream_options", &req), None);
        assert_eq!(declined_part(500, "stream_options", &req), None);
        assert_eq!(declined_part(400, "context too long", &req), None);
        let needed = ChatCompletionRequest { optional_tools: false, ..req.clone() };
        assert_eq!(declined_part(400, "tools unsupported", &needed), None);
        let plain = ChatCompletionRequest { model: "m".into(), ..Default::default() };
        assert_eq!(declined_part(400, "stream_options", &plain), None, "it was not sent");
    }

    #[test]
    fn a_refused_agent_or_picture_says_what_it_means_and_what_can_be_done() {
        let agent = ChatCompletionRequest { model: "m".into(), tools: Some(vec![]), ..Default::default() };
        let hint = refusal_hint(400, r#"{"error":{"message":"tools are not supported for this model"}}"#, &agent);
        assert!(hint.as_deref().is_some_and(|h| h.contains("agent")), "{hint:?}");
        let mut pictured = ChatCompletionRequest { model: "m".into(), ..Default::default() };
        let mut user = ChatMessage::user("co to?");
        user.images = vec!["data:image/png;base64,AA==".into()];
        pictured.messages = vec![user];
        let hint = refusal_hint(400, "Model does not support image input", &pictured);
        assert!(hint.as_deref().is_some_and(|h| h.contains("obraz")), "{hint:?}");
        // Anything else keeps the server's own message.
        assert_eq!(refusal_hint(400, "tools are not supported", &pictured), None, "no tools were sent");
        assert_eq!(refusal_hint(401, "tools are not supported", &agent), None);
        assert_eq!(refusal_hint(400, "context too long", &agent), None);
        let optional = ChatCompletionRequest { optional_tools: true, ..agent };
        assert_eq!(refusal_hint(400, "tools are not supported", &optional), None, "asked again without them");
    }

    #[test]
    fn a_confirmed_failure_leaves_its_part_out_and_nothing_else() {
        use crate::probe::Part;
        let check = |part, works| crate::config::ModelCheck {
            server: "http://h:5000/v1".into(),
            model: "m".into(),
            part,
            works,
        };
        let s = AppSettings {
            api_base: "http://h:5000/v1".into(),
            model_checks: vec![check(Part::Usage, false), check(Part::Tools, false)],
            ..Default::default()
        };
        let req = |optional_tools| ChatCompletionRequest {
            tools: Some(vec![]),
            optional_tools,
            ..ChatCompletionRequest::build(Purpose::Answer, &s, "m", vec![])
        };
        let memory = req(true).with_checks(&s);
        assert!(memory.stream_options.is_none() && memory.tools.is_none(), "{memory:?}");
        let agent = req(false).with_checks(&s);
        assert!(agent.tools.is_some(), "the agent's tools stay: the refusal is shown, not hidden");
        let other = ChatCompletionRequest { model: "n".into(), ..req(true) }.with_checks(&s);
        assert!(other.stream_options.is_some() && other.tools.is_some(), "another model is not affected");
    }

    #[test]
    fn a_refused_part_is_left_out_for_that_server_and_model_from_then_on() {
        let client = OpenAiClient::new();
        let req = ChatCompletionRequest {
            model: "m".into(),
            stream_options: usage_option(),
            tools: Some(vec![]),
            tool_choice: Some(serde_json::json!("auto")),
            optional_tools: true,
            ..Default::default()
        };
        let same = client.without_declined("http://a/v1", req.clone());
        assert!(same.stream_options.is_some() && same.tools.is_some());
        client.remember_declined("http://a/v1", "m", Optional::StreamOptions);
        let simpler = client.without_declined("http://a/v1", req.clone());
        assert!(simpler.stream_options.is_none());
        assert!(simpler.tools.is_some());
        client.remember_declined("http://a/v1", "m", Optional::Tools);
        let text = client.without_declined("http://a/v1", req.clone());
        assert!(text.tools.is_none() && text.tool_choice.is_none());
        // Other servers and models are not affected; tools a run needs are never dropped.
        assert!(client.without_declined("http://b/v1", req.clone()).stream_options.is_some());
        let needed = ChatCompletionRequest { optional_tools: false, ..req };
        assert!(client.without_declined("http://a/v1", needed).tools.is_some());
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
    async fn ollama_gets_a_tools_picture_inside_the_tool_result() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/version"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"version": "0.40.25"})))
            .expect(1)
            .mount(&server)
            .await;
        let client = OpenAiClient::new();
        let sent = client.for_server(&server.uri(), after_a_tool("agent.picture")).await;
        let sent = serde_json::to_value(&sent.messages).unwrap();
        assert_eq!(sent.as_array().unwrap().len(), 2, "no user message of its own: {sent}");
        assert_eq!(sent[1]["role"], "tool");
        assert_eq!(sent[1]["tool_call_id"], "c1");
        assert_eq!(sent[1]["content"][0]["text"], format!("done\n{}", tr!("agent.picture")));
        assert_eq!(sent[1]["content"][1]["type"], "image_url");
        // The note left where an older picture was goes the same way; the answer is asked once.
        let older = client.for_server(&server.uri(), after_a_tool("agent.picture-old")).await;
        assert_eq!(older.messages.len(), 2);
        assert_eq!(older.messages[1].content, Some(format!("done\n{}", tr!("agent.picture-old"))));
    }

    #[tokio::test]
    async fn other_servers_get_the_picture_as_a_message_of_its_own() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        // Not found, and LM Studio's "200 with an error" for an unknown endpoint.
        for answer in [
            ResponseTemplate::new(404),
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"error": "Unexpected endpoint"})),
        ] {
            let server = MockServer::start().await;
            Mock::given(method("GET")).and(path("/api/version")).respond_with(answer).mount(&server).await;
            let sent = OpenAiClient::new().for_server(&server.uri(), after_a_tool("agent.picture")).await;
            assert_eq!(sent.messages.len(), 3);
            assert!(sent.messages[1].images.is_empty());
        }
    }

    /// A tool result followed by what `agent::show_pictures` adds.
    fn after_a_tool(note: &str) -> ChatCompletionRequest {
        let mut call = ChatMessage::assistant("");
        call.tool_calls = Some(serde_json::json!([]));
        let mut result = ChatMessage::assistant("done");
        result.role = "tool".into();
        result.tool_call_id = Some("c1".into());
        let mut picture = ChatMessage::user(&tr!(note));
        if note == "agent.picture" {
            picture.images = vec!["data:image/jpeg;base64,AA==".into()];
        }
        ChatCompletionRequest { model: "m".into(), messages: vec![call, result, picture], ..Default::default() }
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

    /// TabbyAPI lists the models without their window; the loaded model's `/model` has it.
    #[tokio::test]
    async fn model_context_asks_for_the_loaded_model_when_the_list_does_not_say() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"data":[{"id":"qwen"}]})))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/model"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({"id":"qwen","parameters":{"max_seq_len":199936}})),
            )
            .mount(&server)
            .await;
        let client = OpenAiClient::new();
        let s = settings(&format!("{}/v1", server.uri()));
        assert_eq!(client.model_context(&s, "qwen").await.unwrap(), Some(199936));
        assert_eq!(client.model_context(&s, "other").await.unwrap(), None, "another model is loaded");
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
        assert_eq!(req(&s, "llama-3.3-70b")["reasoning_effort"], "high");
    }

    fn qwen_request(s: &AppSettings, model: &str, messages: Vec<ChatMessage>) -> serde_json::Value {
        let req = ChatCompletionRequest { model: model.into(), messages, ..Default::default() };
        serde_json::to_value(req.with_sampling(s)).unwrap()
    }

    fn with_reasoning(mut m: ChatMessage, reasoning: &str) -> ChatMessage {
        m.reasoning = Some(reasoning.into());
        m
    }

    #[test]
    fn other_models_get_exactly_the_request_they_got_before() {
        let s = AppSettings::default();
        let messages = vec![
            ChatMessage::user("pytanie"),
            with_reasoning(ChatMessage::assistant("krok"), "myślę"),
            ChatMessage::user("dalej"),
            with_reasoning(ChatMessage::assistant("krok 2"), "myślę dalej"),
        ];
        let sent = qwen_request(&s, "gemma-3-27b-it", messages);
        for key in ["top_k", "chat_template_kwargs", "reasoning_effort"] {
            assert!(sent.get(key).is_none(), "{key}: {sent}");
        }
        assert!(!sent.to_string().contains("reasoning_content"), "{sent}");
    }

    #[test]
    fn gemma4_thinking_is_a_switch_in_its_template_and_left_out_by_default() {
        let mut s = AppSettings::default();
        let plain = qwen_request(&s, "gemma-4-31b-it", vec![]);
        assert!(plain.get("chat_template_kwargs").is_none() && plain.get("reasoning_effort").is_none(), "{plain}");
        s.reasoning_effort = "on".into();
        let on = qwen_request(&s, "google/gemma-4-31b-it", vec![]);
        assert_eq!(on["chat_template_kwargs"], serde_json::json!({"enable_thinking": true}));
        assert!(on.get("reasoning_effort").is_none(), "never a level's name: {on}");
        s.reasoning_effort = "none".into();
        let off = qwen_request(&s, "Gemma4-12B", vec![]);
        assert_eq!(off["chat_template_kwargs"], serde_json::json!({"enable_thinking": false}));
        assert!(off.get("reasoning_effort").is_none() && off.get("top_k").is_none(), "{off}");
        // A level Gemma does not offer is not sent at all.
        s.reasoning_effort = "high".into();
        let high = qwen_request(&s, "gemma-4-31b-it", vec![]);
        assert!(high.get("chat_template_kwargs").is_none() && high.get("reasoning_effort").is_none(), "{high}");
    }

    #[test]
    fn qwen_gets_the_top_k_its_authors_recommend() {
        let s = AppSettings::default();
        assert_eq!(qwen_request(&s, "Qwen3.6-27B", vec![])["top_k"], 20);
        assert_eq!(qwen_request(&s, "qwen4-35b-a3b", vec![])["top_k"], 20);
    }

    #[test]
    fn qwen4_hears_the_thinking_level_through_its_template_too() {
        let mut s = AppSettings::default();
        s.reasoning_effort = "xhigh".into();
        let high = qwen_request(&s, "Qwen4-35B-A3B", vec![]);
        assert_eq!(high["reasoning_effort"], "xhigh");
        assert_eq!(high["chat_template_kwargs"], serde_json::json!({"reasoning_effort": "xhigh"}));
        // Qwen4's template knows `off`, never `none` (it answers 400 to that), and a top-level
        // `none` could reach the template on some servers: only the template hears it.
        s.reasoning_effort = "none".into();
        let off = qwen_request(&s, "Qwen4-35B-A3B", vec![]);
        assert!(off.get("reasoning_effort").is_none(), "{off}");
        assert_eq!(
            off["chat_template_kwargs"],
            serde_json::json!({"enable_thinking": false, "reasoning_effort": "off"})
        );
        // A level of the user's own list the template does not know stays out of it.
        s.model_efforts = vec![crate::config::ModelEfforts { model: "qwen4*".into(), levels: vec!["medium".into()] }];
        s.reasoning_effort = "medium".into();
        let own = qwen_request(&s, "Qwen4-35B-A3B", vec![]);
        assert_eq!(own["reasoning_effort"], "medium");
        assert!(own.get("chat_template_kwargs").is_none(), "{own}");
        s.model_efforts.clear();
        s.reasoning_effort = "none".into();
        // Qwen3 knows only on and off.
        assert_eq!(
            qwen_request(&s, "Qwen3.6-27B", vec![])["chat_template_kwargs"],
            serde_json::json!({"enable_thinking": false})
        );
        s.reasoning_effort = "high".into();
        assert!(qwen_request(&s, "Qwen3.6-27B", vec![]).get("reasoning_effort").is_none());
    }

    #[test]
    fn qwen_gets_back_the_reasoning_of_this_replys_steps_only() {
        let s = AppSettings::default();
        let sent = qwen_request(
            &s,
            "Qwen3.6-27B",
            vec![
                ChatMessage::user("pierwsze"),
                with_reasoning(ChatMessage::assistant("stara odpowiedź"), "stare myśli"),
                ChatMessage::user("drugie"),
                with_reasoning(ChatMessage::assistant(""), "plan: najpierw plik"),
            ],
        );
        assert!(sent["messages"][1].get("reasoning_content").is_none(), "the template drops older turns' thinking");
        assert_eq!(sent["messages"][3]["reasoning_content"], "plan: najpierw plik");
    }

    #[test]
    fn a_picture_shown_by_the_agent_does_not_take_back_the_thinking_of_earlier_steps() {
        let s = AppSettings::default();
        let mut picture = ChatMessage::user(&tr!("agent.picture"));
        picture.images = vec!["data:image/png;base64,AAAA".into()];
        let sent = qwen_request(
            &s,
            "Qwen3.6-27B",
            vec![
                ChatMessage::user("pytanie"),
                with_reasoning(ChatMessage::assistant(""), "krok pierwszy"),
                picture,
                with_reasoning(ChatMessage::assistant(""), "krok drugi"),
                ChatMessage::user(&tr!("agent.picture-old")),
            ],
        );
        assert_eq!(sent["messages"][1]["reasoning_content"], "krok pierwszy");
        assert_eq!(sent["messages"][3]["reasoning_content"], "krok drugi");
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

    /// The server of the live tests: `LLLM_LIVE_BASE`, `LLLM_LIVE_MODEL` and, for a server with
    /// a key, `LLLM_LIVE_KEY`.
    fn live() -> (String, String, AppSettings) {
        let base = std::env::var("LLLM_LIVE_BASE").expect("set LLLM_LIVE_BASE");
        let model = std::env::var("LLLM_LIVE_MODEL").expect("set LLLM_LIVE_MODEL");
        let mut s = settings(&base);
        s.api_key = std::env::var("LLLM_LIVE_KEY").unwrap_or_default();
        (base, model, s)
    }

    /// Against a real server: `LLLM_LIVE_BASE=http://127.0.0.1:1234 LLLM_LIVE_MODEL=<id>
    /// cargo test live_server -- --ignored`
    #[tokio::test]
    #[ignore]
    async fn live_server_chat_reasoning_and_tool_call() {
        use crate::cancel::CancelToken;
        use crate::stream::{consume_stream, StreamOutcome};
        let (base, model, s) = live();
        let client = OpenAiClient::new();

        let st = client.test_connection(&base, &s.api_key).await;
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
        let (_, model, s) = live();
        let client = OpenAiClient::new();
        let tools = AgentTools::new(vec![]);
        let keep_reasoning = crate::model_family::family(&model).is_some_and(|f| f.keeps_reasoning());
        let run = run_agent(
            &[ChatMessage::user("Która jest teraz godzina? Użyj narzędzia get_local_time i podaj wynik.")],
            &tools,
            crate::agent::Limits { steps: crate::agent::MAX_AGENT_STEPS, context: None, keep_reasoning },
            |messages, specs| {
                let (client, s, model) = (&client, s.clone(), model.clone());
                async move {
                    let req = ChatCompletionRequest {
                        model,
                        messages,
                        stream: true,
                        temperature: 0.2,
                        top_p: 0.95,
                        max_tokens: Some(4000),
                        tools: Some(specs),
                        tool_choice: None,
                        stream_options: None,
                        ..Default::default()
                    }
                    .with_sampling(&s);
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

    /// Several steps with arguments: the model has to look around a folder before it can answer,
    /// and each step's reasoning goes back to a family that wants it.
    #[tokio::test]
    #[ignore]
    async fn live_server_agent_takes_several_steps_with_arguments() {
        use crate::agent::{run_agent, Approval};
        use crate::cancel::CancelToken;
        use crate::mcp_client::AgentTools;
        use crate::stream::consume_stream;
        let (_, model, mut s) = live();
        if crate::config::effort_levels_for(&s, &model).iter().any(|l| l == "xhigh") {
            s.reasoning_effort = "xhigh".into();
        }
        // Steps so far that thought, and requests that sent fewer of those thoughts back.
        let thought = std::sync::Mutex::new(0usize);
        let short = std::sync::Mutex::new(Vec::new());
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::create_dir(dir.path().join("notatki")).unwrap();
        std::fs::write(dir.path().join("notatki").join("hasło-dnia.txt"), "Hasło dnia: zielona-wiewiórka-42").unwrap();
        std::fs::write(dir.path().join("README.md"), "Projekt testowy.").unwrap();
        let client = OpenAiClient::new();
        let tools = AgentTools::new(vec![]);
        let keep_reasoning = crate::model_family::family(&model).is_some_and(|f| f.keeps_reasoning());
        let question = format!(
            "W folderze {} jest gdzieś plik z hasłem dnia. Znajdź go narzędziami i podaj samo hasło.",
            dir.path().display()
        );
        let run = run_agent(
            &[ChatMessage::user(&question)],
            &tools,
            crate::agent::Limits { steps: 12, context: None, keep_reasoning },
            |messages, specs| {
                let (client, s, model, thought, short) = (&client, s.clone(), model.clone(), &thought, &short);
                async move {
                    let sent_back = messages.iter().filter(|m| m.reasoning.is_some()).count();
                    let req = ChatCompletionRequest {
                        model,
                        messages,
                        stream: true,
                        temperature: 0.2,
                        top_p: 0.95,
                        max_tokens: Some(4000),
                        tools: Some(specs),
                        ..Default::default()
                    }
                    .with_sampling(&s);
                    let kept = req.messages.iter().filter(|m| m.reasoning.is_some()).count();
                    println!("request: {} messages, reasoning on {sent_back}, sent {kept}", req.messages.len());
                    let expected = if keep_reasoning { *thought.lock().unwrap() } else { 0 };
                    if kept != expected {
                        short.lock().unwrap().push((req.messages.len(), kept, expected));
                    }
                    let res = client.start_chat_stream(&s, req).await.map_err(|e| e.to_string())?;
                    let out = consume_stream(res.bytes_stream(), &CancelToken::new(), |_| {}).await;
                    if let Ok(crate::stream::StreamOutcome::Completed(r)) = &out {
                        println!("  reply: reasoning {} chars, {} calls", r.reasoning.len(), r.tool_calls.len());
                        if !r.reasoning.trim().is_empty() && !r.tool_calls.is_empty() {
                            *thought.lock().unwrap() += 1;
                        }
                    }
                    out
                }
            },
            |_, _| async { Approval::Allow },
            Vec::new,
            |e| {
                if let crate::agent::AgentEvent::ToolStarted { step, call } = e {
                    println!("step {step}: {} {}", call.name, call.arguments);
                }
            },
        )
        .await;
        println!("answer: {:?}", run.text);
        assert_eq!(run.error, None);
        assert!(run.text.contains("zielona-wiewiórka-42"), "{:?}", run.text);
        let steps = run.transcript.iter().filter(|e| e.message.role == "tool").count();
        assert!(steps >= 2, "found it in {steps} tool calls");
        // (messages, reasoning sent, steps that thought before it)
        assert_eq!(*short.lock().unwrap(), vec![], "every earlier step's reasoning goes back");
    }

    /// Every thinking level the app offers for the live model is one its server accepts.
    #[tokio::test]
    #[ignore]
    async fn live_server_takes_every_thinking_level_offered() {
        use crate::cancel::CancelToken;
        use crate::stream::{consume_stream, StreamOutcome};
        let (_, model, mut s) = live();
        let client = OpenAiClient::new();
        for level in crate::config::effort_levels_for(&s, &model) {
            s.reasoning_effort = level.clone();
            let req = ChatCompletionRequest {
                model: model.clone(),
                messages: vec![ChatMessage::user("Ile to 17*23? Odpowiedz samą liczbą.")],
                stream: true,
                temperature: 0.2,
                top_p: 0.95,
                max_tokens: Some(3000),
                ..Default::default()
            }
            .with_sampling(&s);
            let res = client.start_chat_stream(&s, req).await;
            let res = res.unwrap_or_else(|e| panic!("level {level}: {e}"));
            let Ok(StreamOutcome::Completed(reply)) =
                consume_stream(res.bytes_stream(), &CancelToken::new(), |_| {}).await
            else {
                panic!("level {level}: no answer")
            };
            println!("{level}: {:?} | reasoning {} chars", reply.content, reply.reasoning.len());
            assert!(reply.content.contains("391"), "level {level}: {:?}", reply.content);
        }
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
