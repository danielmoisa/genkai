use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::chat::ChatMessage;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use uuid::Uuid;

use crate::error::Error;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS sessions (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT,
    provider_id TEXT,
    model TEXT,
    workspace_id TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    message_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE(session_id, position)
);

CREATE INDEX IF NOT EXISTS idx_messages_session_position
    ON messages(session_id, position);
";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: Uuid,
    pub title: Option<String>,
    pub provider_id: Option<String>,
    pub model: Option<String>,
    pub workspace_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

pub struct SessionStore {
    conn: Connection,
}

impl SessionStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, Error> {
        let conn = Connection::open(path)?;
        Self::from_connection(conn)
    }

    pub fn open_in_memory() -> Result<Self, Error> {
        let conn = Connection::open_in_memory()?;
        Self::from_connection(conn)
    }

    fn from_connection(conn: Connection) -> Result<Self, Error> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let _ = conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()));
        conn.execute_batch(SCHEMA)?;
        ensure_session_columns(&conn)?;
        Ok(Self { conn })
    }

    pub fn create_session(&mut self, title: Option<&str>) -> Result<Session, Error> {
        self.create_session_in_workspace(title, None)
    }

    pub fn create_session_in_workspace(
        &mut self,
        title: Option<&str>,
        workspace_id: Option<&str>,
    ) -> Result<Session, Error> {
        let session = Session {
            id: Uuid::new_v4(),
            title: title.map(str::to_string),
            provider_id: None,
            model: None,
            workspace_id: workspace_id.map(str::to_string),
            created_at: now_unix(),
            updated_at: now_unix(),
        };
        self.conn.execute(
            "INSERT INTO sessions (id, title, provider_id, model, workspace_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                session.id.to_string(),
                session.title,
                session.provider_id,
                session.model,
                session.workspace_id,
                session.created_at,
                session.updated_at
            ],
        )?;
        Ok(session)
    }

    pub fn get_session(&self, id: Uuid) -> Result<Option<Session>, Error> {
        self.conn
            .query_row(
                "SELECT id, title, provider_id, model, workspace_id, created_at, updated_at
                 FROM sessions WHERE id = ?1",
                params![id.to_string()],
                row_to_session,
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn list_sessions(&self) -> Result<Vec<Session>, Error> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, provider_id, model, workspace_id, created_at, updated_at
             FROM sessions
             ORDER BY updated_at DESC, created_at DESC",
        )?;
        let rows = stmt.query_map([], row_to_session)?;
        let mut sessions = Vec::new();
        for row in rows {
            sessions.push(row?);
        }
        Ok(sessions)
    }

    pub fn list_workspace_sessions(
        &self,
        workspace_id: Option<&str>,
    ) -> Result<Vec<Session>, Error> {
        let mut sessions = self.list_sessions()?;
        sessions.retain(|session| session.workspace_id.as_deref() == workspace_id);
        Ok(sessions)
    }

    pub fn rename_session(&mut self, id: Uuid, title: Option<&str>) -> Result<bool, Error> {
        let updated = self.conn.execute(
            "UPDATE sessions SET title = ?1, updated_at = ?2 WHERE id = ?3",
            params![title, now_unix(), id.to_string()],
        )?;
        Ok(updated > 0)
    }

    pub fn set_session_model(
        &mut self,
        id: Uuid,
        provider_id: Option<&str>,
        model: Option<&str>,
    ) -> Result<bool, Error> {
        let updated = self.conn.execute(
            "UPDATE sessions SET provider_id = ?1, model = ?2 WHERE id = ?3",
            params![provider_id, model, id.to_string()],
        )?;
        Ok(updated > 0)
    }

    pub fn delete_session(&mut self, id: Uuid) -> Result<bool, Error> {
        let deleted = self.conn.execute(
            "DELETE FROM sessions WHERE id = ?1",
            params![id.to_string()],
        )?;
        Ok(deleted > 0)
    }

    pub fn append_message(
        &mut self,
        session_id: Uuid,
        message: &ChatMessage,
    ) -> Result<i64, Error> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure_session_exists(&tx, session_id)?;

        let position: i64 = tx.query_row(
            "SELECT COALESCE(MAX(position), 0) + 1
             FROM messages WHERE session_id = ?1",
            params![session_id.to_string()],
            |row| row.get(0),
        )?;
        let message_json = serde_json::to_string(message)?;

        tx.execute(
            "INSERT INTO messages (session_id, position, message_json, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![session_id.to_string(), position, message_json, now_unix()],
        )?;
        tx.execute(
            "UPDATE sessions SET updated_at = ?1 WHERE id = ?2",
            params![now_unix(), session_id.to_string()],
        )?;
        tx.commit()?;

        Ok(position)
    }

    pub fn load_messages(&self, session_id: Uuid) -> Result<Vec<ChatMessage>, Error> {
        let mut stmt = self.conn.prepare(
            "SELECT message_json FROM messages
             WHERE session_id = ?1
             ORDER BY position ASC",
        )?;
        let rows = stmt.query_map(params![session_id.to_string()], |row| {
            row.get::<_, String>(0)
        })?;

        let mut messages = Vec::new();
        for row in rows {
            let json = row?;
            messages.push(serde_json::from_str(&json)?);
        }
        Ok(messages)
    }

    pub fn replace_messages(
        &mut self,
        session_id: Uuid,
        messages: &[ChatMessage],
    ) -> Result<(), Error> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure_session_exists(&tx, session_id)?;

        tx.execute(
            "DELETE FROM messages WHERE session_id = ?1",
            params![session_id.to_string()],
        )?;
        for (index, message) in messages.iter().enumerate() {
            let message_json = serde_json::to_string(message)?;
            tx.execute(
                "INSERT INTO messages (session_id, position, message_json, created_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    session_id.to_string(),
                    index as i64 + 1,
                    message_json,
                    now_unix()
                ],
            )?;
        }
        tx.execute(
            "UPDATE sessions SET updated_at = ?1 WHERE id = ?2",
            params![now_unix(), session_id.to_string()],
        )?;
        tx.commit()?;

        Ok(())
    }

    pub fn message_count(&self, session_id: Uuid) -> Result<u64, Error> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM messages WHERE session_id = ?1",
            params![session_id.to_string()],
            |row| row.get(0),
        )?;
        Ok(count.max(0) as u64)
    }

    /// Counts messages for all sessions in one query. Sessions without messages
    /// are not included.
    pub fn message_counts(&self) -> Result<std::collections::HashMap<Uuid, u64>, Error> {
        let mut stmt = self.conn.prepare(
            "SELECT session_id, COUNT(*) FROM messages GROUP BY session_id",
        )?;
        let rows = stmt.query_map([], |row| {
            let id: String = row.get(0)?;
            let count: i64 = row.get(1)?;
            Ok((id, count.max(0) as u64))
        })?;
        let mut counts = std::collections::HashMap::new();
        for row in rows {
            let (id, count) = row?;
            if let Ok(id) = Uuid::parse_str(&id) {
                counts.insert(id, count);
            }
        }
        Ok(counts)
    }
}

fn ensure_session_exists(conn: &Connection, session_id: Uuid) -> Result<(), Error> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sessions WHERE id = ?1)",
        params![session_id.to_string()],
        |row| row.get(0),
    )?;
    if exists {
        Ok(())
    } else {
        Err(Error::SessionNotFound(session_id))
    }
}

fn row_to_session(row: &rusqlite::Row<'_>) -> rusqlite::Result<Session> {
    let id: String = row.get(0)?;
    let id = Uuid::parse_str(&id).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
    })?;
    Ok(Session {
        id,
        title: row.get(1)?,
        provider_id: row.get(2)?,
        model: row.get(3)?,
        workspace_id: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

fn ensure_session_columns(conn: &Connection) -> Result<(), Error> {
    let mut stmt = conn.prepare("PRAGMA table_info(sessions)")?;
    let columns: Vec<String> = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if !columns.iter().any(|column| column == "provider_id") {
        conn.execute("ALTER TABLE sessions ADD COLUMN provider_id TEXT", [])?;
    }
    if !columns.iter().any(|column| column == "model") {
        conn.execute("ALTER TABLE sessions ADD COLUMN model TEXT", [])?;
    }
    if !columns.iter().any(|column| column == "workspace_id") {
        conn.execute("ALTER TABLE sessions ADD COLUMN workspace_id TEXT", [])?;
    }
    Ok(())
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::{ChatMessage, ToolCall, UserContent};

    fn store() -> SessionStore {
        SessionStore::open_in_memory().unwrap()
    }

    fn user(content: &str) -> ChatMessage {
        ChatMessage::User {
            content: UserContent::text(content),
            name: None,
        }
    }

    #[test]
    fn creates_and_fetches_session() {
        let mut store = store();
        let session = store.create_session(Some("Test chat")).unwrap();

        let loaded = store.get_session(session.id).unwrap().unwrap();
        assert_eq!(loaded.title.as_deref(), Some("Test chat"));
        assert_eq!(loaded.id, session.id);
        assert!(loaded.created_at > 0);
    }

    #[test]
    fn lists_sessions() {
        let mut store = store();
        let first = store.create_session(Some("First")).unwrap();
        let _second = store.create_session(Some("Second")).unwrap();

        let sessions = store.list_sessions().unwrap();
        assert_eq!(sessions.len(), 2);
        assert!(sessions.iter().any(|s| s.id == first.id));
    }

    #[test]
    fn renames_and_deletes_session() {
        let mut store = store();
        let session = store.create_session(None).unwrap();

        assert!(store.rename_session(session.id, Some("Renamed")).unwrap());
        let loaded = store.get_session(session.id).unwrap().unwrap();
        assert_eq!(loaded.title.as_deref(), Some("Renamed"));

        assert!(store.delete_session(session.id).unwrap());
        assert!(store.get_session(session.id).unwrap().is_none());
        assert!(!store.delete_session(session.id).unwrap());
    }

    #[test]
    fn stores_session_model() {
        let mut store = store();
        let session = store.create_session(None).unwrap();

        assert!(
            store
                .set_session_model(
                    session.id,
                    Some("openrouter"),
                    Some("anthropic/claude-sonnet-4")
                )
                .unwrap()
        );
        let loaded = store.get_session(session.id).unwrap().unwrap();
        assert_eq!(loaded.provider_id.as_deref(), Some("openrouter"));
        assert_eq!(loaded.model.as_deref(), Some("anthropic/claude-sonnet-4"));
    }

    #[test]
    fn migrates_sessions_without_model_columns() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (
                id TEXT PRIMARY KEY NOT NULL,
                title TEXT,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );",
        )
        .unwrap();
        let store = SessionStore::from_connection(conn).unwrap();
        let columns: Vec<String> = store
            .conn
            .prepare("PRAGMA table_info(sessions)")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert!(columns.iter().any(|column| column == "provider_id"));
        assert!(columns.iter().any(|column| column == "model"));
    }

    #[test]
    fn stores_sessions_in_workspaces() {
        let mut store = store();
        let local = store.create_session(Some("Local")).unwrap();
        let project = store
            .create_session_in_workspace(Some("Project"), Some("demo"))
            .unwrap();

        assert_eq!(local.workspace_id, None);
        assert_eq!(project.workspace_id.as_deref(), Some("demo"));

        let local_sessions = store.list_workspace_sessions(None).unwrap();
        assert_eq!(local_sessions.len(), 1);
        assert_eq!(local_sessions[0].id, local.id);

        let demo_sessions = store.list_workspace_sessions(Some("demo")).unwrap();
        assert_eq!(demo_sessions.len(), 1);
        assert_eq!(demo_sessions[0].id, project.id);
    }

    #[test]
    fn migrates_sessions_without_workspace_column() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (
                id TEXT PRIMARY KEY NOT NULL,
                title TEXT,
                provider_id TEXT,
                model TEXT,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );",
        )
        .unwrap();
        let store = SessionStore::from_connection(conn).unwrap();
        let columns: Vec<String> = store
            .conn
            .prepare("PRAGMA table_info(sessions)")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert!(columns.iter().any(|column| column == "workspace_id"));
    }

    #[test]
    fn appends_and_loads_messages_in_order() {
        let mut store = store();
        let session = store.create_session(None).unwrap();

        let position = store.append_message(session.id, &user("hello")).unwrap();
        assert_eq!(position, 1);
        store
            .append_message(
                session.id,
                &ChatMessage::Assistant {
                    content: Some("hi".to_string()),
                    name: None,
                    tool_calls: None,
                    prefix: None,
                    reasoning_content: None,
                    server_tool_calls: None,
                },
            )
            .unwrap();

        let messages = store.load_messages(session.id).unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0], user("hello"));
        assert_eq!(store.message_count(session.id).unwrap(), 2);
    }

    #[test]
    fn round_trips_tool_messages() {
        let mut store = store();
        let session = store.create_session(None).unwrap();
        let tool_call = ToolCall::new("call_1", "bash_command", r#"{"command":"ls"}"#);
        let assistant = ChatMessage::Assistant {
            content: None,
            name: None,
            tool_calls: Some(vec![tool_call]),
            prefix: None,
            reasoning_content: None,
            server_tool_calls: None,
        };
        let tool_result = ChatMessage::Tool {
            tool_call_id: "call_1".to_string(),
            content: UserContent::text("file.rs"),
        };

        store.append_message(session.id, &assistant).unwrap();
        store.append_message(session.id, &tool_result).unwrap();

        let messages = store.load_messages(session.id).unwrap();
        assert_eq!(messages, vec![assistant, tool_result]);
    }

    #[test]
    fn replace_messages_overwrites_history() {
        let mut store = store();
        let session = store.create_session(None).unwrap();
        store.append_message(session.id, &user("old")).unwrap();

        store
            .replace_messages(session.id, &[user("new one"), user("new two")])
            .unwrap();

        let messages = store.load_messages(session.id).unwrap();
        assert_eq!(messages, vec![user("new one"), user("new two")]);
        assert_eq!(store.message_count(session.id).unwrap(), 2);
    }

    #[test]
    fn delete_session_cascades_messages() {
        let mut store = store();
        let session = store.create_session(None).unwrap();
        store.append_message(session.id, &user("hello")).unwrap();

        store.delete_session(session.id).unwrap();

        let count: i64 = store
            .conn
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE session_id = ?1",
                params![session.id.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn missing_session_returns_error() {
        let mut store = store();
        let id = Uuid::new_v4();

        let err = store.append_message(id, &user("hello")).unwrap_err();
        assert!(matches!(err, Error::SessionNotFound(missing) if missing == id));
        assert!(store.load_messages(id).unwrap().is_empty());
        assert!(store.get_session(id).unwrap().is_none());
    }

    #[test]
    fn persists_across_reopen() {
        let path = std::env::temp_dir().join(format!("memory-test-{}.db", Uuid::new_v4()));
        let session_id;
        {
            let mut store = SessionStore::open(&path).unwrap();
            let session = store.create_session(Some("Persisted")).unwrap();
            session_id = session.id;
            store.append_message(session.id, &user("saved")).unwrap();
        }
        {
            let store = SessionStore::open(&path).unwrap();
            let session = store.get_session(session_id).unwrap().unwrap();
            assert_eq!(session.title.as_deref(), Some("Persisted"));
            let messages = store.load_messages(session_id).unwrap();
            assert_eq!(messages, vec![user("saved")]);
        }
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn concurrent_sessions_replace_messages_independently() {
        let path = std::env::temp_dir().join(format!("memory-concurrent-{}.db", Uuid::new_v4()));
        let mut store = SessionStore::open(&path).unwrap();
        let first = store.create_session(Some("First")).unwrap();
        let second = store.create_session(Some("Second")).unwrap();
        drop(store);

        let handles: Vec<_> = [first.id, second.id]
            .into_iter()
            .enumerate()
            .map(|(ix, session_id)| {
                let path = path.clone();
                std::thread::spawn(move || {
                    let mut store = SessionStore::open(&path).unwrap();
                    for step in 0..10 {
                        store
                            .replace_messages(
                                session_id,
                                &[user(&format!("{ix}-{step}")), user(&format!("tail-{step}"))],
                            )
                            .unwrap();
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }

        let store = SessionStore::open(&path).unwrap();
        for session_id in [first.id, second.id] {
            assert_eq!(store.message_count(session_id).unwrap(), 2);
        }
        for suffix in ["", "-wal", "-shm"] {
            let mut sidecar = path.as_os_str().to_os_string();
            sidecar.push(suffix);
            std::fs::remove_file(sidecar).ok();
        }
    }
}
