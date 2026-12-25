use genkai::domain::config::ProviderConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigField {
    ProviderId,
    Name,
    BaseUrl,
    ApiKey,
    Models,
}

impl ConfigField {
    pub fn id(self) -> &'static str {
        match self {
            Self::ProviderId => "config-provider-id",
            Self::Name => "config-name",
            Self::BaseUrl => "config-base-url",
            Self::ApiKey => "config-api-key",
            Self::Models => "config-models",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ProviderForm {
    pub provider_id: String,
    pub name: String,
    pub base_url: String,
    pub api_key: String,
    pub models: String,
}

impl ProviderForm {
    pub fn from_provider(provider: &ProviderConfig) -> Self {
        Self {
            provider_id: provider.id.clone(),
            name: provider.name.clone().unwrap_or_default(),
            base_url: provider.base_url.clone().unwrap_or_default(),
            api_key: provider.api_key.clone(),
            models: provider.models.join(", "),
        }
    }

    pub fn apply_to(&self, provider: &mut ProviderConfig) {
        provider.id = self.provider_id.trim().to_string();
        provider.name = non_empty(&self.name);
        provider.base_url = non_empty(&self.base_url);
        provider.api_key = self.api_key.trim().to_string();
        provider.models = self
            .models
            .split(',')
            .map(str::trim)
            .filter(|model| !model.is_empty())
            .map(str::to_string)
            .collect();
    }

    pub fn field_mut(&mut self, field: ConfigField) -> &mut String {
        match field {
            ConfigField::ProviderId => &mut self.provider_id,
            ConfigField::Name => &mut self.name,
            ConfigField::BaseUrl => &mut self.base_url,
            ConfigField::ApiKey => &mut self.api_key,
            ConfigField::Models => &mut self.models,
        }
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
            api_key: "key".to_string(),
            base_url: Some("https://example.test/v1".to_string()),
            models: vec!["model-a".to_string(), "model-b".to_string()],
        };
        let form = ProviderForm::from_provider(&provider);
        let mut updated = provider.clone();
        form.apply_to(&mut updated);
        assert_eq!(updated, provider);
    }

    #[test]
    fn provider_form_trims_and_splits_models() {
        let form = ProviderForm {
            provider_id: "  ollama  ".to_string(),
            name: "  ".to_string(),
            base_url: " http://localhost:11434/v1 ".to_string(),
            api_key: " key ".to_string(),
            models: " qwen2.5-coder:7b, , llama3 ".to_string(),
        };
        let mut provider = ProviderConfig {
            id: String::new(),
            name: None,
            api_key: String::new(),
            base_url: None,
            models: Vec::new(),
        };
        form.apply_to(&mut provider);
        assert_eq!(provider.id, "ollama");
        assert_eq!(provider.name, None);
        assert_eq!(
            provider.base_url.as_deref(),
            Some("http://localhost:11434/v1")
        );
        assert_eq!(provider.api_key, "key");
        assert_eq!(provider.models, vec!["qwen2.5-coder:7b", "llama3"]);
    }
}
