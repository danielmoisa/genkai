use crate::domain::{llm::LlmProvider, project::ProjectConfig};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize, Default, PartialEq, PartialOrd)]
pub struct Config {
    pub llm_provider: Vec<LlmProviderConfig>,
    pub projects: Vec<ProjectConfig>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, PartialOrd)]
pub struct LlmProviderConfig {
    pub name: LlmProvider,
    pub api_key: String,
    pub models: Vec<String>,
}

impl Config {
    pub fn llm_provider_config(&self, name: LlmProvider) -> Oprion<&LlmProviderConfig> {
        self.llm_providers
            .iter()
            .find(|provider| provider.name == name)
    }
}
