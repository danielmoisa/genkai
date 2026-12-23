use std::fmt;

use uuid::Uuid;

#[derive(Debug)]
pub enum Error {
    Sqlite(rusqlite::Error),
    Json(serde_json::Error),
    Uuid(uuid::Error),
    SessionNotFound(Uuid),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Sqlite(source) => write!(f, "SQLite error: {source}"),
            Error::Json(source) => write!(f, "JSON error: {source}"),
            Error::Uuid(source) => write!(f, "UUID error: {source}"),
            Error::SessionNotFound(id) => write!(f, "session not found: {id}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Sqlite(source) => Some(source),
            Error::Json(source) => Some(source),
            Error::Uuid(source) => Some(source),
            Error::SessionNotFound(_) => None,
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(value: rusqlite::Error) -> Self {
        Error::Sqlite(value)
    }
}

impl From<serde_json::Error> for Error {
    fn from(value: serde_json::Error) -> Self {
        Error::Json(value)
    }
}

impl From<uuid::Error> for Error {
    fn from(value: uuid::Error) -> Self {
        Error::Uuid(value)
    }
}
