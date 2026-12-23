use std::{
    env, fs,
    path::{Path, PathBuf},
};

use deepseek_sdk::DEFAULT_BASE_URL;
use harness::domain::{config::Config, llm::LlmProvider, project::ProjectConfig};
use memory::SessionStore;

use crate::args::GlobalArgs;

const AUTO_CONFIG_FILES: [&str; 2] = ["deepseek-agent.json", "config.json"];
const LOCAL_API_KEY_PLACEHOLDER: &str = "ollama";

pub type CliResult<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Debug)]
pub struct ResolvedConfig {
    pub api_key: String,
    pub base_url: String,
    pub model: String,
    pub working_dir: PathBuf,
    pub project: Option<ProjectConfig>,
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
    let provider = config.llm_provider_config(LlmProvider::Deepseek);
    let project = select_project(config, global.project.as_deref())?;
    let working_dir = match project.as_ref().and_then(|project| project.folders.first()) {
        Some(folder) => folder.path.clone(),
        None => env::current_dir()?,
    };

    let base_url = first_non_empty([
        global.base_url.clone(),
        provider.and_then(|provider| provider.base_url.clone()),
        env::var("DEEPSEEK_BASE_URL").ok(),
        env::var("OLLAMA_HOST")
            .ok()
            .map(|host| ollama_base_url(&host)),
    ])
    .unwrap_or_else(|| DEFAULT_BASE_URL.clone());

    let api_key = first_non_empty([
        global.api_key.clone(),
        provider.map(|provider| provider.api_key.clone()),
        env::var("DEEPSEEK_API_KEY").ok(),
    ])
    .or_else(|| is_local_url(&base_url).then(|| LOCAL_API_KEY_PLACEHOLDER.to_string()))
    .unwrap_or_default();

    if api_key.trim().is_empty() {
        return Err(
            "API key not set. Use --api-key, config, or DEEPSEEK_API_KEY. \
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
        .unwrap_or_else(|| LlmProvider::Deepseek.default_model().to_string());

    Ok(ResolvedConfig {
        api_key,
        base_url,
        model,
        working_dir,
        project,
    })
}

pub fn open_store(global: &GlobalArgs) -> CliResult<SessionStore> {
    let path = global
        .db
        .clone()
        .or_else(|| env::var_os("DEEPSEEK_AGENT_DB").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from(".deepseek-agent/sessions.db"));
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
    use harness::domain::{config::LlmProviderConfig, project::Folder};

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
        assert!(!is_local_url("https://api.deepseek.com"));
    }

    #[test]
    fn resolves_project_and_provider_defaults() {
        let config = Config {
            llm_provider: vec![LlmProviderConfig {
                name: LlmProvider::Deepseek,
                api_key: "test-key".to_string(),
                base_url: Some("http://localhost:11434/v1".to_string()),
                models: vec!["deepseek-coder-6.7b-base".to_string()],
            }],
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
        assert_eq!(resolved.model, "deepseek-coder-6.7b-base");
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
        assert_eq!(resolved.model, LlmProvider::Deepseek.default_model());
    }

    #[test]
    fn loads_json_config() {
        let path = env::temp_dir().join(format!(
            "deepseek-agent-config-{}.json",
            uuid::Uuid::new_v4()
        ));
        fs::write(
            &path,
            r#"{"llm_provider":[{"name":"Deepseek","api_key":"k","models":["m"]}]}"#,
        )
        .unwrap();

        let config = load_config(Some(&path)).unwrap();
        assert_eq!(config.llm_provider.len(), 1);
        fs::remove_file(path).ok();
    }
}
