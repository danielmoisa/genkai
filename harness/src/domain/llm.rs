use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Llm {
    pub name: String,
    pub provider: LlmProvider,
}

#[derive(Eq, Debug, Clone, Deserialize, Serialize, Default, PartialEq, PartialOrd, Ord)]
pub enum LLmProvier {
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
