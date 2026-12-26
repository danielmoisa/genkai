use crate::domain::{llm::LlmProvider, project::ProjectConfig};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize, Default, PartialEq, PartialOrd)]
pub struct Config {
    #[serde(default)]
    pub llm_provider: Vec<LlmProviderConfig>,
    #[serde(default)]
    pub providers: Vec<ProviderConfig>,
    #[serde(default)]
    pub projects: Vec<ProjectConfig>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, PartialOrd)]
pub struct LlmProviderConfig {
    pub name: LlmProvider,
    pub api_key: String,
    #[serde(default)]
    pub base_url: Option<String>,
    pub models: Vec<String>,
}

/// A provider entry that can point at any OpenAI-compatible endpoint.
///
/// API keys are never stored here. They are read from `.env` or the process
/// environment using `api_key_env`, a built-in preset env var, or
/// `<ID>_API_KEY`.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, PartialOrd)]
pub struct ProviderConfig {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub api_key_env: Option<String>,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub models: Vec<String>,
}

impl Config {
    pub fn llm_provider_config(&self, name: LlmProvider) -> Option<&LlmProviderConfig> {
        self.llm_provider
            .iter()
            .find(|provider| provider.name == name)
    }

    pub fn provider_config(&self, id: &str) -> Option<&ProviderConfig> {
        self.providers.iter().find(|provider| provider.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> Config {
        Config {
            llm_provider: vec![LlmProviderConfig {
                name: LlmProvider::OpenAiCompatible,
                api_key: "test-key".to_string(),
                base_url: None,
                models: vec!["qwen2.5-coder:7b".to_string()],
            }],
            providers: Vec::new(),
            projects: Vec::new(),
        }
    }

    #[test]
    fn looks_up_provider_config() {
        let config = config();
        let provider = config
            .llm_provider_config(LlmProvider::OpenAiCompatible)
            .expect("provider config should exist");
        assert_eq!(provider.api_key, "test-key");
        assert_eq!(provider.models, vec!["qwen2.5-coder:7b"]);
    }

    #[test]
    fn deserializes_provider_config() {
        let config: Config = serde_json::from_str(
            r#"{
                "providers": [
                    {"id":"openrouter","models":["anthropic/claude-sonnet-4"]},
                    {"id":"ollama","base_url":"http://localhost:11434/v1","models":["qwen2.5-coder:7b"]}
                ]
            }"#,
        )
        .unwrap();
        assert_eq!(config.providers.len(), 2);
        assert_eq!(
            config.provider_config("openrouter").unwrap().models.len(),
            1
        );
        assert_eq!(
            config
                .provider_config("ollama")
                .unwrap()
                .base_url
                .as_deref(),
            Some("http://localhost:11434/v1")
        );
    }

    #[test]
    fn ignores_legacy_inline_api_key_field() {
        let config: Config = serde_json::from_str(
            r#"{"providers":[{"id":"custom","api_key":"old","models":["m"]}]}"#,
        )
        .unwrap();
        assert_eq!(config.providers[0].id, "custom");
        assert_eq!(config.providers[0].api_key_env, None);
    }

    #[test]
    fn deserializes_minimal_config() {
        let config: Config = serde_json::from_str(
            r#"{"llm_provider":[{"name":"OpenAiCompatible","api_key":"k","models":["m"]}]}"#,
        )
        .unwrap();
        assert_eq!(config.projects.len(), 0);
        assert_eq!(config.llm_provider.len(), 1);
        assert_eq!(config.llm_provider[0].base_url, None);
    }
}
