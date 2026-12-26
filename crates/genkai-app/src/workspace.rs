use std::path::PathBuf;

use genkai::domain::{config::Config, project::ProjectConfig};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct Workspace {
    /// Project name from config. `None` is the default local workspace.
    pub id: Option<String>,
    pub name: String,
    pub working_dir: PathBuf,
    pub project: Option<ProjectConfig>,
    pub columns: Vec<Uuid>,
    pub selected: Option<Uuid>,
}

impl Workspace {
    pub fn new(
        id: Option<String>,
        name: String,
        working_dir: PathBuf,
        project: Option<ProjectConfig>,
    ) -> Self {
        Self {
            id,
            name,
            working_dir,
            project,
            columns: Vec::new(),
            selected: None,
        }
    }
}

/// Build one workspace for the current directory plus one per configured project.
/// Returns the workspaces and the initially active index.
pub fn build_workspaces(
    config: &Config,
    project: Option<&str>,
    current_dir: PathBuf,
) -> Result<(Vec<Workspace>, usize), String> {
    let mut workspaces = vec![Workspace::new(
        None,
        "local".to_string(),
        current_dir.clone(),
        None,
    )];

    for entry in &config.projects {
        let working_dir = entry
            .folders
            .first()
            .map(|folder| folder.path.clone())
            .unwrap_or_else(|| current_dir.clone());
        workspaces.push(Workspace::new(
            Some(entry.name.clone()),
            entry.name.clone(),
            working_dir,
            Some(entry.clone()),
        ));
    }

    let active = match project {
        Some(name) => workspaces
            .iter()
            .position(|workspace| workspace.id.as_deref() == Some(name))
            .ok_or_else(|| {
                let available = config
                    .projects
                    .iter()
                    .map(|project| project.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                if available.is_empty() {
                    format!("project not found: {name} (no projects configured)")
                } else {
                    format!("project not found: {name} (available: {available})")
                }
            })?,
        None => 0,
    };

    Ok((workspaces, active))
}

#[cfg(test)]
mod tests {
    use super::*;
    use genkai::domain::project::Folder;

    fn config() -> Config {
        Config {
            projects: vec![
                ProjectConfig {
                    name: "demo".to_string(),
                    folders: vec![Folder {
                        path: PathBuf::from("/tmp/demo"),
                        context: Some("Demo".to_string()),
                    }],
                },
                ProjectConfig {
                    name: "other".to_string(),
                    folders: vec![],
                },
            ],
            ..Config::default()
        }
    }

    #[test]
    fn builds_local_workspace_and_project_workspaces() {
        let (workspaces, active) =
            build_workspaces(&config(), None, PathBuf::from("/tmp/current")).unwrap();
        assert_eq!(workspaces.len(), 3);
        assert_eq!(active, 0);
        assert_eq!(workspaces[0].id, None);
        assert_eq!(workspaces[0].name, "local");
        assert_eq!(workspaces[0].working_dir, PathBuf::from("/tmp/current"));
        assert_eq!(workspaces[1].id.as_deref(), Some("demo"));
        assert_eq!(workspaces[1].working_dir, PathBuf::from("/tmp/demo"));
        assert!(workspaces[1].project.is_some());
        assert_eq!(workspaces[2].id.as_deref(), Some("other"));
        assert_eq!(workspaces[2].working_dir, PathBuf::from("/tmp/current"));
        assert!(workspaces[2].project.is_some());
    }

    #[test]
    fn selects_requested_project_workspace() {
        let (_, active) =
            build_workspaces(&config(), Some("demo"), PathBuf::from("/tmp/current")).unwrap();
        assert_eq!(active, 1);
    }

    #[test]
    fn rejects_unknown_project() {
        let err = build_workspaces(&config(), Some("missing"), PathBuf::from("/tmp/current"))
            .unwrap_err();
        assert!(err.contains("project not found: missing"));
        assert!(err.contains("demo"));
    }
}
