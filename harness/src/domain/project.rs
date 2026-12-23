use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize, Default, PartialEq, PartialOrd)]
pub struct ProjectConfig {
    pub name: String,
    pub folders: Vec<Folder>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default, PartialEq, PartialOrd)]
pub struct Folder {
    pub path: PathBuf,
    pub context: Option<String>,
}

impl ProjectConfig {
    pub fn prompt_context(&self) -> String {
        let mut out = format!("Project: {}", self.name);
        if self.folders.is_empty() {
            out.push_str(
                "\nNo folders are configured for this project. Work in the current directory.",
            );
            return out;
        }
        out.push_str("\nConfigured folders:");
        for folder in &self.folders {
            out.push_str(&format!("\n- {}", folder.path.display()));
            if let Some(context) = folder
                .context
                .as_deref()
                .map(str::trim)
                .filter(|context| !context.is_empty())
            {
                out.push_str(&format!("\n  Context: {context}"));
            }
        }
        out.push_str(
            "\nWork inside these folders and use the folder context to understand the codebase.",
        );
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_context_includes_folders_and_context() {
        let project = ProjectConfig {
            name: "demo".to_string(),
            folders: vec![
                Folder {
                    path: PathBuf::from("/tmp/app"),
                    context: Some("Rust API".to_string()),
                },
                Folder {
                    path: PathBuf::from("/tmp/ui"),
                    context: None,
                },
            ],
        };

        let context = project.prompt_context();
        assert!(context.contains("Project: demo"));
        assert!(context.contains("/tmp/app"));
        assert!(context.contains("Context: Rust API"));
        assert!(context.contains("/tmp/ui"));
    }
}
