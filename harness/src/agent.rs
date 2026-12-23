use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use deepseek_sdk::{
    DEFAULT_BASE_URL, DeepSeekClient, DeepSeekRequest,
    chat::{
        request::{ChatMessage, ChatRequestBuilder, Thinking, Tool, UserContent},
        response::ToolCall,
    },
};
use memory::SessionStore;
use serde::Deserialize;
use tokio::process::Command;
use uuid::Uuid;

use crate::{
    domain::{config::LlmProviderConfig, project::ProjectConfig},
    error::Error,
};

pub const BASH_TOOL_NAME: &str = "bash_command";
const DEFAULT_MAX_ITERATIONS: u32 = 20;
const DEFAULT_COMMAND_TIMEOUT_SECS: u64 = 60;
const MAX_TOOL_OUTPUT_CHARS: usize = 20_000;
pub const DEFAULT_SYSTEM_PROMPT: &str = "You are a coding agent working inside a local \
workspace. Use the bash_command tool to inspect files, write code, build, and test. \
Keep commands focused and return a concise final answer when the task is done.";

#[derive(Debug, Deserialize)]
struct BashArguments {
    command: String,
}

struct SessionBinding {
    store: SessionStore,
    session_id: Uuid,
}

pub struct Agent {
    client: DeepSeekClient,
    model: String,
    working_dir: PathBuf,
    messages: Vec<ChatMessage>,
    max_iterations: u32,
    command_timeout: Duration,
    session: Option<SessionBinding>,
}

impl Agent {
    pub fn new(
        api_key: impl Into<String>,
        base_url: impl Into<String>,
        model: impl Into<String>,
        working_dir: impl Into<PathBuf>,
    ) -> Self {
        Self {
            client: DeepSeekClient::new(api_key, base_url),
            model: model.into(),
            working_dir: working_dir.into(),
            messages: vec![ChatMessage::System {
                content: DEFAULT_SYSTEM_PROMPT.to_string(),
                name: None,
            }],
            max_iterations: DEFAULT_MAX_ITERATIONS,
            command_timeout: Duration::from_secs(DEFAULT_COMMAND_TIMEOUT_SECS),
            session: None,
        }
    }

    pub fn from_config(
        config: &LlmProviderConfig,
        model: impl Into<String>,
        working_dir: impl Into<PathBuf>,
    ) -> Self {
        let base_url = config
            .base_url
            .clone()
            .unwrap_or_else(|| DEFAULT_BASE_URL.clone());
        Self::new(config.api_key.clone(), base_url, model, working_dir)
    }

    pub fn with_system_prompt(mut self, prompt: impl Into<String>) -> Self {
        let system = ChatMessage::System {
            content: prompt.into(),
            name: None,
        };
        if self.messages.is_empty() {
            self.messages.push(system);
        } else {
            self.messages[0] = system;
        }
        self
    }

    pub fn with_project(self, project: &ProjectConfig) -> Self {
        let prompt = format!("{DEFAULT_SYSTEM_PROMPT}\n\n{}", project.prompt_context());
        self.with_system_prompt(prompt)
    }

    pub fn with_session(mut self, store: SessionStore, session_id: Uuid) -> Result<Self, Error> {
        if store.get_session(session_id)?.is_none() {
            return Err(memory::Error::SessionNotFound(session_id).into());
        }
        let stored = store.load_messages(session_id)?;
        if !stored.is_empty() {
            self.messages = stored;
        }
        self.session = Some(SessionBinding { store, session_id });
        Ok(self)
    }

    pub fn session_id(&self) -> Option<Uuid> {
        self.session.as_ref().map(|session| session.session_id)
    }

    pub fn with_max_iterations(mut self, max_iterations: u32) -> Self {
        self.max_iterations = max_iterations.max(1);
        self
    }

    pub fn with_command_timeout(mut self, timeout: Duration) -> Self {
        self.command_timeout = timeout;
        self
    }

    pub fn working_dir(&self) -> &Path {
        &self.working_dir
    }

    pub fn messages(&self) -> &[ChatMessage] {
        &self.messages
    }

    pub async fn run(&mut self, user_message: impl Into<String>) -> Result<String, Error> {
        self.push_message(ChatMessage::User {
            content: UserContent::text(user_message),
            name: None,
        })?;

        for _ in 0..self.max_iterations {
            let request = ChatRequestBuilder::default()
                .client(self.client.clone())
                .model(self.model.clone())
                .messages(self.messages.clone())
                .tool(bash_tool())
                .thinking(Thinking::disabled())
                .build()
                .map_err(|err| Error::RequestBuild(err.to_string()))?;

            let response = request.send().await?;
            let choice = response
                .choices
                .into_iter()
                .next()
                .ok_or(Error::EmptyResponse)?;
            let message = choice.message;
            let content = message.content.clone();
            let tool_calls = message.tool_calls.unwrap_or_default();

            self.push_message(ChatMessage::Assistant {
                content: content.clone(),
                name: None,
                tool_calls: if tool_calls.is_empty() {
                    None
                } else {
                    Some(tool_calls.clone())
                },
                prefix: None,
                reasoning_content: message.reasoning_content,
                server_tool_calls: None,
            })?;

            if tool_calls.is_empty() {
                return Ok(content.unwrap_or_default());
            }

            for call in tool_calls {
                let output = self.execute_tool_call(&call).await?;
                self.push_message(ChatMessage::Tool {
                    tool_call_id: call.id,
                    content: UserContent::text(output),
                })?;
            }
        }

        Err(Error::MaxIterations(self.max_iterations))
    }

    fn push_message(&mut self, message: ChatMessage) -> Result<(), Error> {
        self.messages.push(message);
        if let Some(session) = self.session.as_mut() {
            session
                .store
                .replace_messages(session.session_id, &self.messages)?;
        }
        Ok(())
    }

    async fn execute_tool_call(&self, call: &ToolCall) -> Result<String, Error> {
        if call.function.name != BASH_TOOL_NAME {
            return Err(Error::UnknownTool(call.function.name.clone()));
        }

        let args: BashArguments = serde_json::from_str(&call.function.arguments)
            .map_err(|err| Error::InvalidToolArguments(err.to_string()))?;
        self.execute_bash(&args.command).await
    }

    async fn execute_bash(&self, command: &str) -> Result<String, Error> {
        let output = tokio::time::timeout(
            self.command_timeout,
            Command::new("bash")
                .arg("-lc")
                .arg(command)
                .current_dir(&self.working_dir)
                .output(),
        )
        .await
        .map_err(|_| Error::CommandTimeout {
            command: command.to_string(),
            seconds: self.command_timeout.as_secs(),
        })?
        .map_err(|source| Error::Io {
            path: self.working_dir.clone(),
            source,
        })?;

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let exit_code = output.status.code().unwrap_or(-1);
        let combined = format!("exit_code: {exit_code}\nstdout:\n{stdout}\nstderr:\n{stderr}");
        Ok(truncate_output(combined, MAX_TOOL_OUTPUT_CHARS))
    }
}

fn bash_tool() -> Tool {
    Tool::new(
        BASH_TOOL_NAME,
        "Execute a bash command in the project working directory.",
        Some(serde_json::json!({
            "type": "object",
            "properties": {
                "command": {
                    "type": "string",
                    "description": "The bash command to execute."
                }
            },
            "required": ["command"]
        })),
    )
}

fn truncate_output(output: String, max_chars: usize) -> String {
    if output.chars().count() <= max_chars {
        return output;
    }
    let truncated: String = output.chars().take(max_chars).collect();
    format!("{truncated}\n...[output truncated]")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::llm::LlmProvider;
    use serde_json::json;
    use std::fs;

    fn test_agent(working_dir: PathBuf) -> Agent {
        Agent::new("test-key", "http://localhost:1", "test-model", working_dir)
    }

    #[test]
    fn from_config_uses_default_base_url() {
        let config = LlmProviderConfig {
            name: LlmProvider::Deepseek,
            api_key: "key".to_string(),
            base_url: None,
            models: vec!["model".to_string()],
        };
        let agent = Agent::from_config(&config, "model", ".");
        assert_eq!(agent.model, "model");
        assert_eq!(agent.working_dir, PathBuf::from("."));
    }

    #[tokio::test]
    async fn bash_tool_executes_in_working_dir() {
        let dir = std::env::temp_dir().join(format!("harness-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let agent = test_agent(dir.clone());
        let call = ToolCall::new(
            "call_1",
            BASH_TOOL_NAME,
            json!({"command": "pwd"}).to_string(),
        );

        let output = agent.execute_tool_call(&call).await.unwrap();

        assert!(output.contains("exit_code: 0"));
        assert!(output.contains(&dir.display().to_string()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn bash_tool_reports_nonzero_exit_without_failing() {
        let agent = test_agent(PathBuf::from("."));
        let call = ToolCall::new(
            "call_2",
            BASH_TOOL_NAME,
            json!({"command": "echo boom >&2; exit 3"}).to_string(),
        );

        let output = agent.execute_tool_call(&call).await.unwrap();

        assert!(output.contains("exit_code: 3"));
        assert!(output.contains("boom"));
    }

    #[tokio::test]
    async fn unknown_tool_is_rejected() {
        let agent = test_agent(PathBuf::from("."));
        let call = ToolCall::new("call_3", "missing_tool", "{}".to_string());

        let err = agent.execute_tool_call(&call).await.unwrap_err();
        assert!(matches!(err, Error::UnknownTool(name) if name == "missing_tool"));
    }

    #[test]
    fn truncate_output_respects_char_boundary() {
        let result = truncate_output("abcdef".to_string(), 3);
        assert_eq!(result, "abc\n...[output truncated]");
    }

    #[test]
    fn run_starts_with_system_message() {
        let agent = test_agent(PathBuf::from("."));
        assert_eq!(agent.messages().len(), 1);
    }

    #[test]
    fn with_project_adds_folder_context_to_system_prompt() {
        let project = ProjectConfig {
            name: "demo".to_string(),
            folders: vec![crate::domain::project::Folder {
                path: PathBuf::from("/tmp/demo"),
                context: Some("Demo project".to_string()),
            }],
        };
        let agent = test_agent(PathBuf::from(".")).with_project(&project);
        let ChatMessage::System { content, .. } = &agent.messages()[0] else {
            panic!("first message should be the system prompt");
        };
        assert!(content.contains("Project: demo"));
        assert!(content.contains("/tmp/demo"));
        assert!(content.contains("Demo project"));
    }

    #[test]
    fn with_session_loads_history_and_persists_new_messages() {
        let mut store = SessionStore::open_in_memory().unwrap();
        let session = store.create_session(Some("Persisted")).unwrap();
        let system = ChatMessage::System {
            content: "system".to_string(),
            name: None,
        };
        let prior_user = ChatMessage::User {
            content: UserContent::text("hello"),
            name: None,
        };
        store.append_message(session.id, &system).unwrap();
        store.append_message(session.id, &prior_user).unwrap();

        let mut agent = test_agent(PathBuf::from("."))
            .with_session(store, session.id)
            .unwrap();
        assert_eq!(agent.messages(), &[system, prior_user.clone()]);
        assert_eq!(agent.session_id(), Some(session.id));

        let new_user = ChatMessage::User {
            content: UserContent::text("next"),
            name: None,
        };
        agent.push_message(new_user.clone()).unwrap();

        let session = agent.session.as_ref().unwrap();
        let messages = session.store.load_messages(session.session_id).unwrap();
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[2], new_user);
    }
}
