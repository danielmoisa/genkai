use std::{
    env, fs,
    path::{Path, PathBuf},
    time::Duration,
};

use genkai::{
    catalog::{CatalogProvider, ModelCatalog},
    domain::{
        config::Config,
        llm::{DEFAULT_BASE_URL, LlmProvider},
        project::ProjectConfig,
    },
};
use memory::SessionStore;

use crate::args::GlobalArgs;

const AUTO_CONFIG_FILES: [&str; 2] = ["genkai.json", "config.json"];
const LOCAL_API_KEY_PLACEHOLDER: &str = "ollama";
const STORE_DB_PATH: &str = ".genkai/store.db";

pub type CliResult<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Debug)]
pub struct ResolvedConfig {
    pub api_key: String,
    pub base_url: String,
    pub model: String,
    pub working_dir: PathBuf,
    pub project: Option<ProjectConfig>,
}

/// One selectable model, resolved against the provider config and catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelChoice {
    pub provider_id: String,
    pub provider_name: String,
    pub model: String,
    pub model_name: String,
    pub base_url: String,
    pub api_key: String,
}

impl ModelChoice {
    pub fn label(&self) -> String {
        if self.model_name.is_empty() || self.model_name == self.model {
            self.model.clone()
        } else {
            format!("{} · {}", self.provider_name, self.model_name)
        }
    }

    pub fn sublabel(&self) -> String {
        if self.model_name.is_empty() || self.model_name == self.model {
            self.provider_name.clone()
        } else {
            format!("{} · {}", self.provider_name, self.model)
        }
    }
}

pub fn config_write_path(path: Option<&Path>) -> PathBuf {
    match path {
        Some(path) => path.to_path_buf(),
        None => AUTO_CONFIG_FILES
            .iter()
            .map(PathBuf::from)
            .find(|candidate| candidate.exists())
            .unwrap_or_else(|| PathBuf::from(AUTO_CONFIG_FILES[0])),
    }
}

pub fn load_config(path: Option<&Path>) -> CliResult<Config> {
    let path = match path {
        Some(path) => {
            if !path.exists() {
                return Err(format!("config file not found: {}", path.display()).into());
            }
            Some(path.to_path_buf())
        }
        None => AUTO_CONFIG_FILES
            .iter()
            .map(PathBuf::from)
            .find(|candidate| candidate.exists()),
    };

    let Some(path) = path else {
        return Ok(Config::default());
    };

    let raw = fs::read_to_string(&path)
        .map_err(|err| format!("failed to read {}: {err}", path.display()))?;
    let config: Config = serde_json::from_str(&raw)
        .map_err(|err| format!("failed to parse {}: {err}", path.display()))?;
    Ok(config)
}

pub fn resolve_config(config: &Config, global: &GlobalArgs) -> CliResult<ResolvedConfig> {
    let provider = config.llm_provider_config(LlmProvider::OpenAiCompatible);
    let named = config.providers.first();
    let (working_dir, project) = resolve_workspace(config, global)?;
    let catalog_path = db_catalog_path(global);
    let catalog = ModelCatalog::load_cache(&catalog_path, Duration::from_secs(24 * 60 * 60));
    let named_catalog =
        named.and_then(|provider| catalog.as_ref().and_then(|c| c.provider(&provider.id)));

    let base_url = first_non_empty([
        global.base_url.clone(),
        provider.and_then(|provider| provider.base_url.clone()),
        named.and_then(|provider| provider.base_url.clone()),
        named_catalog.and_then(|entry| entry.api.clone()),
        env::var("GENKAI_BASE_URL").ok(),
        env::var("OLLAMA_HOST")
            .ok()
            .map(|host| ollama_base_url(&host)),
    ])
    .unwrap_or_else(|| DEFAULT_BASE_URL.to_string());

    let api_key = first_non_empty([
        global.api_key.clone(),
        provider.map(|provider| provider.api_key.clone()),
        named.map(|provider| provider.api_key.clone()),
        named_catalog.and_then(env_api_key),
        env::var("GENKAI_API_KEY").ok(),
    ])
    .or_else(|| is_local_url(&base_url).then(|| LOCAL_API_KEY_PLACEHOLDER.to_string()))
    .unwrap_or_default();

    if api_key.trim().is_empty() {
        return Err(
            "API key not set. Use --api-key, config, or GENKAI_API_KEY. \
                    For local Ollama, set --base-url http://localhost:11434/v1."
                .into(),
        );
    }

    let model = first_non_empty([global.model.clone()])
        .or_else(|| {
            provider.and_then(|provider| {
                provider
                    .models
                    .iter()
                    .find(|model| !model.trim().is_empty())
                    .cloned()
            })
        })
        .or_else(|| {
            named.and_then(|provider| {
                provider
                    .models
                    .iter()
                    .find(|model| !model.trim().is_empty())
                    .cloned()
            })
        })
        .unwrap_or_else(|| LlmProvider::OpenAiCompatible.default_model().to_string());

    Ok(ResolvedConfig {
        api_key,
        base_url,
        model,
        working_dir,
        project,
    })
}

pub fn resolve_workspace(
    config: &Config,
    global: &GlobalArgs,
) -> CliResult<(PathBuf, Option<ProjectConfig>)> {
    let project = select_project(config, global.project.as_deref())?;
    let working_dir = match project.as_ref().and_then(|project| project.folders.first()) {
        Some(folder) => folder.path.clone(),
        None => env::current_dir()?,
    };
    Ok((working_dir, project))
}

/// Resolve every configured provider/model pair into a selectable model entry.
///
/// Providers with `id` matching models.dev use catalog metadata for display
/// names, base URL, env var key fallback, and model names.
pub fn resolve_model_choices(
    config: &Config,
    catalog: Option<&ModelCatalog>,
    global: &GlobalArgs,
) -> CliResult<Vec<ModelChoice>> {
    if config.providers.is_empty() {
        let resolved = resolve_config(config, global)?;
        return Ok(vec![ModelChoice {
            provider_id: "openai-compatible".to_string(),
            provider_name: LlmProvider::OpenAiCompatible.to_string(),
            model: resolved.model.clone(),
            model_name: resolved.model,
            base_url: resolved.base_url,
            api_key: resolved.api_key,
        }]);
    }

    let mut choices = Vec::new();
    for provider in &config.providers {
        let catalog_provider = catalog.and_then(|catalog| catalog.provider(&provider.id));
        let provider_name = provider
            .name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .or_else(|| {
                catalog_provider
                    .map(|entry| entry.name.clone())
                    .filter(|name| !name.trim().is_empty())
            })
            .unwrap_or_else(|| provider.id.clone());

        let base_url = first_non_empty([
            provider.base_url.clone(),
            catalog_provider.and_then(|entry| entry.api.clone()),
            env::var("GENKAI_BASE_URL").ok(),
            env::var("OLLAMA_HOST")
                .ok()
                .map(|host| ollama_base_url(&host)),
        ])
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_string());

        let api_key = first_non_empty([
            Some(provider.api_key.clone()),
            catalog_provider.and_then(|entry| env_api_key(entry)),
            global.api_key.clone(),
            env::var("GENKAI_API_KEY").ok(),
        ])
        .or_else(|| is_local_url(&base_url).then(|| LOCAL_API_KEY_PLACEHOLDER.to_string()))
        .unwrap_or_default();

        let models: Vec<String> = if !provider.models.is_empty() {
            provider
                .models
                .iter()
                .map(|model| model.trim().to_string())
                .filter(|model| !model.is_empty())
                .collect()
        } else {
            catalog_provider
                .map(|entry| entry.models.keys().cloned().collect())
                .unwrap_or_default()
        };

        for model in models {
            let catalog_model = catalog_provider.and_then(|entry| {
                entry.models.get(&model).or_else(|| {
                    entry
                        .models
                        .values()
                        .find(|candidate| candidate.id == model)
                })
            });
            let model_name = catalog_model
                .map(|entry| entry.name.clone())
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| model.clone());
            choices.push(ModelChoice {
                provider_id: provider.id.clone(),
                provider_name: provider_name.clone(),
                model: model.clone(),
                model_name,
                base_url: base_url.clone(),
                api_key: api_key.clone(),
            });
        }
    }
    Ok(choices)
}

fn env_api_key(provider: &CatalogProvider) -> Option<String> {
    provider.env.iter().find_map(|name| env::var(name).ok())
}

pub fn resolve_db_path(global: &GlobalArgs) -> PathBuf {
    global
        .db
        .clone()
        .or_else(|| env::var_os("GENKAI_DB").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from(STORE_DB_PATH))
}

pub fn db_catalog_path(global: &GlobalArgs) -> PathBuf {
    resolve_db_path(global)
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("models.dev.json")
}

pub fn open_store(global: &GlobalArgs) -> CliResult<SessionStore> {
    let path = resolve_db_path(global);
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    Ok(SessionStore::open(path)?)
}

fn select_project(config: &Config, name: Option<&str>) -> CliResult<Option<ProjectConfig>> {
    let Some(name) = name else {
        return Ok(None);
    };
    let project = config
        .projects
        .iter()
        .find(|project| project.name == name)
        .cloned();
    match project {
        Some(project) => Ok(Some(project)),
        None => {
            let available = config
                .projects
                .iter()
                .map(|project| project.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            if available.is_empty() {
                Err(format!("project not found: {name} (no projects configured)").into())
            } else {
                Err(format!("project not found: {name} (available: {available})").into())
            }
        }
    }
}

fn first_non_empty(values: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    values
        .into_iter()
        .flatten()
        .map(|value| value.trim().to_string())
        .find(|value| !value.is_empty())
}

fn is_local_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("http://localhost")
        || lower.starts_with("http://127.0.0.1")
        || lower.starts_with("http://0.0.0.0")
        || lower.starts_with("http://[::1]")
}

fn ollama_base_url(host: &str) -> String {
    let trimmed = host.trim().trim_end_matches('/');
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    if with_scheme.ends_with("/v1") {
        with_scheme
    } else {
        format!("{with_scheme}/v1")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use genkai::domain::{config::LlmProviderConfig, project::Folder};

    fn global() -> GlobalArgs {
        GlobalArgs {
            config: None,
            api_key: None,
            base_url: None,
            model: None,
            project: None,
            db: None,
        }
    }

    #[test]
    fn normalize_ollama_url() {
        assert_eq!(
            ollama_base_url("localhost:11434"),
            "http://localhost:11434/v1"
        );
        assert_eq!(
            ollama_base_url("http://127.0.0.1:11434/v1/"),
            "http://127.0.0.1:11434/v1"
        );
    }

    #[test]
    fn detects_local_urls() {
        assert!(is_local_url("http://localhost:11434/v1"));
        assert!(is_local_url("http://127.0.0.1:11434/v1"));
        assert!(!is_local_url("https://api.example.com/v1"));
    }

    #[test]
    fn resolves_project_and_provider_defaults() {
        let config = Config {
            llm_provider: vec![LlmProviderConfig {
                name: LlmProvider::OpenAiCompatible,
                api_key: "test-key".to_string(),
                base_url: Some("http://localhost:11434/v1".to_string()),
                models: vec!["qwen2.5-coder:7b".to_string()],
            }],
            providers: Vec::new(),
            projects: vec![ProjectConfig {
                name: "demo".to_string(),
                folders: vec![Folder {
                    path: PathBuf::from("/tmp/demo"),
                    context: Some("Demo project".to_string()),
                }],
            }],
        };
        let mut args = global();
        args.project = Some("demo".to_string());

        let resolved = resolve_config(&config, &args).unwrap();
        assert_eq!(resolved.api_key, "test-key");
        assert_eq!(resolved.base_url, "http://localhost:11434/v1");
        assert_eq!(resolved.model, "qwen2.5-coder:7b");
        assert_eq!(resolved.working_dir, PathBuf::from("/tmp/demo"));
        assert_eq!(resolved.project.unwrap().name, "demo");
    }

    #[test]
    fn local_base_url_gets_placeholder_api_key() {
        let config = Config::default();
        let mut args = global();
        args.base_url = Some("http://localhost:11434/v1".to_string());

        let resolved = resolve_config(&config, &args).unwrap();
        assert_eq!(resolved.api_key, LOCAL_API_KEY_PLACEHOLDER);
        assert_eq!(
            resolved.model,
            LlmProvider::OpenAiCompatible.default_model()
        );
    }

    #[test]
    fn resolves_multiple_provider_models_from_catalog() {
        let config: Config = serde_json::from_str(
            r#"{
                "providers": [
                    {"id":"openrouter","api_key":"router-key","models":["anthropic/claude-sonnet-4"]},
                    {"id":"custom","name":"Local","base_url":"http://localhost:11434/v1","models":["qwen2.5-coder:7b"]}
                ]
            }"#,
        )
        .unwrap();
        let catalog = ModelCatalog::parse(
            r#"{
                "openrouter": {
                    "id": "openrouter",
                    "name": "OpenRouter",
                    "env": ["OPENROUTER_API_KEY"],
                    "api": "https://openrouter.ai/api/v1",
                    "models": {
                        "anthropic/claude-sonnet-4": {
                            "id": "anthropic/claude-sonnet-4",
                            "name": "Claude Sonnet 4"
                        }
                    }
                }
            }"#,
        )
        .unwrap();

        let choices = resolve_model_choices(&config, Some(&catalog), &global()).unwrap();
        assert_eq!(choices.len(), 2);
        assert_eq!(choices[0].provider_id, "openrouter");
        assert_eq!(choices[0].provider_name, "OpenRouter");
        assert_eq!(choices[0].base_url, "https://openrouter.ai/api/v1");
        assert_eq!(choices[0].api_key, "router-key");
        assert_eq!(choices[0].model_name, "Claude Sonnet 4");
        assert_eq!(choices[0].label(), "OpenRouter · Claude Sonnet 4");
        assert_eq!(choices[1].provider_id, "custom");
        assert_eq!(choices[1].provider_name, "Local");
        assert_eq!(choices[1].api_key, LOCAL_API_KEY_PLACEHOLDER);
    }

    #[test]
    fn legacy_config_resolves_one_choice() {
        let config = Config {
            llm_provider: vec![LlmProviderConfig {
                name: LlmProvider::OpenAiCompatible,
                api_key: "test-key".to_string(),
                base_url: Some("http://localhost:11434/v1".to_string()),
                models: vec!["qwen2.5-coder:7b".to_string()],
            }],
            providers: Vec::new(),
            projects: Vec::new(),
        };
        let choices = resolve_model_choices(&config, None, &global()).unwrap();
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].model, "qwen2.5-coder:7b");
    }

    #[test]
    fn loads_json_config() {
        let path = env::temp_dir().join(format!("genkai-config-{}.json", uuid::Uuid::new_v4()));
        fs::write(
            &path,
            r#"{"llm_provider":[{"name":"OpenAiCompatible","api_key":"k","models":["m"]}]}"#,
        )
        .unwrap();

        let config = load_config(Some(&path)).unwrap();
        assert_eq!(config.llm_provider.len(), 1);
        fs::remove_file(path).ok();
    }
}
