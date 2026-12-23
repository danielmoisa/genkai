use std::fmt;

use serde::{Deserialize, Serialize};

pub const DEFAULT_BASE_URL: &str = "http://localhost:11434/v1";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Llm {
    pub name: String,
    pub provider: LlmProvider,
}

#[derive(Eq, Debug, Clone, Deserialize, Serialize, Default, PartialEq, PartialOrd, Ord)]
pub enum LlmProvider {
    #[default]
    OpenAiCompatible,
}

impl LlmProvider {
    pub fn as_str(&self) -> &'static str {
        match self {
            LlmProvider::OpenAiCompatible => "OpenAI-compatible",
        }
    }

    pub fn default_model(&self) -> &'static str {
        match self {
            LlmProvider::OpenAiCompatible => "qwen2.5-coder:7b",
        }
    }
}

impl fmt::Display for LlmProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_metadata() {
        let provider = LlmProvider::OpenAiCompatible;
        assert_eq!(provider.as_str(), "OpenAI-compatible");
        assert_eq!(provider.default_model(), "qwen2.5-coder:7b");
        assert_eq!(provider.to_string(), "OpenAI-compatible");
    }

    #[test]
    fn provider_round_trips_through_json() {
        let provider: LlmProvider = serde_json::from_str(r#""OpenAiCompatible""#).unwrap();
        assert_eq!(provider, LlmProvider::OpenAiCompatible);
    }
}
