use std::path::PathBuf;

use clap::{Args as ClapArgs, Parser, Subcommand};
use uuid::Uuid;

#[derive(Debug, Parser)]
#[command(
    name = "deepseek-agent",
    version,
    about = "Local DeepSeek coding agent harness with persistent sessions"
)]
pub struct Args {
    #[command(flatten)]
    pub global: GlobalArgs,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Clone, ClapArgs)]
pub struct GlobalArgs {
    /// Path to the JSON config file. Auto-discovers deepseek-agent.json or config.json.
    #[arg(long, global = true, value_name = "PATH")]
    pub config: Option<PathBuf>,
    /// DeepSeek API key. Falls back to config or DEEPSEEK_API_KEY.
    #[arg(long, global = true, value_name = "KEY")]
    pub api_key: Option<String>,
    /// API base URL. Falls back to config, DEEPSEEK_BASE_URL, or OLLAMA_HOST.
    #[arg(long, global = true, value_name = "URL")]
    pub base_url: Option<String>,
    /// Model name. Falls back to the configured model or provider default.
    #[arg(long, global = true, value_name = "MODEL")]
    pub model: Option<String>,
    /// Project name from the config file.
    #[arg(long, global = true, value_name = "NAME")]
    pub project: Option<String>,
    /// SQLite session database path.
    #[arg(long, global = true, value_name = "PATH")]
    pub db: Option<PathBuf>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Chat with the agent, resuming an existing session or creating a new one.
    Chat(ChatArgs),
    /// Inspect and manage persisted sessions.
    Sessions {
        #[command(subcommand)]
        command: SessionsCommand,
    },
}

#[derive(Debug, ClapArgs)]
pub struct ChatArgs {
    /// Resume a persisted session by ID. Creates a new session when omitted.
    #[arg(long, value_name = "UUID")]
    pub session: Option<Uuid>,
    /// Title for a new session.
    #[arg(long, value_name = "TITLE")]
    pub title: Option<String>,
    /// Prompt to send once. Omit it to start an interactive chat.
    #[arg(value_name = "PROMPT", trailing_var_arg = true)]
    pub prompt: Vec<String>,
}

#[derive(Debug, Subcommand)]
pub enum SessionsCommand {
    /// List persisted sessions.
    List,
    /// Print the stored messages for a session.
    Show {
        #[arg(value_name = "UUID")]
        id: Uuid,
    },
    /// Rename a session.
    Rename {
        #[arg(value_name = "UUID")]
        id: Uuid,
        #[arg(value_name = "TITLE")]
        title: String,
    },
    /// Delete a session and its messages.
    Delete {
        #[arg(value_name = "UUID")]
        id: Uuid,
    },
}
