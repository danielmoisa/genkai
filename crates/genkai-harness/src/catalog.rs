use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    time::{Duration, SystemTime},
};

use serde::{Deserialize, Serialize};

/// TODO: Replace with offline version
pub const MODELS_DEV_URL: &str = "https://models.dev/api.json";

/// Provider and model metadata from models.dev.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
pub struct ModelCatalog {
    #[serde(flatten)]
    pub providers: BTreeMap<String, CatalogProvider>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
pub struct CatalogProvider {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub env: Vec<String>,
    #[serde(default)]
    pub api: Option<String>,
    #[serde(default)]
    pub npm: Option<String>,
    #[serde(default)]
    pub doc: Option<String>,
    #[serde(default)]
    pub models: BTreeMap<String, CatalogModel>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
pub struct CatalogModel {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub family: Option<String>,
    #[serde(default)]
    pub reasoning: bool,
    #[serde(default)]
    pub tool_call: bool,
    #[serde(default)]
    pub attachment: bool,
}

impl ModelCatalog {
    pub fn parse(raw: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(raw)
    }

    pub async fn fetch() -> Result<Self, String> {
        let response = reqwest::get(MODELS_DEV_URL)
            .await
            .map_err(|err| err.to_string())?;
        let raw = response.text().await.map_err(|err| err.to_string())?;
        Self::parse(&raw).map_err(|err| err.to_string())
    }

    pub fn provider(&self, id: &str) -> Option<&CatalogProvider> {
        self.providers.get(id)
    }

    /// Load a cached catalog when it exists and is not older than `max_age`.
    pub fn load_cache(path: &Path, max_age: Duration) -> Option<Self> {
        let metadata = fs::metadata(path).ok()?;
        let modified = metadata.modified().ok()?;
        let age = SystemTime::now().duration_since(modified).ok()?;
        if age > max_age {
            return None;
        }
        let raw = fs::read_to_string(path).ok()?;
        Self::parse(&raw).ok()
    }

    pub fn save_cache(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let raw = serde_json::to_string(self)
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
        fs::write(path, raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_provider_and_model_metadata() {
        let catalog = ModelCatalog::parse(
            r#"{
                "openrouter": {
                    "id": "openrouter",
                    "name": "OpenRouter",
                    "env": ["OPENROUTER_API_KEY"],
                    "api": "https://openrouter.ai/api/v1",
                    "npm": "@ai-sdk/openai-compatible",
                    "models": {
                        "anthropic/claude-sonnet-4": {
                            "id": "anthropic/claude-sonnet-4",
                            "name": "Claude Sonnet 4",
                            "reasoning": true,
                            "tool_call": true
                        }
                    }
                }
            }"#,
        )
        .unwrap();
        let provider = catalog.provider("openrouter").unwrap();
        assert_eq!(provider.name, "OpenRouter");
        assert_eq!(
            provider.api.as_deref(),
            Some("https://openrouter.ai/api/v1")
        );
        assert_eq!(provider.env, vec!["OPENROUTER_API_KEY"]);
        let model = provider.models.get("anthropic/claude-sonnet-4").unwrap();
        assert_eq!(model.name, "Claude Sonnet 4");
        assert!(model.tool_call);
    }

    #[test]
    fn cache_round_trips() {
        let path =
            std::env::temp_dir().join(format!("genkai-catalog-{}.json", uuid::Uuid::new_v4()));
        let catalog =
            ModelCatalog::parse(r#"{"demo":{"id":"demo","name":"Demo","models":{}}}"#).unwrap();
        catalog.save_cache(&path).unwrap();
        let loaded = ModelCatalog::load_cache(&path, Duration::from_secs(60)).unwrap();
        assert_eq!(loaded, catalog);
        fs::remove_file(path).ok();
    }
}
