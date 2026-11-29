//! Agent loop: sends the conversation to the model, executes any requested
//! local tools, and feeds results back until the model returns plain text.

use crate::client::{ChatCompletionRequest, ChatMessage, OpenAiClient, ToolSpec};
use crate::tools::{ToolError, ToolOutcome};
use serde_json::Value;

pub trait ToolExecutor: Send + Sync {
    fn specs(&self) -> Vec<ToolSpec>;
    fn exec(&self, name: &str, args: &Value) -> Result<ToolOutcome, ToolError>;
}

/// Default executor backed by the built-in local tools.
pub struct LocalTools;

impl ToolExecutor for LocalTools {
    fn specs(&self) -> Vec<ToolSpec> {
        crate::tools::tool_specs()
    }
    fn exec(&self, name: &str, args: &Value) -> Result<ToolOutcome, ToolError> {
        crate::tools::execute(name, args)
    }
}

/// One completed agent round.
#[derive(Debug)]
pub struct AgentRound {
    /// Assistant text (empty if the model produced only tool calls).
    pub text: String,
    /// The assistant message, as it should be persisted.
    pub assistant_message: ChatMessage,
    /// Pairs of (tool message sent to the model, result) for every executed call,
    /// in call order. Persist these as `tool` role messages.
    pub tool_messages: Vec<(ChatMessage, ToolOutcome)>,
    /// Reasoning of all rounds (`reasoning_content` and `<think>` blocks), kept out of the answer.
    pub reasoning: String,
}

const MAX_AGENT_ROUNDS: usize = 8;

pub struct Agent {
    client: OpenAiClient,
}

impl Agent {
    pub fn new(client: OpenAiClient) -> Self {
        Self { client }
    }

    /// Runs the model with tools enabled. Returns when the model answers with plain text.
    pub async fn run(
        &self,
        settings: &crate::config::AppSettings,
        history: &[ChatMessage],
        model: &str,
        executor: &dyn ToolExecutor,
    ) -> Result<AgentRound, crate::client::ClientError> {
        let specs = executor.specs();

        let mut conversation: Vec<ChatMessage> = history.to_vec();
        let mut text = String::new();
        let mut tool_messages: Vec<(ChatMessage, ToolOutcome)> = Vec::new();
        let mut final_assistant: Option<ChatMessage> = None;
        let mut reasoning_parts: Vec<String> = Vec::new();

        for _round in 0..MAX_AGENT_ROUNDS {
            let req = ChatCompletionRequest {
                model: model.to_string(),
                messages: conversation.clone(),
                stream: false,
                temperature: settings.temperature,
                top_p: settings.top_p,
                max_tokens: crate::client::max_tokens_limit(settings.max_tokens),
                tools: if specs.is_empty() {
                    None
                } else {
                    Some(specs.clone())
                },
                tool_choice: None,
            };

            let response = self.client.chat_once(settings, req).await?;
            let choice = &response["choices"][0];
            let message: serde_json::Value = choice["message"].clone();
            // Reasoning never goes back to the model: strip it from the content.
            let (inline_reasoning, content) =
                crate::reasoning::split_think(message["content"].as_str().unwrap_or(""));
            let field_reasoning = message["reasoning_content"]
                .as_str()
                .or(message["reasoning"].as_str())
                .unwrap_or("")
                .trim();
            for r in [field_reasoning, inline_reasoning.as_str()] {
                if !r.is_empty() {
                    reasoning_parts.push(r.to_string());
                }
            }
            let tool_calls = message
                .get("tool_calls")
                .and_then(|t| t.as_array())
                .cloned()
                .unwrap_or_default();

            if tool_calls.is_empty() {
                final_assistant = Some(ChatMessage {
                    role: "assistant".into(),
                    content: Some(content.clone()),
                    name: None,
                    tool_calls: None,
                    tool_call_id: None,
                });
                text = content;
                break;
            }

            // Persist the assistant tool-call message, then execute each call.
            let assistant_msg = ChatMessage {
                role: "assistant".into(),
                content: (!content.is_empty()).then(|| content.clone()),
                name: None,
                tool_calls: Some(serde_json::Value::Array(tool_calls.clone())),
                tool_call_id: None,
            };
            conversation.push(assistant_msg);

            for tc in &tool_calls {
                let id = tc["id"].as_str().unwrap_or("").to_string();
                let name = tc["function"]["name"].as_str().unwrap_or("").to_string();
                let args: Value =
                    serde_json::from_str(tc["function"]["arguments"].as_str().unwrap_or("{}"))
                        .unwrap_or(Value::Object(Default::default()));

                // A failed/unknown tool is not fatal — report it back to the model.
                let result: ToolOutcome = match executor.exec(&name, &args) {
                    Ok(o) => o,
                    Err(e) => ToolOutcome::err(format!("tool failed: {e:?}")),
                };

                let tool_msg = ChatMessage {
                    role: "tool".into(),
                    content: Some(result.message.clone()),
                    name: Some(name.clone()),
                    tool_calls: None,
                    tool_call_id: Some(id.clone()),
                };
                conversation.push(tool_msg.clone());
                tool_messages.push((tool_msg, result));
            }

            // Continue the loop; the next model response may include more calls.
        }

        // Safety: if we exhausted rounds without a plain-text answer, surface the last signal.
        let final_assistant = final_assistant.unwrap_or(ChatMessage::assistant("Agent stopped after maximum rounds."));
        Ok(AgentRound {
            text: if text.is_empty() {
                final_assistant.content.clone().unwrap_or_default()
            } else {
                text.clone()
            },
            assistant_message: final_assistant,
            tool_messages,
            reasoning: reasoning_parts.join("\n\n"),
        })
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppSettings;
    use serde_json::json;
    use wiremock::matchers::{body_string_contains, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    /// Records calls and returns canned outcomes per call-order.
    #[derive(Default)]
    struct FakeTools {
        calls: std::sync::Mutex<Vec<(String, Value)>>,
        outcomes: Vec<ToolOutcome>,
    }
    impl FakeTools {
        fn with_outcomes(outcomes: Vec<ToolOutcome>) -> Self {
            Self {
                calls: std::sync::Mutex::new(Vec::new()),
                outcomes,
            }
        }
        fn call_log(&self) -> Vec<(String, Value)> {
            self.calls.lock().unwrap().clone()
        }
    }
    impl ToolExecutor for FakeTools {
        fn specs(&self) -> Vec<ToolSpec> {
            use crate::client::ToolFunctionSpec;
            vec![ToolSpec {
                r#type: "function".into(),
                function: ToolFunctionSpec {
                    name: "probe".into(),
                    description: None,
                    parameters: json!({ "type": "object" }),
                },
            }]
        }
        fn exec(&self, name: &str, args: &Value) -> Result<ToolOutcome, ToolError> {
            self.calls
                .lock()
                .unwrap()
                .push((name.to_string(), args.clone()));
            Ok(self.outcomes.first().cloned().unwrap_or(ToolOutcome::ok("ok")))
        }
    }

    fn settings(addr: &std::net::SocketAddr) -> AppSettings {
        let mut s = AppSettings::default();
        s.api_base = format!("http://{addr}/v1");
        s
    }

    fn assistant_json(content: &str, tool_calls: Vec<serde_json::Value>) -> serde_json::Value {
        let mut m = json!({ "role": "assistant", "content": content });
        if !tool_calls.is_empty() {
            m["tool_calls"] = json!(tool_calls);
        }
        json!({ "choices": [{ "message": m, "finish_reason": "stop" }] })
    }

    #[tokio::test]
    async fn no_tool_calls_returns_text_immediately() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(
                assistant_json("hi there", vec![]),
            ))
            .expect(1)
            .mount(&server)
            .await;

        let agent = Agent::new(OpenAiClient::new());
        let history = vec![ChatMessage::user("hello")];
        let round = agent
            .run(&settings(server.address()), &history, "qwen", &LocalTools)
            .await
            .unwrap();

        assert_eq!(round.text, "hi there");
        assert!(round.tool_messages.is_empty());
        assert!(round.assistant_message.tool_calls.is_none());
    }

    #[tokio::test]
    async fn think_block_is_kept_out_of_the_answer() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(assistant_json(
                "<think>Użytkownik się wita.</think>\n\nCześć!",
                vec![],
            )))
            .mount(&server)
            .await;

        let agent = Agent::new(OpenAiClient::new());
        let round = agent
            .run(&settings(server.address()), &[ChatMessage::user("hej")], "qwen", &LocalTools)
            .await
            .unwrap();

        assert_eq!(round.text, "Cześć!");
        assert_eq!(round.assistant_message.content.as_deref(), Some("Cześć!"));
        assert_eq!(round.reasoning, "Użytkownik się wita.");
    }

    #[tokio::test]
    async fn tool_calls_are_executed_and_result_returned_to_model() {
        let server = MockServer::start().await;
        // Round 1: model asks for a tool call.
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(
                assistant_json("", vec![json!({
                    "id": "call-1",
                    "type": "function",
                    "function": { "name": "probe", "arguments": "{\"x\":42}" }
                })]),
            ))
            .expect(1)
            .mount(&server)
            .await;
        // Round 2: the request body now carries the tool result, so we can
        // distinguish it from round 1.
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .and(body_string_contains("probe said 42"))
            .respond_with(ResponseTemplate::new(200).set_body_json(
                assistant_json("I probed the thing.", vec![]),
            ))
            // Higher priority than the round-1 mock so it wins when both match.
            .with_priority(1)
            .expect(1)
            .mount(&server)
            .await;

        let fake = FakeTools::with_outcomes(vec![ToolOutcome::ok("probe said 42")]);
        let agent = Agent::new(OpenAiClient::new());
        let history = vec![ChatMessage::user("probe me")];
        let round = agent
            .run(&settings(server.address()), &history, "qwen", &fake)
            .await
            .unwrap();

        // Tool was executed exactly once with the parsed arguments.
        let calls = fake.call_log();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "probe");
        assert_eq!(calls[0].1, json!({ "x": 42 }));

        // Tool message carried the id of the call.
        assert_eq!(round.tool_messages.len(), 1);
        assert_eq!(round.tool_messages[0].0.tool_call_id.as_deref(), Some("call-1"));
        assert_eq!(round.tool_messages[0].1.message, "probe said 42");

        // Final text from the second model round.
        assert_eq!(round.text, "I probed the thing.");
    }

    #[tokio::test]
    async fn tool_error_is_reported_to_model_not_fatal() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(
                assistant_json("", vec![json!({
                    "id": "c2",
                    "type": "function",
                    "function": { "name": "does_not_exist", "arguments": "{}" }
                })]),
            ))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .and(body_string_contains("tool failed"))
            .respond_with(ResponseTemplate::new(200).set_body_json(
                assistant_json("Sorry, I hit a problem.", vec![]),
            ))
            .with_priority(1)
            .expect(1)
            .mount(&server)
            .await;

        let agent = Agent::new(OpenAiClient::new());
        let history = vec![ChatMessage::user("try bad tool")];
        let round = agent
            .run(&settings(server.address()), &history, "qwen", &LocalTools)
            .await
            .unwrap();

        assert!(!round.tool_messages[0].1.ok, "tool error must be visible to the agent");
        assert_eq!(round.text, "Sorry, I hit a problem.");
    }
}
