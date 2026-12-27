use std::{collections::HashMap, env, fs, path::{Path, PathBuf}};

use genkai::domain::{
    config::Config,
    llm::{DEFAULT_BASE_URL, LlmProvider},
    project::ProjectConfig,
    provider::{
        provider_base_url, provider_default_model, provider_display_name, provider_env_var,
        provider_preset,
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

/// One selectable model, resolved against the provider config and presets.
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

/// Load `.env` from the current directory into the process environment.
pub fn load_dotenv() {
    let _ = dotenvy::dotenv();
}

/// Env var name used to read a provider API key.
pub fn provider_key_env_name(id: &str, api_key_env: Option<&str>) -> String {
    provider_env_var(id, api_key_env)
}

/// Resolve a provider API key from `.env`/the process environment.
///
/// Local endpoints do not need a key and get the existing placeholder.
pub fn provider_api_key(id: &str, api_key_env: Option<&str>, base_url: &str) -> String {
    let env_name = provider_env_var(id, api_key_env);
    first_non_empty([env::var(env_name).ok(), env::var("GENKAI_API_KEY").ok()])
        .or_else(|| is_local_url(base_url).then(|| LOCAL_API_KEY_PLACEHOLDER.to_string()))
        .unwrap_or_default()
}

pub fn load_config(path: Option<&Path>) -> CliResult<Config> {
    load_dotenv();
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
    let named_base_url = named.and_then(|provider| {
        provider_base_url(&provider.id, provider.base_url.as_deref())
    });

    let base_url = first_non_empty([
        global.base_url.clone(),
        provider.and_then(|provider| provider.base_url.clone()),
        named_base_url.clone(),
        env::var("GENKAI_BASE_URL").ok(),
        env::var("OLLAMA_HOST")
            .ok()
            .map(|host| ollama_base_url(&host)),
    ])
    .unwrap_or_else(|| DEFAULT_BASE_URL.to_string());

    let named_key = named.map(|provider| {
        let key_base = named_base_url.as_deref().unwrap_or(base_url.as_str());
        provider_api_key(
            &provider.id,
            provider.api_key_env.as_deref(),
            key_base,
        )
    });
    let api_key = first_non_empty([
        global.api_key.clone(),
        provider.map(|provider| provider.api_key.clone()),
        named_key,
        env::var("GENKAI_API_KEY").ok(),
    ])
    .or_else(|| is_local_url(&base_url).then(|| LOCAL_API_KEY_PLACEHOLDER.to_string()))
    .unwrap_or_default();

    if api_key.trim().is_empty() {
        let env_name = named
            .map(|provider| provider_key_env_name(&provider.id, provider.api_key_env.as_deref()))
            .unwrap_or_else(|| "GENKAI_API_KEY".to_string());
        return Err(format!(
            "API key not set. Add {env_name} to .env or use --api-key. \
             For local Ollama, set --base-url http://localhost:11434/v1."
        )
        .into());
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
        .or_else(|| named.and_then(|provider| provider_default_model(&provider.id)))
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
/// Provider metadata and default base URLs come from the built-in preset enum.
/// API keys come from `.env` or the process environment.
pub fn resolve_model_choices(
    config: &Config,
    global: &GlobalArgs,
) -> CliResult<Vec<ModelChoice>> {
    resolve_model_choices_with(config, global, &HashMap::new())
}

/// Like `resolve_model_choices`, but adds model ids fetched from each
/// provider's `/models` endpoint, keyed by provider id.
pub fn resolve_model_choices_with(
    config: &Config,
    global: &GlobalArgs,
    fetched: &HashMap<String, Vec<String>>,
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
        let provider_name = provider_display_name(&provider.id, provider.name.as_deref());
        let base_url = first_non_empty([
            provider.base_url.clone(),
            provider_preset(&provider.id).map(|preset| preset.base_url.to_string()),
            env::var("GENKAI_BASE_URL").ok(),
            env::var("OLLAMA_HOST")
                .ok()
                .map(|host| ollama_base_url(&host)),
        ])
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_string());

        let api_key = first_non_empty([
            Some(provider_api_key(
                &provider.id,
                provider.api_key_env.as_deref(),
                &base_url,
            )),
            global.api_key.clone(),
        ])
        .or_else(|| is_local_url(&base_url).then(|| LOCAL_API_KEY_PLACEHOLDER.to_string()))
        .unwrap_or_default();

        let mut models: Vec<String> = provider
            .models
            .iter()
            .map(|model| model.trim().to_string())
            .filter(|model| !model.is_empty())
            .collect();
        if let Some(list) = fetched.get(provider.id.trim()) {
            for model in list {
                let model = model.trim();
                if !model.is_empty() && !models.iter().any(|known| known == model) {
                    models.push(model.to_string());
                }
            }
        }
        if models.is_empty() {
            if let Some(model) = provider_default_model(&provider.id) {
                models.push(model);
            }
        }

        for model in models {
            choices.push(ModelChoice {
                provider_id: provider.id.clone(),
                provider_name: provider_name.clone(),
                model: model.clone(),
                model_name: model,
                base_url: base_url.clone(),
                api_key: api_key.clone(),
            });
        }
    }
    Ok(choices)
}

pub fn resolve_db_path(global: &GlobalArgs) -> PathBuf {
    global
        .db
        .clone()
        .or_else(|| env::var_os("GENKAI_DB").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from(STORE_DB_PATH))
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
    fn resolves_provider_presets_and_env_keys() {
        let env_name = "TEST_PROVIDER_API_KEY";
        unsafe {
            env::set_var(env_name, "env-key");
        }
        let config: Config = serde_json::from_str(
            r#"{
                "providers": [
                    {"id":"openrouter","models":["anthropic/claude-sonnet-4"]},
                    {"id":"test-provider","name":"Custom","base_url":"https://example.test/v1","models":["custom-model"]},
                    {"id":"ollama","base_url":"http://localhost:11434/v1","models":["qwen2.5-coder:7b"]}
                ]
            }"#,
        )
        .unwrap();

        let choices = resolve_model_choices(&config, &global()).unwrap();
        assert_eq!(choices.len(), 3);
        assert_eq!(choices[0].provider_id, "openrouter");
        assert_eq!(choices[0].provider_name, "OpenRouter");
        assert_eq!(choices[0].base_url, "https://openrouter.ai/api/v1");
        assert_eq!(choices[1].provider_id, "test-provider");
        assert_eq!(choices[1].provider_name, "Custom");
        assert_eq!(choices[1].api_key, "env-key");
        assert_eq!(choices[2].provider_id, "ollama");
        assert_eq!(choices[2].api_key, LOCAL_API_KEY_PLACEHOLDER);
        unsafe {
            env::remove_var(env_name);
        }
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
        let choices = resolve_model_choices(&config, &global()).unwrap();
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
