use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Llm {
    pub name: String,
    pub provider: LlmProvider,
}

#[derive(Eq, Debug, Clone, Deserialize, Serialize, Default, PartialEq, PartialOrd, Ord)]
pub enum LlmProvider {
    #[default]
    Deepseek,
}

impl LlmProvider {
    pub fn as_str(&self) -> &'static str {
        match self {
            LlmProvider::Deepseek => "Deepseek",
        }
    }

    pub fn default_model(&self) -> &'static str {
        match self {
            LlmProvider::Deepseek => "deepseek-coder-6.7b-base",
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
    fn deepseek_provider_metadata() {
        let provider = LlmProvider::Deepseek;
        assert_eq!(provider.as_str(), "Deepseek");
        assert_eq!(provider.default_model(), "deepseek-coder-6.7b-base");
        assert_eq!(provider.to_string(), "Deepseek");
    }

    #[test]
    fn provider_round_trips_through_json() {
        let provider: LlmProvider = serde_json::from_str(r#""Deepseek""#).unwrap();
        assert_eq!(provider, LlmProvider::Deepseek);
    }
}
