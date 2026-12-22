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
