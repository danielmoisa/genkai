use memory::chat::{ChatMessage, Thinking, Tool, ToolCall};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::Error;

#[derive(Clone, Debug)]
pub struct ChatClient {
    api_key: String,
    base_url: String,
    chat_url: String,
    http: reqwest::Client,
}

impl ChatClient {
    pub fn new(api_key: impl Into<String>, base_url: impl Into<String>) -> Self {
        let base_url = base_url.into().trim_end_matches('/').to_string();
        let chat_url = format!("{base_url}/chat/completions");
        Self {
            api_key: api_key.into(),
            base_url,
            chat_url,
            http: reqwest::Client::new(),
        }
    }

    fn authorized(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if self.api_key.trim().is_empty() {
            request
        } else {
            request.bearer_auth(&self.api_key)
        }
    }

    pub async fn complete(
        &self,
        model: &str,
        messages: &[ChatMessage],
        tools: &[Tool],
        thinking: Option<Thinking>,
    ) -> Result<CompletionMessage, Error> {
        let request = ChatCompletionRequest {
            model,
            messages,
            thinking,
            tools,
        };

        let response = self
            .authorized(self.http.post(&self.chat_url))
            .json(&request)
            .send()
            .await
            .map_err(|source| Error::Http(Box::new(source)))?;

        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|source| Error::Http(Box::new(source)))?;

        if !status.is_success() {
            return Err(Error::Api {
                status: status.as_u16(),
                body,
            });
        }

        parse_completion(&body)
    }

    /// Fetch available model ids from the provider's `/models` endpoint.
    pub async fn list_models(&self) -> Result<Vec<String>, Error> {
        let url = format!("{}/models", self.base_url);
        let response = self
            .authorized(self.http.get(url))
            .send()
            .await
            .map_err(|source| Error::Http(Box::new(source)))?;
        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|source| Error::Http(Box::new(source)))?;
        if !status.is_success() {
            return Err(Error::Api {
                status: status.as_u16(),
                body,
            });
        }
        parse_models(&body)
    }
}

#[derive(Debug, Deserialize)]
struct ModelsResponse {
    #[serde(default)]
    data: Vec<ModelEntry>,
}

#[derive(Debug, Deserialize)]
struct ModelEntry {
    id: String,
}

fn parse_models(body: &str) -> Result<Vec<String>, Error> {
    let response: ModelsResponse = serde_json::from_str(body).map_err(|source| Error::Decode {
        message: source.to_string(),
        body: body.to_string(),
    })?;
    let mut models: Vec<String> = response
        .data
        .into_iter()
        .map(|entry| entry.id.trim().to_string())
        .filter(|id| !id.is_empty())
        .collect();
    models.sort();
    models.dedup();
    Ok(models)
}

#[derive(Serialize)]
struct ChatCompletionRequest<'a> {
    model: &'a str,
    messages: &'a [ChatMessage],
    #[serde(skip_serializing_if = "Option::is_none")]
    thinking: Option<Thinking>,
    #[serde(skip_serializing_if = "slice_is_empty")]
    tools: &'a [Tool],
}

fn slice_is_empty<T>(slice: &&[T]) -> bool {
    slice.is_empty()
}

#[derive(Debug)]
pub struct CompletionMessage {
    pub content: Option<String>,
    pub reasoning_content: Option<String>,
    pub tool_calls: Vec<ToolCall>,
}

#[derive(Debug, Deserialize)]
struct ChatResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Debug, Deserialize)]
struct ChatChoice {
    message: ResponseMessage,
}

#[derive(Debug, Deserialize)]
struct ResponseMessage {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    reasoning_content: Option<String>,
    #[serde(default)]
    tool_calls: Vec<ResponseToolCall>,
}

#[derive(Debug, Deserialize)]
struct ResponseToolCall {
    #[serde(default)]
    id: Option<String>,
    function: ResponseFunction,
}

#[derive(Debug, Deserialize)]
struct ResponseFunction {
    name: String,
    #[serde(default)]
    arguments: Option<serde_json::Value>,
}

fn parse_completion(body: &str) -> Result<CompletionMessage, Error> {
    let response: ChatResponse = serde_json::from_str(body).map_err(|source| Error::Decode {
        message: source.to_string(),
        body: body.to_string(),
    })?;
    let choice = response
        .choices
        .into_iter()
        .next()
        .ok_or(Error::EmptyResponse)?;
    let tool_calls = choice
        .message
        .tool_calls
        .into_iter()
        .map(ResponseToolCall::into_sdk_tool_call)
        .collect();

    Ok(CompletionMessage {
        content: choice.message.content,
        reasoning_content: choice.message.reasoning_content,
        tool_calls,
    })
}

impl ResponseToolCall {
    fn into_sdk_tool_call(self) -> ToolCall {
        let arguments = match self.function.arguments {
            Some(serde_json::Value::String(value)) => value,
            Some(serde_json::Value::Null) | None => "{}".to_string(),
            Some(value) => value.to_string(),
        };
        let id = self
            .id
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| format!("call_{}", Uuid::new_v4()));
        ToolCall::new(id, self.function.name, arguments)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ollama_response_without_cache_usage_fields() {
        let body = r#"{
            "id": "chatcmpl-1",
            "object": "chat.completion",
            "created": 1798022953,
            "model": "qwen2.5-coder:7b",
            "system_fingerprint": "fp_ollama",
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": "ready"},
                "finish_reason": "stop"
            }],
            "usage": {
                "prompt_tokens": 199,
                "prompt_tokens_details": {"cached_tokens": 0},
                "completion_tokens": 2,
                "total_tokens": 201
            }
        }"#;

        let message = parse_completion(body).unwrap();

        assert_eq!(message.content.as_deref(), Some("ready"));
        assert!(message.tool_calls.is_empty());
    }

    #[test]
    fn parses_tool_calls_with_string_and_object_arguments() {
        let body = r#"{
            "choices": [{
                "message": {
                    "role": "assistant",
                    "content": null,
                    "tool_calls": [
                        {
                            "id": "call_1",
                            "type": "function",
                            "function": {
                                "name": "bash_command",
                                "arguments": "{\"command\":\"ls\"}"
                            }
                        },
                        {
                            "type": "function",
                            "function": {
                                "name": "bash_command",
                                "arguments": {"command": "pwd"}
                            }
                        }
                    ]
                }
            }]
        }"#;

        let message = parse_completion(body).unwrap();

        assert_eq!(message.tool_calls.len(), 2);
        assert_eq!(message.tool_calls[0].id, "call_1");
        assert_eq!(message.tool_calls[0].function.name, "bash_command");
        assert_eq!(
            message.tool_calls[0].function.arguments,
            r#"{"command":"ls"}"#
        );
        assert_eq!(
            message.tool_calls[1].function.arguments,
            r#"{"command":"pwd"}"#
        );
        assert!(!message.tool_calls[1].id.is_empty());
    }

    #[test]
    fn empty_choices_is_an_error() {
        let err = parse_completion(r#"{"choices": []}"#).unwrap_err();
        assert!(matches!(err, Error::EmptyResponse));
    }

    #[test]
    fn parses_sorted_unique_model_ids() {
        let models = parse_models(
            r#"{"data":[{"id":"b-model"},{"id":"a-model"},{"id":"b-model"}]}"#,
        )
        .unwrap();
        assert_eq!(models, vec!["a-model", "b-model"]);
    }
}
