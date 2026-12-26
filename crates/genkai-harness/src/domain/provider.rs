use serde::{Deserialize, Serialize};

/// Built-in OpenAI-compatible provider presets.
///
/// Every preset uses the same OpenAI Chat Completions wire format. Only the
/// base URL, default env var name, and default model differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProviderPreset {
    OpenAi,
    Anthropic,
    Gemini,
    DeepSeek,
    Groq,
    Xai,
    OpenRouter,
    Together,
    Mistral,
    Ollama,
    LmStudio,
    LlamaCpp,
    Vllm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderPresetSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub base_url: &'static str,
    pub env_var: Option<&'static str>,
    pub default_model: Option<&'static str>,
}

impl ProviderPreset {
    pub const ALL: [Self; 13] = [
        Self::OpenAi,
        Self::Anthropic,
        Self::Gemini,
        Self::DeepSeek,
        Self::Groq,
        Self::Xai,
        Self::OpenRouter,
        Self::Together,
        Self::Mistral,
        Self::Ollama,
        Self::LmStudio,
        Self::LlamaCpp,
        Self::Vllm,
    ];

    pub fn spec(self) -> ProviderPresetSpec {
        match self {
            Self::OpenAi => ProviderPresetSpec {
                id: "openai",
                name: "OpenAI",
                base_url: "https://api.openai.com/v1",
                env_var: Some("OPENAI_API_KEY"),
                default_model: Some("gpt-4.1-mini"),
            },
            Self::Anthropic => ProviderPresetSpec {
                id: "anthropic",
                name: "Anthropic",
                base_url: "https://api.anthropic.com/v1",
                env_var: Some("ANTHROPIC_API_KEY"),
                default_model: Some("claude-3-5-sonnet-latest"),
            },
            Self::Gemini => ProviderPresetSpec {
                id: "gemini",
                name: "Google Gemini",
                base_url: "https://generativelanguage.googleapis.com/v1beta/openai",
                env_var: Some("GEMINI_API_KEY"),
                default_model: Some("gemini-2.0-flash"),
            },
            Self::DeepSeek => ProviderPresetSpec {
                id: "deepseek",
                name: "DeepSeek",
                base_url: "https://api.deepseek.com/v1",
                env_var: Some("DEEPSEEK_API_KEY"),
                default_model: Some("deepseek-chat"),
            },
            Self::Groq => ProviderPresetSpec {
                id: "groq",
                name: "Groq",
                base_url: "https://api.groq.com/openai/v1",
                env_var: Some("GROQ_API_KEY"),
                default_model: Some("llama-3.3-70b-versatile"),
            },
            Self::Xai => ProviderPresetSpec {
                id: "xai",
                name: "xAI",
                base_url: "https://api.x.ai/v1",
                env_var: Some("XAI_API_KEY"),
                default_model: Some("grok-2-latest"),
            },
            Self::OpenRouter => ProviderPresetSpec {
                id: "openrouter",
                name: "OpenRouter",
                base_url: "https://openrouter.ai/api/v1",
                env_var: Some("OPENROUTER_API_KEY"),
                default_model: Some("openai/gpt-4o-mini"),
            },
            Self::Together => ProviderPresetSpec {
                id: "together",
                name: "Together",
                base_url: "https://api.together.xyz/v1",
                env_var: Some("TOGETHER_API_KEY"),
                default_model: Some("meta-llama/Llama-3.3-70B-Instruct-Turbo"),
            },
            Self::Mistral => ProviderPresetSpec {
                id: "mistral",
                name: "Mistral",
                base_url: "https://api.mistral.ai/v1",
                env_var: Some("MISTRAL_API_KEY"),
                default_model: Some("mistral-small-latest"),
            },
            Self::Ollama => ProviderPresetSpec {
                id: "ollama",
                name: "Ollama",
                base_url: "http://localhost:11434/v1",
                env_var: None,
                default_model: Some("qwen2.5-coder:7b"),
            },
            Self::LmStudio => ProviderPresetSpec {
                id: "lmstudio",
                name: "LM Studio",
                base_url: "http://localhost:1234/v1",
                env_var: None,
                default_model: None,
            },
            Self::LlamaCpp => ProviderPresetSpec {
                id: "llama_cpp",
                name: "llama.cpp",
                base_url: "http://localhost:8080/v1",
                env_var: None,
                default_model: None,
            },
            Self::Vllm => ProviderPresetSpec {
                id: "vllm",
                name: "vLLM",
                base_url: "http://localhost:8000/v1",
                env_var: None,
                default_model: None,
            },
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        let id = id.trim().to_ascii_lowercase();
        Self::ALL
            .into_iter()
            .find(|preset| preset.spec().id == id)
    }
}

pub fn provider_preset(id: &str) -> Option<ProviderPresetSpec> {
    ProviderPreset::from_id(id).map(ProviderPreset::spec)
}

pub fn provider_display_name(id: &str, name: Option<&str>) -> String {
    name.map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .or_else(|| provider_preset(id).map(|preset| preset.name.to_string()))
        .unwrap_or_else(|| id.to_string())
}

pub fn provider_base_url(id: &str, base_url: Option<&str>) -> Option<String> {
    base_url
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .map(str::to_string)
        .or_else(|| provider_preset(id).map(|preset| preset.base_url.to_string()))
}

pub fn provider_default_model(id: &str) -> Option<String> {
    provider_preset(id).and_then(|preset| preset.default_model.map(str::to_string))
}

/// Env var name for a provider API key.
///
/// Uses the explicit override when set, then a preset env var, then
/// `<ID>_API_KEY` with non-alphanumeric characters replaced by `_`.
pub fn provider_env_var(id: &str, explicit: Option<&str>) -> String {
    if let Some(name) = explicit.map(str::trim).filter(|name| !name.is_empty()) {
        return name.to_string();
    }
    if let Some(name) = provider_preset(id).and_then(|preset| preset.env_var) {
        return name.to_string();
    }
    let slug: String = id
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    format!("{slug}_API_KEY")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_lookup_by_id() {
        let spec = provider_preset("openrouter").unwrap();
        assert_eq!(spec.name, "OpenRouter");
        assert_eq!(spec.base_url, "https://openrouter.ai/api/v1");
        assert_eq!(spec.env_var, Some("OPENROUTER_API_KEY"));
        assert!(provider_preset("unknown").is_none());
    }

    #[test]
    fn custom_provider_env_var_is_derived() {
        assert_eq!(provider_env_var("my-provider", None), "MY_PROVIDER_API_KEY");
        assert_eq!(
            provider_env_var("openrouter", None),
            "OPENROUTER_API_KEY"
        );
        assert_eq!(
            provider_env_var("openrouter", Some("CUSTOM_KEY")),
            "CUSTOM_KEY"
        );
    }
}
