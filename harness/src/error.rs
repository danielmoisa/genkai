use deepseek_sdk::error::DeepSeekError;
use std::{fmt, path::PathBuf};

#[derive(Debug)]
pub enum Error {
    Sdk(Box<DeepSeekError>),
    Http(Box<reqwest::Error>),
    Api {
        status: u16,
        body: String,
    },
    Decode {
        message: String,
        body: String,
    },
    Memory(Box<memory::Error>),
    RequestBuild(String),
    InvalidToolArguments(String),
    UnknownTool(String),
    CommandTimeout {
        command: String,
        seconds: u64,
    },
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    MaxIterations(u32),
    EmptyResponse,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Sdk(source) => write!(f, "DeepSeek SDK error: {source}"),
            Error::Http(source) => write!(f, "HTTP request error: {source}"),
            Error::Api { status, body } => {
                write!(f, "model API error (HTTP {status}): {body}")
            }
            Error::Decode { message, body } => {
                write!(f, "model response decode error: {message}; body: {body}")
            }
            Error::Memory(source) => write!(f, "session storage error: {source}"),
            Error::RequestBuild(message) => write!(f, "failed to build request: {message}"),
            Error::InvalidToolArguments(message) => {
                write!(f, "invalid tool arguments: {message}")
            }
            Error::UnknownTool(name) => write!(f, "unknown tool: {name}"),
            Error::CommandTimeout { command, seconds } => {
                write!(f, "command timed out after {seconds}s: {command}")
            }
            Error::Io { path, source } => {
                write!(f, "I/O error at {}: {source}", path.display())
            }
            Error::MaxIterations(limit) => {
                write!(f, "agent exceeded maximum iterations ({limit})")
            }
            Error::EmptyResponse => write!(f, "model returned no choices"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Sdk(source) => Some(source),
            Error::Http(source) => Some(source),
            Error::Memory(source) => Some(source),
            Error::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<DeepSeekError> for Error {
    fn from(value: DeepSeekError) -> Self {
        Error::Sdk(Box::new(value))
    }
}

impl From<memory::Error> for Error {
    fn from(value: memory::Error) -> Self {
        Error::Memory(Box::new(value))
    }
}
