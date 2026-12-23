use crate::domain::{llm::LlmProvider, project::ProjectConfig};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize, Default, PartialEq, PartialOrd)]
pub struct Config {
    #[serde(default)]
    pub llm_provider: Vec<LlmProviderConfig>,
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

impl Config {
    pub fn llm_provider_config(&self, name: LlmProvider) -> Option<&LlmProviderConfig> {
        self.llm_provider
            .iter()
            .find(|provider| provider.name == name)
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
