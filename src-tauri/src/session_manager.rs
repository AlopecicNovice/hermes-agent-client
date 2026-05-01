use std::path::Path;
use std::str::FromStr;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{Pool, Row, Sqlite};
use uuid::Uuid;

use crate::error::AppError;

#[derive(Clone)]
pub struct SessionManager {
    db: Pool<Sqlite>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub id: String,
    pub title: String,
    pub wsl_session_id: String,
    pub created_at: String,
    pub updated_at: String,
}

pub type SessionSummary = SessionInfo;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub session_id: String,
    pub role: String,
    pub content: String,
    pub status: String,
    pub tokens: Option<i64>,
    pub error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl SessionManager {
    pub async fn new(db_path: &Path) -> Result<Self, AppError> {
        let url = format!("sqlite://{}", db_path.to_string_lossy());
        let options = SqliteConnectOptions::from_str(&url)?
            .create_if_missing(true)
            .foreign_keys(true);
        let db = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(options)
            .await?;
        let manager = Self { db };
        manager.migrate().await?;
        Ok(manager)
    }

    async fn migrate(&self) -> Result<(), AppError> {
        for statement in include_str!("../migrations/001_init.sql").split(';') {
            let trimmed = statement.trim();
            if !trimmed.is_empty() {
                sqlx::query(trimmed).execute(&self.db).await?;
            }
        }
        Ok(())
    }

    pub async fn create_session(&self, wsl_session_id: String) -> Result<SessionInfo, AppError> {
        let id = Uuid::new_v4().to_string();
        let now = now();
        let title = "新对话".to_string();

        sqlx::query(
            r#"
            INSERT INTO sessions (id, title, wsl_session_id, created_at, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5)
            "#,
        )
        .bind(&id)
        .bind(&title)
        .bind(&wsl_session_id)
        .bind(&now)
        .bind(&now)
        .execute(&self.db)
        .await?;

        Ok(SessionInfo {
            id,
            title,
            wsl_session_id,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub async fn list_sessions(&self) -> Result<Vec<SessionSummary>, AppError> {
        let rows = sqlx::query(
            r#"
            SELECT id, title, wsl_session_id, created_at, updated_at
            FROM sessions
            ORDER BY updated_at DESC
            "#,
        )
        .fetch_all(&self.db)
        .await?;

        Ok(rows.into_iter().map(session_from_row).collect())
    }

    pub async fn get_session(&self, id: &str) -> Result<SessionInfo, AppError> {
        let row = sqlx::query(
            r#"
            SELECT id, title, wsl_session_id, created_at, updated_at
            FROM sessions
            WHERE id = ?1
            "#,
        )
        .bind(id)
        .fetch_optional(&self.db)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("session {id}")))?;

        Ok(session_from_row(row))
    }

    pub async fn delete_session(&self, id: &str) -> Result<(), AppError> {
        sqlx::query("DELETE FROM sessions WHERE id = ?1")
            .bind(id)
            .execute(&self.db)
            .await?;
        Ok(())
    }

    pub async fn list_messages(&self, session_id: &str) -> Result<Vec<Message>, AppError> {
        let rows = sqlx::query(
            r#"
            SELECT id, session_id, role, content, status, tokens, error, created_at, updated_at
            FROM messages
            WHERE session_id = ?1
            ORDER BY created_at ASC
            "#,
        )
        .bind(session_id)
        .fetch_all(&self.db)
        .await?;

        Ok(rows.into_iter().map(message_from_row).collect())
    }

    pub async fn insert_user_message(
        &self,
        session_id: &str,
        content: &str,
    ) -> Result<Message, AppError> {
        self.insert_message(Uuid::new_v4().to_string(), session_id, "user", content, "done")
            .await
    }

    pub async fn insert_assistant_streaming(
        &self,
        id: String,
        session_id: &str,
    ) -> Result<Message, AppError> {
        self.insert_message(id, session_id, "assistant", "", "streaming")
            .await
    }

    pub async fn update_message_done(
        &self,
        id: &str,
        content: &str,
        tokens: Option<i64>,
    ) -> Result<(), AppError> {
        let now = now();
        sqlx::query(
            r#"
            UPDATE messages
            SET content = ?1, status = 'done', tokens = ?2, error = NULL, updated_at = ?3
            WHERE id = ?4
            "#,
        )
        .bind(content)
        .bind(tokens)
        .bind(now)
        .bind(id)
        .execute(&self.db)
        .await?;
        Ok(())
    }

    pub async fn update_message_error(&self, id: &str, error: &str) -> Result<(), AppError> {
        let now = now();
        sqlx::query(
            r#"
            UPDATE messages
            SET status = 'error', error = ?1, updated_at = ?2
            WHERE id = ?3
            "#,
        )
        .bind(error)
        .bind(now)
        .bind(id)
        .execute(&self.db)
        .await?;
        Ok(())
    }

    pub async fn touch_session(&self, session_id: &str) -> Result<(), AppError> {
        let now = now();
        sqlx::query("UPDATE sessions SET updated_at = ?1 WHERE id = ?2")
            .bind(now)
            .bind(session_id)
            .execute(&self.db)
            .await?;
        Ok(())
    }

    pub async fn auto_title(&self, session_id: &str) -> Result<SessionInfo, AppError> {
        let session = self.get_session(session_id).await?;
        if session.title != "新对话" {
            return Ok(session);
        }

        let first_user = sqlx::query(
            r#"
            SELECT content
            FROM messages
            WHERE session_id = ?1 AND role = 'user'
            ORDER BY created_at ASC
            LIMIT 1
            "#,
        )
        .bind(session_id)
        .fetch_optional(&self.db)
        .await?;

        let Some(row) = first_user else {
            return Ok(session);
        };

        let content: String = row.try_get("content")?;
        let title = make_title(&content);
        let updated_at = now();
        sqlx::query("UPDATE sessions SET title = ?1, updated_at = ?2 WHERE id = ?3")
            .bind(&title)
            .bind(updated_at)
            .bind(session_id)
            .execute(&self.db)
            .await?;

        self.get_session(session_id).await
    }

    async fn insert_message(
        &self,
        id: String,
        session_id: &str,
        role: &str,
        content: &str,
        status: &str,
    ) -> Result<Message, AppError> {
        let now = now();
        sqlx::query(
            r#"
            INSERT INTO messages
              (id, session_id, role, content, status, tokens, error, created_at, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5, NULL, NULL, ?6, ?7)
            "#,
        )
        .bind(&id)
        .bind(session_id)
        .bind(role)
        .bind(content)
        .bind(status)
        .bind(&now)
        .bind(&now)
        .execute(&self.db)
        .await?;

        self.touch_session(session_id).await?;

        Ok(Message {
            id,
            session_id: session_id.to_string(),
            role: role.to_string(),
            content: content.to_string(),
            status: status.to_string(),
            tokens: None,
            error: None,
            created_at: now.clone(),
            updated_at: now,
        })
    }
}

fn session_from_row(row: sqlx::sqlite::SqliteRow) -> SessionInfo {
    SessionInfo {
        id: row.get("id"),
        title: row.get("title"),
        wsl_session_id: row.get("wsl_session_id"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    }
}

fn message_from_row(row: sqlx::sqlite::SqliteRow) -> Message {
    Message {
        id: row.get("id"),
        session_id: row.get("session_id"),
        role: row.get("role"),
        content: row.get("content"),
        status: row.get("status"),
        tokens: row.get("tokens"),
        error: row.get("error"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    }
}

fn now() -> String {
    Utc::now().to_rfc3339()
}

fn make_title(content: &str) -> String {
    let normalized = content.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut title: String = normalized.chars().take(32).collect();
    if normalized.chars().count() > 32 {
        title.push_str("...");
    }
    if title.is_empty() {
        "新对话".to_string()
    } else {
        title
    }
}
