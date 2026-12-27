use genkai::domain::config::ProviderConfig;

#[derive(Debug, Clone, Default)]
pub struct ProviderForm {
    pub provider_id: String,
    pub name: String,
    pub base_url: String,
    pub api_key_env: String,
}

impl ProviderForm {
    pub fn from_provider(provider: &ProviderConfig) -> Self {
        Self {
            provider_id: provider.id.clone(),
            name: provider.name.clone().unwrap_or_default(),
            base_url: provider.base_url.clone().unwrap_or_default(),
            api_key_env: provider.api_key_env.clone().unwrap_or_default(),
        }
    }

    pub fn apply_to(&self, provider: &mut ProviderConfig) {
        provider.id = self.provider_id.trim().to_string();
        provider.name = non_empty(&self.name);
        provider.base_url = non_empty(&self.base_url);
        provider.api_key_env = non_empty(&self.api_key_env);
    }
}

pub fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_form_round_trips_provider() {
        let provider = ProviderConfig {
            id: "openrouter".to_string(),
            name: Some("OpenRouter".to_string()),
            api_key_env: Some("OPENROUTER_API_KEY".to_string()),
            base_url: Some("https://example.test/v1".to_string()),
            models: vec!["model-a".to_string(), "model-b".to_string()],
        };
        let form = ProviderForm::from_provider(&provider);
        let mut updated = provider.clone();
        form.apply_to(&mut updated);
        assert_eq!(updated, provider);
    }

    #[test]
    fn provider_form_trims_fields_and_keeps_models() {
        let form = ProviderForm {
            provider_id: "  ollama  ".to_string(),
            name: "  ".to_string(),
            base_url: " http://localhost:11434/v1 ".to_string(),
            api_key_env: " OLLAMA_KEY ".to_string(),
        };
        let mut provider = ProviderConfig {
            id: String::new(),
            name: None,
            api_key_env: None,
            base_url: None,
            models: vec!["keep".to_string()],
        };
        form.apply_to(&mut provider);
        assert_eq!(provider.id, "ollama");
        assert_eq!(provider.name, None);
        assert_eq!(
            provider.base_url.as_deref(),
            Some("http://localhost:11434/v1")
        );
        assert_eq!(provider.api_key_env.as_deref(), Some("OLLAMA_KEY"));
        assert_eq!(provider.models, vec!["keep"]);
    }
}
