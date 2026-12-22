//! Local storage (SQLite, one file in the app's data folder): conversations, messages, projects.

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::Path;

pub const DEFAULT_TITLE: &str = "New chat";

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub pinned: bool,
    pub archived: bool,
    pub project_id: Option<String>,
    pub assistant_id: Option<String>,
    /// which page the chat belongs to: "chat" (Orbem Chat, a plain assistant) or "code" (Orbem Code, the agent)
    pub mode: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Message {
    pub id: i64,
    pub conversation_id: String,
    pub role: String,
    pub content: String,
    pub created_at: i64,
    /// assistant: finish reason, tokens, speed, model, device, reasoning. user: attachments.
    pub meta: Value,
    /// 1 = thumbs up, -1 = thumbs down, 0 = none
    pub feedback: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Project {
    pub id: String,
    pub name: String,
    /// extra instructions sent to the model (as the system prompt) for every chat in the project
    pub instructions: String,
    /// optional folder whose CLAUDE.md / AGENTS.md are added to the instructions
    pub folder: String,
    pub created_at: i64,
    pub chat_count: i64,
}

/// A custom assistant (like a GPT): its own instructions, an emoji and conversation starters.
#[derive(Debug, Clone, Serialize, serde::Deserialize, PartialEq)]
pub struct Assistant {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub emoji: String,
    pub description: String,
    pub instructions: String,
    pub starters: Vec<String>,
    #[serde(default)]
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchHit {
    pub conversation_id: String,
    pub title: String,
    pub snippet: String,
    pub updated_at: i64,
    pub archived: bool,
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub struct Db {
    conn: Connection,
}

type R<T> = Result<T, String>;
fn e(err: rusqlite::Error) -> String {
    format!("database error: {err}")
}

const CONV_COLS: &str = "id, title, created_at, updated_at, pinned, archived, project_id, assistant_id, mode";
fn conv_row(r: &rusqlite::Row) -> rusqlite::Result<Conversation> {
    Ok(Conversation {
        id: r.get(0)?,
        title: r.get(1)?,
        created_at: r.get(2)?,
        updated_at: r.get(3)?,
        pinned: r.get::<_, i64>(4)? != 0,
        archived: r.get::<_, i64>(5)? != 0,
        project_id: r.get(6)?,
        assistant_id: r.get(7)?,
        mode: r.get(8)?,
    })
}

fn assistant_row(r: &rusqlite::Row) -> rusqlite::Result<Assistant> {
    let starters: String = r.get(5)?;
    Ok(Assistant {
        id: r.get(0)?,
        name: r.get(1)?,
        emoji: r.get(2)?,
        description: r.get(3)?,
        instructions: r.get(4)?,
        starters: serde_json::from_str(&starters).unwrap_or_default(),
        created_at: r.get(6)?,
    })
}

const MSG_COLS: &str = "id, conversation_id, role, content, created_at, meta, feedback";
#[derive(Debug, Clone, Serialize, serde::Deserialize, PartialEq)]
pub struct Canvas {
    pub id: String,
    pub conversation_id: String,
    pub title: String,
    pub kind: String,
    pub language: String,
    pub versions: Vec<Value>,
    pub user_edited: bool,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize, PartialEq)]
pub struct Memory {
    pub id: i64,
    pub content: String,
    pub conversation_id: Option<String>,
    pub created_at: i64,
}

fn msg_row(r: &rusqlite::Row) -> rusqlite::Result<Message> {
    let meta: String = r.get(5)?;
    Ok(Message {
        id: r.get(0)?,
        conversation_id: r.get(1)?,
        role: r.get(2)?,
        content: r.get(3)?,
        created_at: r.get(4)?,
        meta: serde_json::from_str(&meta).unwrap_or(Value::Null),
        feedback: r.get(6)?,
    })
}

impl Db {
    pub fn open(path: &Path) -> R<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|x| format!("cannot create {}: {x}", dir.display()))?;
        }
        Self::init(Connection::open(path).map_err(e)?)
    }

    pub fn open_in_memory() -> R<Self> {
        Self::init(Connection::open_in_memory().map_err(e)?)
    }

    fn has_column(conn: &Connection, table: &str, col: &str) -> R<bool> {
        let mut st = conn.prepare(&format!("PRAGMA table_info({table})")).map_err(e)?;
        let names = st.query_map([], |r| r.get::<_, String>(1)).map_err(e)?;
        for n in names {
            if n.map_err(e)? == col {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn init(conn: Connection) -> R<Self> {
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS projects (
                 id TEXT PRIMARY KEY,
                 name TEXT NOT NULL,
                 instructions TEXT NOT NULL DEFAULT '',
                 created_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS assistants (
                 id TEXT PRIMARY KEY,
                 name TEXT NOT NULL,
                 emoji TEXT NOT NULL DEFAULT '',
                 description TEXT NOT NULL DEFAULT '',
                 instructions TEXT NOT NULL DEFAULT '',
                 starters TEXT NOT NULL DEFAULT '[]',
                 created_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS conversations (
                 id TEXT PRIMARY KEY,
                 title TEXT NOT NULL,
                 created_at INTEGER NOT NULL,
                 updated_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS messages (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
                 role TEXT NOT NULL CHECK (role IN ('system','user','assistant')),
                 content TEXT NOT NULL,
                 created_at INTEGER NOT NULL,
                 meta TEXT NOT NULL DEFAULT '{}'
             );
             CREATE INDEX IF NOT EXISTS idx_messages_conv ON messages(conversation_id, id);
             CREATE TABLE IF NOT EXISTS documents (
                 id TEXT PRIMARY KEY,
                 conversation_id TEXT,
                 project_id TEXT,
                 name TEXT NOT NULL,
                 chars INTEGER NOT NULL,
                 created_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS doc_chunks (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 doc_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
                 idx INTEGER NOT NULL,
                 text TEXT NOT NULL,
                 emb BLOB
             );
             CREATE INDEX IF NOT EXISTS idx_chunks_doc ON doc_chunks(doc_id);
             CREATE TABLE IF NOT EXISTS canvases (
                 id TEXT PRIMARY KEY,
                 conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
                 title TEXT NOT NULL,
                 kind TEXT NOT NULL DEFAULT 'document',
                 language TEXT NOT NULL DEFAULT '',
                 versions TEXT NOT NULL DEFAULT '[]',
                 user_edited INTEGER NOT NULL DEFAULT 0,
                 updated_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS memories (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 content TEXT NOT NULL,
                 conversation_id TEXT,
                 created_at INTEGER NOT NULL
             );",
        )
        .map_err(e)?;
        // migrations for databases created by earlier versions (adds columns, keeps all data)
        let adds = [
            ("conversations", "pinned", "INTEGER NOT NULL DEFAULT 0"),
            ("conversations", "archived", "INTEGER NOT NULL DEFAULT 0"),
            ("conversations", "project_id", "TEXT REFERENCES projects(id) ON DELETE SET NULL"),
            ("messages", "feedback", "INTEGER NOT NULL DEFAULT 0"),
            ("projects", "folder", "TEXT NOT NULL DEFAULT ''"),
            ("conversations", "assistant_id", "TEXT REFERENCES assistants(id) ON DELETE SET NULL"),
        ];
        for (table, col, decl) in adds {
            if !Self::has_column(&conn, table, col)? {
                conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {col} {decl}")).map_err(e)?;
            }
        }
        // Chat vs Code pages (2026-12-09): chats in a project or where the agent used tools are Code chats
        if !Self::has_column(&conn, "conversations", "mode")? {
            conn.execute_batch(
                "ALTER TABLE conversations ADD COLUMN mode TEXT NOT NULL DEFAULT 'chat';
                 UPDATE conversations SET mode = 'code' WHERE project_id IS NOT NULL OR id IN
                   (SELECT conversation_id FROM messages WHERE json_type(meta, '$.tools') = 'array');",
            )
            .map_err(e)?;
        }
        Ok(Self { conn })
    }

    // ---------- conversations ----------

    pub fn list_conversations(&self, archived: bool) -> R<Vec<Conversation>> {
        let mut st = self
            .conn
            .prepare(&format!(
                "SELECT {CONV_COLS} FROM conversations WHERE archived = ?1 ORDER BY updated_at DESC"
            ))
            .map_err(e)?;
        let rows = st.query_map(params![archived as i64], conv_row).map_err(e)?;
        rows.collect::<Result<_, _>>().map_err(e)
    }

    pub fn get_conversation(&self, id: &str) -> R<Option<Conversation>> {
        self.conn
            .query_row(&format!("SELECT {CONV_COLS} FROM conversations WHERE id = ?1"), params![id], conv_row)
            .optional()
            .map_err(e)
    }

    pub fn create_conversation(&self, title: Option<&str>, project_id: Option<&str>) -> R<Conversation> {
        self.create_conversation_with(title, project_id, None)
    }

    pub fn create_conversation_with(&self, title: Option<&str>, project_id: Option<&str>, assistant_id: Option<&str>) -> R<Conversation> {
        self.create_conversation_mode(title, project_id, assistant_id, "chat")
    }

    pub fn create_conversation_mode(&self, title: Option<&str>, project_id: Option<&str>, assistant_id: Option<&str>, mode: &str) -> R<Conversation> {
        let now = now_ms();
        let id = uuid::Uuid::new_v4().to_string();
        let mode = if mode == "code" { "code" } else { "chat" };
        self.conn
            .execute(
                "INSERT INTO conversations (id, title, created_at, updated_at, project_id, assistant_id, mode) VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6)",
                params![id, title.unwrap_or(DEFAULT_TITLE), now, project_id, assistant_id, mode],
            )
            .map_err(e)?;
        Ok(self.get_conversation(&id)?.unwrap())
    }

    // ---------- assistants ----------

    pub fn list_assistants(&self) -> R<Vec<Assistant>> {
        let mut st = self
            .conn
            .prepare("SELECT id, name, emoji, description, instructions, starters, created_at FROM assistants ORDER BY created_at DESC")
            .map_err(e)?;
        let rows = st.query_map([], assistant_row).map_err(e)?;
        rows.collect::<Result<_, _>>().map_err(e)
    }

    /// A built-in companion: an assistant with a fixed id, kept up to date with the app's version of it.
    pub fn put_companion(&self, id: &str, name: &str, emoji: &str, description: &str, instructions: &str) -> R<()> {
        self.conn.execute(
            "INSERT INTO assistants (id, name, emoji, description, instructions, starters, created_at) VALUES (?1, ?2, ?3, ?4, ?5, '[]', ?6)
             ON CONFLICT(id) DO UPDATE SET name = ?2, emoji = ?3, description = ?4, instructions = ?5",
            params![id, name, emoji, description, instructions, now_ms()]).map_err(e)?;
        Ok(())
    }

    pub fn get_assistant(&self, id: &str) -> R<Option<Assistant>> {
        self.conn
            .query_row("SELECT id, name, emoji, description, instructions, starters, created_at FROM assistants WHERE id = ?1", params![id], assistant_row)
            .optional()
            .map_err(e)
    }

    /// Create (empty id) or update an assistant.
    pub fn save_assistant(&self, a: &Assistant) -> R<Assistant> {
        let name = a.name.trim();
        if name.is_empty() {
            return Err("give the assistant a name".into());
        }
        if a.instructions.trim().is_empty() {
            return Err("write the assistant's instructions".into());
        }
        let starters: Vec<String> = a.starters.iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).take(6).collect();
        let emoji: String = a.emoji.trim().chars().take(4).collect();
        let id = if a.id.is_empty() { uuid::Uuid::new_v4().to_string() } else { a.id.clone() };
        let starters_json = serde_json::to_string(&starters).unwrap();
        if a.id.is_empty() {
            self.conn
                .execute(
                    "INSERT INTO assistants (id, name, emoji, description, instructions, starters, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![id, name, emoji, a.description.trim(), a.instructions.trim(), starters_json, now_ms()],
                )
                .map_err(e)?;
        } else {
            let n = self
                .conn
                .execute(
                    "UPDATE assistants SET name = ?2, emoji = ?3, description = ?4, instructions = ?5, starters = ?6 WHERE id = ?1",
                    params![id, name, emoji, a.description.trim(), a.instructions.trim(), starters_json],
                )
                .map_err(e)?;
            if n == 0 {
                return Err("assistant not found".into());
            }
        }
        Ok(self.get_assistant(&id)?.unwrap())
    }

    /// Deletes the assistant; its chats are kept (they become normal chats).
    pub fn delete_assistant(&self, id: &str) -> R<()> {
        self.conn.execute("DELETE FROM assistants WHERE id = ?1", params![id]).map_err(e)?;
        Ok(())
    }

    /// Restore an export made by `export_all`. Existing items (same id) are kept, not overwritten.
    /// Returns (conversations, messages, projects) added.
    pub fn import_all(&self, data: &Value) -> R<(usize, usize, usize)> {
        let (mut nc, mut nm, mut np) = (0, 0, 0);
        let tx = self.conn.unchecked_transaction().map_err(e)?;
        for p in data["projects"].as_array().into_iter().flatten() {
            np += tx
                .execute(
                    "INSERT OR IGNORE INTO projects (id, name, instructions, created_at, folder) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![p["id"].as_str(), p["name"].as_str().unwrap_or("Imported"), p["instructions"].as_str().unwrap_or(""),
                            p["created_at"].as_i64().unwrap_or_else(now_ms), p["folder"].as_str().unwrap_or("")],
                )
                .map_err(e)?;
        }
        for item in data["conversations"].as_array().into_iter().flatten() {
            let c = &item["conversation"];
            let Some(id) = c["id"].as_str() else { continue };
            let project = c["project_id"].as_str().filter(|p| self.get_project(p).ok().flatten().is_some());
            // the page it belongs to; older exports don't say: project chats are Orbem Code chats
            let mode = if c["mode"].as_str() == Some("code") || (c["mode"].is_null() && project.is_some()) { "code" } else { "chat" };
            let added = tx
                .execute(
                    "INSERT OR IGNORE INTO conversations (id, title, created_at, updated_at, pinned, archived, project_id, mode) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![id, c["title"].as_str().unwrap_or(DEFAULT_TITLE), c["created_at"].as_i64().unwrap_or(0),
                            c["updated_at"].as_i64().unwrap_or(0), c["pinned"].as_bool().unwrap_or(false) as i64,
                            c["archived"].as_bool().unwrap_or(false) as i64, project, mode],
                )
                .map_err(e)?;
            if added == 0 {
                continue; // already here: keep the local copy
            }
            nc += 1;
            for m in item["messages"].as_array().into_iter().flatten() {
                let role = m["role"].as_str().unwrap_or("");
                if !["user", "assistant", "system"].contains(&role) {
                    continue;
                }
                nm += tx
                    .execute(
                        "INSERT INTO messages (conversation_id, role, content, created_at, meta, feedback) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                        params![id, role, m["content"].as_str().unwrap_or(""), m["created_at"].as_i64().unwrap_or(0),
                                m["meta"].to_string(), m["feedback"].as_i64().unwrap_or(0)],
                    )
                    .map_err(e)?;
            }
        }
        tx.commit().map_err(e)?;
        Ok((nc, nm, np))
    }

    fn update_one(&self, sql: &str, id: &str, v: &dyn rusqlite::ToSql) -> R<()> {
        let n = self.conn.execute(sql, params![id, v]).map_err(e)?;
        if n == 0 {
            return Err(format!("no conversation {id}"));
        }
        Ok(())
    }

    pub fn rename_conversation(&self, id: &str, title: &str) -> R<()> {
        let title = title.trim();
        if title.is_empty() {
            return Err("title cannot be empty".into());
        }
        self.update_one("UPDATE conversations SET title = ?2 WHERE id = ?1", id, &title)
    }

    pub fn set_pinned(&self, id: &str, pinned: bool) -> R<()> {
        self.update_one("UPDATE conversations SET pinned = ?2 WHERE id = ?1", id, &(pinned as i64))
    }

    pub fn set_archived(&self, id: &str, archived: bool) -> R<()> {
        self.update_one("UPDATE conversations SET archived = ?2, pinned = 0 WHERE id = ?1", id, &(archived as i64))
    }

    pub fn set_project(&self, id: &str, project_id: Option<&str>) -> R<()> {
        if let Some(p) = project_id {
            if self.get_project(p)?.is_none() {
                return Err("project not found".into());
            }
        }
        self.update_one("UPDATE conversations SET project_id = ?2 WHERE id = ?1", id, &project_id)
    }

    pub fn delete_conversation(&self, id: &str) -> R<()> {
        self.conn.execute("DELETE FROM conversations WHERE id = ?1", params![id]).map_err(e)?;
        Ok(())
    }

    pub fn delete_all_conversations(&self) -> R<usize> {
        self.conn.execute("DELETE FROM conversations", []).map_err(e)
    }

    pub fn archive_all(&self) -> R<usize> {
        self.conn.execute("UPDATE conversations SET archived = 1, pinned = 0 WHERE archived = 0", []).map_err(e)
    }

    // ---------- messages ----------

    pub fn messages(&self, conversation_id: &str) -> R<Vec<Message>> {
        let mut st = self
            .conn
            .prepare(&format!("SELECT {MSG_COLS} FROM messages WHERE conversation_id = ?1 ORDER BY id"))
            .map_err(e)?;
        let rows = st.query_map(params![conversation_id], msg_row).map_err(e)?;
        rows.collect::<Result<_, _>>().map_err(e)
    }

    pub fn get_message(&self, id: i64) -> R<Option<Message>> {
        self.conn
            .query_row(&format!("SELECT {MSG_COLS} FROM messages WHERE id = ?1"), params![id], msg_row)
            .optional()
            .map_err(e)
    }

    // ---- canvases: documents and code the model writes in the side panel; every version is kept ----
    pub fn canvases(&self, conversation_id: &str) -> R<Vec<Canvas>> {
        let mut st = self.conn.prepare("SELECT id, conversation_id, title, kind, language, versions, user_edited, updated_at FROM canvases WHERE conversation_id = ?1 ORDER BY updated_at").map_err(e)?;
        let rows = st.query_map(params![conversation_id], |r| {
            let v: String = r.get(5)?;
            Ok(Canvas { id: r.get(0)?, conversation_id: r.get(1)?, title: r.get(2)?, kind: r.get(3)?, language: r.get(4)?,
                        versions: serde_json::from_str(&v).unwrap_or_default(), user_edited: r.get::<_, i64>(6)? != 0, updated_at: r.get(7)? })
        }).map_err(e)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(e)
    }
    /// A new version of the canvas with this title (created if new). `by`: "model" or "user".
    pub fn save_canvas(&self, conversation_id: &str, title: &str, kind: &str, language: &str, content: &str, by: &str) -> R<Canvas> {
        let now = now_ms();
        let existing = self.canvases(conversation_id)?.into_iter().find(|c| c.title.eq_ignore_ascii_case(title));
        let mut c = existing.unwrap_or(Canvas { id: uuid::Uuid::new_v4().to_string(), conversation_id: conversation_id.into(), title: title.into(),
            kind: kind.into(), language: language.into(), versions: vec![], user_edited: false, updated_at: now });
        if !kind.is_empty() { c.kind = kind.into(); }
        if !language.is_empty() { c.language = language.into(); }
        c.versions.push(json!({"content": content, "by": by, "at": now}));
        c.user_edited = by == "user";
        c.updated_at = now;
        self.conn.execute("INSERT INTO canvases (id, conversation_id, title, kind, language, versions, user_edited, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET kind = ?4, language = ?5, versions = ?6, user_edited = ?7, updated_at = ?8",
            params![c.id, c.conversation_id, c.title, c.kind, c.language, serde_json::to_string(&c.versions).unwrap(), c.user_edited as i64, now]).map_err(e)?;
        Ok(c)
    }
    pub fn clear_canvas_edits(&self, conversation_id: &str) -> R<()> {
        self.conn.execute("UPDATE canvases SET user_edited = 0 WHERE conversation_id = ?1", params![conversation_id]).map_err(e)?;
        Ok(())
    }

    // ---- documents (searched by the model) ----
    pub fn add_document(&self, conversation_id: &str, project_id: Option<&str>, name: &str, chunks: &[(String, Vec<f32>)], chars: usize) -> R<String> {
        let id = uuid::Uuid::new_v4().to_string();
        self.conn.execute("INSERT INTO documents (id, conversation_id, project_id, name, chars, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, conversation_id, project_id, name, chars as i64, now_ms()]).map_err(e)?;
        let tx = self.conn.unchecked_transaction().map_err(e)?;
        for (i, (t, v)) in chunks.iter().enumerate() {
            tx.execute("INSERT INTO doc_chunks (doc_id, idx, text, emb) VALUES (?1, ?2, ?3, ?4)",
                params![id, i as i64, t, if v.is_empty() { None } else { Some(crate::docs::to_blob(v)) }]).map_err(e)?;
        }
        tx.commit().map_err(e)?;
        Ok(id)
    }
    /// Names of the documents this chat can search (its own, and its project's).
    pub fn document_names(&self, conversation_id: &str, project_id: Option<&str>) -> R<Vec<String>> {
        let mut st = self.conn.prepare("SELECT name FROM documents WHERE conversation_id = ?1 OR (?2 IS NOT NULL AND project_id = ?2) ORDER BY created_at").map_err(e)?;
        let rows = st.query_map(params![conversation_id, project_id], |r| r.get::<_, String>(0)).map_err(e)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(e)
    }
    pub fn document_chunks(&self, conversation_id: &str, project_id: Option<&str>) -> R<Vec<(String, i64, String, Vec<f32>)>> {
        let mut st = self.conn.prepare(
            "SELECT d.name, c.idx, c.text, c.emb FROM doc_chunks c JOIN documents d ON d.id = c.doc_id
             WHERE d.conversation_id = ?1 OR (?2 IS NOT NULL AND d.project_id = ?2)").map_err(e)?;
        let rows = st.query_map(params![conversation_id, project_id], |r| {
            let b: Option<Vec<u8>> = r.get(3)?;
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, b.map(|b| crate::docs::from_blob(&b)).unwrap_or_default()))
        }).map_err(e)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(e)
    }

    // ---- memory: facts about the user that carry across chats ----
    pub fn add_memory(&self, content: &str, conversation_id: Option<&str>) -> R<Memory> {
        let now = now_ms();
        self.conn.execute("INSERT INTO memories (content, conversation_id, created_at) VALUES (?1, ?2, ?3)",
            params![content, conversation_id, now]).map_err(e)?;
        Ok(Memory { id: self.conn.last_insert_rowid(), content: content.into(), conversation_id: conversation_id.map(Into::into), created_at: now })
    }
    pub fn memories(&self) -> R<Vec<Memory>> {
        let mut st = self.conn.prepare("SELECT id, content, conversation_id, created_at FROM memories ORDER BY id").map_err(e)?;
        let rows = st.query_map([], |r| Ok(Memory { id: r.get(0)?, content: r.get(1)?, conversation_id: r.get(2)?, created_at: r.get(3)? })).map_err(e)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(e)
    }
    pub fn delete_memory(&self, id: i64) -> R<()> {
        self.conn.execute("DELETE FROM memories WHERE id = ?1", params![id]).map_err(e)?;
        Ok(())
    }
    pub fn clear_memories(&self) -> R<()> {
        self.conn.execute("DELETE FROM memories", []).map_err(e)?;
        Ok(())
    }

    pub fn set_message_meta(&self, id: i64, meta: &Value) -> R<()> {
        self.conn.execute("UPDATE messages SET meta = ?1 WHERE id = ?2", rusqlite::params![meta.to_string(), id]).map_err(e)?;
        Ok(())
    }

    pub fn add_message(&self, conversation_id: &str, role: &str, content: &str, meta: &Value) -> R<Message> {
        let now = now_ms();
        self.conn
            .execute(
                "INSERT INTO messages (conversation_id, role, content, created_at, meta) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![conversation_id, role, content, now, meta.to_string()],
            )
            .map_err(e)?;
        let id = self.conn.last_insert_rowid();
        self.touch(conversation_id, now)?;
        Ok(self.get_message(id)?.unwrap())
    }

    /// A copy of a chat up to and including one message, with its canvases and documents.
    pub fn branch_conversation(&self, from: &Conversation, message_id: i64) -> R<Conversation> {
        if self.get_message(message_id)?.is_none_or(|m| m.conversation_id != from.id) {
            return Err("that message is not in this chat".into());
        }
        let base = from.title.strip_suffix(" (branch)").unwrap_or(&from.title);
        let tx = self.conn.unchecked_transaction().map_err(e)?;
        let new = self.create_conversation_mode(Some(&format!("{base} (branch)")), from.project_id.as_deref(), from.assistant_id.as_deref(), &from.mode)?;
        // "Undo changes" belongs to the original reply and its files, so copies don't offer it
        self.conn.execute("INSERT INTO messages (conversation_id, role, content, created_at, meta)
            SELECT ?1, role, content, created_at, json_remove(meta, '$.checkpoint') FROM messages WHERE conversation_id = ?2 AND id <= ?3 ORDER BY id",
            params![new.id, from.id, message_id]).map_err(e)?;
        self.conn.execute("INSERT INTO canvases (id, conversation_id, title, kind, language, versions, user_edited, updated_at)
            SELECT lower(hex(randomblob(16))), ?1, title, kind, language, versions, user_edited, updated_at FROM canvases WHERE conversation_id = ?2",
            params![new.id, from.id]).map_err(e)?;
        let docs: Vec<String> = {
            let mut st = self.conn.prepare("SELECT id FROM documents WHERE conversation_id = ?1 AND project_id IS NULL").map_err(e)?;
            let rows = st.query_map(params![from.id], |r| r.get(0)).map_err(e)?;
            rows.collect::<Result<_, _>>().map_err(e)?
        };
        for d in docs {
            let id = uuid::Uuid::new_v4().to_string();
            self.conn.execute("INSERT INTO documents (id, conversation_id, project_id, name, chars, created_at)
                SELECT ?1, ?2, NULL, name, chars, created_at FROM documents WHERE id = ?3", params![id, new.id, d]).map_err(e)?;
            self.conn.execute("INSERT INTO doc_chunks (doc_id, idx, text, emb) SELECT ?1, idx, text, emb FROM doc_chunks WHERE doc_id = ?2 ORDER BY idx",
                params![id, d]).map_err(e)?;
        }
        tx.commit().map_err(e)?;
        Ok(new)
    }

    /// A branched chat works in a copy of the folder: its history has to name that copy, or the model
    /// would go on changing the original's files.
    pub fn move_paths(&self, conversation_id: &str, from: &str, to: &str) -> R<()> {
        let esc = |s: &str| serde_json::to_string(s).unwrap_or_default().trim_matches('"').to_string();
        self.conn.execute("UPDATE messages SET content = replace(content, ?2, ?3), meta = replace(replace(meta, ?4, ?5), ?6, ?7) WHERE conversation_id = ?1",
            params![conversation_id, from, to, esc(&esc(from)), esc(&esc(to)), esc(from), esc(to)]).map_err(e)?;
        Ok(())
    }

    fn touch(&self, conversation_id: &str, now: i64) -> R<()> {
        self.conn
            .execute("UPDATE conversations SET updated_at = ?2 WHERE id = ?1", params![conversation_id, now])
            .map_err(e)?;
        Ok(())
    }

    pub fn set_feedback(&self, message_id: i64, value: i64) -> R<()> {
        if ![-1, 0, 1].contains(&value) {
            return Err("feedback must be -1, 0 or 1".into());
        }
        self.conn
            .execute("UPDATE messages SET feedback = ?2 WHERE id = ?1 AND role = 'assistant'", params![message_id, value])
            .map_err(e)?;
        Ok(())
    }

    /// Edit a user message: replace its text and drop everything after it (the reply is regenerated).
    pub fn edit_user_message(&self, message_id: i64, content: &str) -> R<Message> {
        let m = self.get_message(message_id)?.ok_or("message not found")?;
        if m.role != "user" {
            return Err("only your own messages can be edited".into());
        }
        if content.trim().is_empty() {
            return Err("message is empty".into());
        }
        self.conn
            .execute("UPDATE messages SET content = ?2 WHERE id = ?1", params![message_id, content])
            .map_err(e)?;
        self.conn
            .execute(
                "DELETE FROM messages WHERE conversation_id = ?1 AND id > ?2",
                params![m.conversation_id, message_id],
            )
            .map_err(e)?;
        self.touch(&m.conversation_id, now_ms())?;
        Ok(self.get_message(message_id)?.unwrap())
    }

    /// For Regenerate: remove the trailing assistant reply (if the conversation ends with one).
    pub fn delete_trailing_assistant(&self, conversation_id: &str) -> R<bool> {
        let last: Option<(i64, String)> = self
            .conn
            .query_row(
                "SELECT id, role FROM messages WHERE conversation_id = ?1 ORDER BY id DESC LIMIT 1",
                params![conversation_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(e)?;
        match last {
            Some((id, role)) if role == "assistant" => {
                self.conn.execute("DELETE FROM messages WHERE id = ?1", params![id]).map_err(e)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    // ---------- projects ----------

    pub fn list_projects(&self) -> R<Vec<Project>> {
        let mut st = self
            .conn
            .prepare(
                "SELECT p.id, p.name, p.instructions, p.created_at, p.folder,
                        (SELECT COUNT(*) FROM conversations c WHERE c.project_id = p.id AND c.archived = 0)
                 FROM projects p ORDER BY p.created_at DESC",
            )
            .map_err(e)?;
        let rows = st
            .query_map([], |r| {
                Ok(Project { id: r.get(0)?, name: r.get(1)?, instructions: r.get(2)?, created_at: r.get(3)?, folder: r.get(4)?, chat_count: r.get(5)? })
            })
            .map_err(e)?;
        rows.collect::<Result<_, _>>().map_err(e)
    }

    pub fn get_project(&self, id: &str) -> R<Option<Project>> {
        Ok(self.list_projects()?.into_iter().find(|p| p.id == id))
    }

    pub fn create_project(&self, name: &str, instructions: &str, folder: &str) -> R<Project> {
        let name = name.trim();
        if name.is_empty() {
            return Err("project name cannot be empty".into());
        }
        let id = uuid::Uuid::new_v4().to_string();
        self.conn
            .execute(
                "INSERT INTO projects (id, name, instructions, created_at, folder) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, name, instructions.trim(), now_ms(), folder.trim()],
            )
            .map_err(e)?;
        Ok(self.get_project(&id)?.unwrap())
    }

    pub fn update_project(&self, id: &str, name: &str, instructions: &str, folder: &str) -> R<Project> {
        let name = name.trim();
        if name.is_empty() {
            return Err("project name cannot be empty".into());
        }
        let n = self
            .conn
            .execute("UPDATE projects SET name = ?2, instructions = ?3, folder = ?4 WHERE id = ?1", params![id, name, instructions.trim(), folder.trim()])
            .map_err(e)?;
        if n == 0 {
            return Err("project not found".into());
        }
        Ok(self.get_project(id)?.unwrap())
    }

    /// Deletes the project only; its chats stay (moved out of the project).
    pub fn delete_project(&self, id: &str) -> R<()> {
        self.conn.execute("DELETE FROM projects WHERE id = ?1", params![id]).map_err(e)?;
        Ok(())
    }

    // ---------- search, stats, export ----------

    pub fn search(&self, query: &str) -> R<Vec<SearchHit>> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(vec![]);
        }
        let like = format!("%{}%", q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        let mut st = self
            .conn
            .prepare(
                "SELECT c.id, c.title, c.updated_at, c.archived,
                        (SELECT m.content FROM messages m WHERE m.conversation_id = c.id
                           AND m.content LIKE ?1 ESCAPE '\\' ORDER BY m.id DESC LIMIT 1)
                 FROM conversations c
                 WHERE c.title LIKE ?1 ESCAPE '\\'
                    OR EXISTS (SELECT 1 FROM messages m WHERE m.conversation_id = c.id AND m.content LIKE ?1 ESCAPE '\\')
                 ORDER BY c.archived, c.updated_at DESC LIMIT 50",
            )
            .map_err(e)?;
        let rows = st
            .query_map(params![like], |r| {
                let body: Option<String> = r.get(4)?;
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)? != 0, body))
            })
            .map_err(e)?;
        let mut hits = vec![];
        for row in rows {
            let (id, title, updated_at, archived, body) = row.map_err(e)?;
            let snippet = body.map(|b| snippet(&b, q)).unwrap_or_default();
            hits.push(SearchHit { conversation_id: id, title, snippet, updated_at, archived });
        }
        Ok(hits)
    }

    pub fn usage_stats(&self) -> R<Value> {
        let one = |sql: &str| -> R<f64> {
            self.conn.query_row(sql, [], |r| r.get::<_, Option<f64>>(0)).map(|v| v.unwrap_or(0.0)).map_err(e)
        };
        Ok(json!({
            "conversations": one("SELECT COUNT(*) FROM conversations WHERE archived = 0")?,
            "archived": one("SELECT COUNT(*) FROM conversations WHERE archived = 1")?,
            "projects": one("SELECT COUNT(*) FROM projects")?,
            "user_messages": one("SELECT COUNT(*) FROM messages WHERE role = 'user'")?,
            "replies": one("SELECT COUNT(*) FROM messages WHERE role = 'assistant'")?,
            "tokens_generated": one("SELECT SUM(json_extract(meta, '$.tokens')) FROM messages WHERE role = 'assistant'")?,
            "avg_tok_s": one("SELECT AVG(json_extract(meta, '$.tok_s')) FROM messages WHERE role = 'assistant' AND json_extract(meta, '$.tok_s') IS NOT NULL")?,
            "stopped": one("SELECT COUNT(*) FROM messages WHERE role = 'assistant' AND json_extract(meta, '$.reason') = 'cancelled'")?,
            "thumbs_up": one("SELECT COUNT(*) FROM messages WHERE feedback = 1")?,
            "thumbs_down": one("SELECT COUNT(*) FROM messages WHERE feedback = -1")?,
            "assistants": one("SELECT COUNT(*) FROM assistants")?,
            "tokens_today": self.tokens_since(start_of_day_ms(0))?,
            "replies_today": self.conn.query_row("SELECT COUNT(*) FROM messages WHERE role = 'assistant' AND created_at >= ?1", params![start_of_day_ms(0)], |r| r.get::<_, f64>(0)).map_err(e)?,
            "tokens_week": self.tokens_since(start_of_day_ms(6))?,
            "window_5h": self.window(now_ms() - 5 * 3_600_000)?,
            "window_7d": self.window(now_ms() - 7 * 86_400_000)?,
            "gpu_seconds_week": self.conn.query_row("SELECT SUM(json_extract(meta, '$.seconds')) FROM messages WHERE role = 'assistant' AND created_at >= ?1", params![start_of_day_ms(6)], |r| r.get::<_, Option<f64>>(0)).map_err(e)?.unwrap_or(0.0),
        }))
    }

    /// Replies, tokens written, prompt tokens read and generation time since `since_ms`.
    fn window(&self, since_ms: i64) -> R<Value> {
        self.conn
            .query_row(
                "SELECT COUNT(*), SUM(json_extract(meta, '$.tokens')), SUM(json_extract(meta, '$.prompt_tokens')),                  SUM(json_extract(meta, '$.seconds')),                  SUM(CASE WHEN json_type(meta, '$.tools') = 'array' THEN json_array_length(meta, '$.tools') ELSE 0 END)                  FROM messages WHERE role = 'assistant' AND created_at >= ?1",
                params![since_ms],
                |r| Ok(json!({
                    "replies": r.get::<_, f64>(0)?,
                    "tokens": r.get::<_, Option<f64>>(1)?.unwrap_or(0.0),
                    "prompt_tokens": r.get::<_, Option<f64>>(2)?.unwrap_or(0.0),
                    "seconds": r.get::<_, Option<f64>>(3)?.unwrap_or(0.0),
                    "tool_calls": r.get::<_, Option<f64>>(4)?.unwrap_or(0.0),
                })),
            )
            .map_err(e)
    }

    fn tokens_since(&self, since_ms: i64) -> R<f64> {
        self.conn
            .query_row(
                "SELECT SUM(json_extract(meta, '$.tokens')) FROM messages WHERE role = 'assistant' AND created_at >= ?1",
                params![since_ms],
                |r| r.get::<_, Option<f64>>(0),
            )
            .map(|v| v.unwrap_or(0.0))
            .map_err(e)
    }

    pub fn export_markdown(&self, conversation_id: &str) -> R<(String, String)> {
        let c = self.get_conversation(conversation_id)?.ok_or("conversation not found")?;
        let mut md = format!("# {}\n\n", c.title);
        for m in self.messages(conversation_id)? {
            let who = if m.role == "user" { "You" } else { "Orbem" };
            md.push_str(&format!("## {who}\n\n"));
            if let Some(atts) = m.meta.get("attachments").and_then(|a| a.as_array()) {
                for a in atts {
                    md.push_str(&format!("*Attached: {}*\n\n", a["name"].as_str().unwrap_or("file")));
                }
            }
            md.push_str(m.content.trim_end());
            md.push_str("\n\n");
        }
        Ok((c.title, md))
    }

    pub fn export_all(&self) -> R<Value> {
        let mut convs = vec![];
        for archived in [false, true] {
            for c in self.list_conversations(archived)? {
                let msgs = self.messages(&c.id)?;
                convs.push(json!({"conversation": c, "messages": msgs}));
            }
        }
        Ok(json!({"exported_at": now_ms(), "projects": self.list_projects()?, "conversations": convs}))
    }
}

/// Local midnight `days_ago` days back, in ms (uses the PC's current UTC offset).
fn start_of_day_ms(days_ago: i64) -> i64 {
    let now = now_ms();
    let offset_ms = local_utc_offset_minutes() * 60_000;
    let local = now + offset_ms;
    let midnight_local = local - local.rem_euclid(86_400_000);
    midnight_local - offset_ms - days_ago * 86_400_000
}

#[cfg(windows)]
fn local_utc_offset_minutes() -> i64 {
    #[repr(C)]
    struct SystemTime { y: u16, mo: u16, dow: u16, d: u16, h: u16, mi: u16, s: u16, ms: u16 }
    #[repr(C)]
    struct Tzi { bias: i32, sname: [u16; 32], sdate: SystemTime, sbias: i32, dname: [u16; 32], ddate: SystemTime, dbias: i32 }
    extern "system" {
        fn GetTimeZoneInformation(tz: *mut Tzi) -> u32;
    }
    let mut tz: Tzi = unsafe { std::mem::zeroed() };
    let r = unsafe { GetTimeZoneInformation(&mut tz) };
    let bias = tz.bias + if r == 2 { tz.dbias } else { tz.sbias }; // 2 = daylight time in effect
    -(bias as i64)
}

#[cfg(not(windows))]
fn local_utc_offset_minutes() -> i64 {
    0
}

/// ~160 characters around the first case-insensitive match.
fn snippet(body: &str, q: &str) -> String {
    let lower = body.to_lowercase();
    let pos = lower.find(&q.to_lowercase()).unwrap_or(0);
    let chars: Vec<char> = body.chars().collect();
    let char_pos = lower[..pos.min(lower.len())].chars().count();
    let start = char_pos.saturating_sub(60);
    let end = (char_pos + 100).min(chars.len());
    let mut s: String = chars[start..end].iter().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    if start > 0 {
        s = format!("…{s}");
    }
    if end < chars.len() {
        s.push('…');
    }
    s
}

/// Title from the first user message: first line, whitespace collapsed, at most 48 characters.
pub fn title_from(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or(DEFAULT_TITLE);
    let line: String = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() > 48 {
        format!("{}…", line.chars().take(47).collect::<String>().trim_end())
    } else {
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_keeps_the_page_and_whats_already_here() {
        let from = Db::open_in_memory().unwrap();
        let data = serde_json::json!({"projects": [{"id": "p1", "name": "Game", "folder": "C:\\game", "created_at": 1}], "conversations": [
            {"conversation": {"id": "a", "title": "Build it", "project_id": "p1", "mode": "code"}, "messages": [{"role": "user", "content": "hi", "meta": {}}]},
            {"conversation": {"id": "b", "title": "Old export", "project_id": "p1"}, "messages": []},
            {"conversation": {"id": "c", "title": "Plain"}, "messages": []}]});
        assert_eq!(from.import_all(&data).unwrap(), (3, 1, 1));
        // out and into an app that already has a chat of its own
        let to = Db::open_in_memory().unwrap();
        let own = to.create_conversation(Some("Mine"), None).unwrap();
        to.import_all(&from.export_all().unwrap()).unwrap();
        let mode = |id: &str| to.get_conversation(id).unwrap().unwrap().mode;
        assert_eq!((mode("a"), mode("b"), mode("c")), ("code".into(), "code".into(), "chat".into()));
        assert_eq!(to.get_conversation(&own.id).unwrap().unwrap().title, "Mine");
        assert_eq!(to.import_all(&from.export_all().unwrap()).unwrap(), (0, 0, 0), "importing twice adds nothing");
    }

    #[test]
    fn branching() {
        let db = Db::open_in_memory().unwrap();
        let c = db.create_conversation_mode(Some("Site"), None, None, "code").unwrap();
        let old = if cfg!(windows) { "C:\\w\\site-1" } else { "/w/site-1" };
        let new = if cfg!(windows) { "C:\\w\\site-2" } else { "/w/site-2" };
        db.add_message(&c.id, "user", "hi", &json!({})).unwrap();
        let m = db.add_message(&c.id, "assistant", &format!("wrote {old}/a"), &json!({"checkpoint": "g1", "tools": [{"id": "1", "result": format!("Created {old}/a")}]})).unwrap();
        let later = db.add_message(&c.id, "user", "later", &json!({})).unwrap();
        let b = db.branch_conversation(&c, m.id).unwrap();
        assert_eq!((b.title.as_str(), b.mode.as_str()), ("Site (branch)", "code"));
        db.move_paths(&b.id, old, new).unwrap();
        let ms = db.messages(&b.id).unwrap();
        assert_eq!(ms.len(), 2);
        assert_eq!(ms[1].content, format!("wrote {new}/a"));
        assert_eq!(ms[1].meta["tools"][0]["result"], format!("Created {new}/a"));
        assert!(ms[1].meta["checkpoint"].is_null());
        // the original is untouched, and a branch of a branch keeps a short title
        assert_eq!(db.messages(&c.id).unwrap().len(), 3);
        assert!(db.messages(&c.id).unwrap()[1].content.contains(old));
        assert_eq!(db.branch_conversation(&b, ms[1].id).unwrap().title, "Site (branch)");
        assert!(db.branch_conversation(&b, later.id).is_err(), "a message of another chat");
    }

    #[test]
    fn conversation_lifecycle() {
        let db = Db::open_in_memory().unwrap();
        let c = db.create_conversation(None, None).unwrap();
        assert_eq!(c.title, DEFAULT_TITLE);
        db.add_message(&c.id, "user", "hi", &json!({})).unwrap();
        db.add_message(&c.id, "assistant", "hello", &json!({"reason": "eos"})).unwrap();
        let msgs = db.messages(&c.id).unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[1].meta["reason"], "eos");

        db.rename_conversation(&c.id, "  Greetings ").unwrap();
        assert_eq!(db.get_conversation(&c.id).unwrap().unwrap().title, "Greetings");
        assert!(db.rename_conversation(&c.id, "   ").is_err());

        assert!(db.delete_trailing_assistant(&c.id).unwrap());
        assert!(!db.delete_trailing_assistant(&c.id).unwrap());
        assert_eq!(db.messages(&c.id).unwrap().len(), 1);

        db.delete_conversation(&c.id).unwrap();
        assert!(db.get_conversation(&c.id).unwrap().is_none());
        assert!(db.messages(&c.id).unwrap().is_empty());
    }

    #[test]
    fn pin_archive_and_lists() {
        let db = Db::open_in_memory().unwrap();
        let a = db.create_conversation(Some("a"), None).unwrap();
        let b = db.create_conversation(Some("b"), None).unwrap();
        db.set_pinned(&a.id, true).unwrap();
        assert!(db.get_conversation(&a.id).unwrap().unwrap().pinned);
        db.set_archived(&a.id, true).unwrap();
        let a2 = db.get_conversation(&a.id).unwrap().unwrap();
        assert!(a2.archived && !a2.pinned, "archiving unpins");
        assert_eq!(db.list_conversations(false).unwrap().len(), 1);
        assert_eq!(db.list_conversations(true).unwrap()[0].id, a.id);
        assert_eq!(db.archive_all().unwrap(), 1);
        assert!(db.list_conversations(false).unwrap().is_empty());
        let _ = b;
    }

    #[test]
    fn list_orders_by_recent_activity() {
        let db = Db::open_in_memory().unwrap();
        let a = db.create_conversation(Some("a"), None).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        let b = db.create_conversation(Some("b"), None).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        db.add_message(&a.id, "user", "bump", &json!({})).unwrap();
        let ids: Vec<_> = db.list_conversations(false).unwrap().into_iter().map(|c| c.id).collect();
        assert_eq!(ids, vec![a.id, b.id]);
    }

    #[test]
    fn projects_and_membership() {
        let db = Db::open_in_memory().unwrap();
        let p = db.create_project(" Robot ", "Answer in Rust.", "").unwrap();
        assert_eq!(p.name, "Robot");
        assert!(db.create_project("  ", "", "").is_err());
        let c = db.create_conversation(None, Some(&p.id)).unwrap();
        assert_eq!(c.project_id.as_deref(), Some(p.id.as_str()));
        assert_eq!(db.list_projects().unwrap()[0].chat_count, 1);
        let p2 = db.update_project(&p.id, "Robot arm", "Answer in C++.", "C:\\x").unwrap();
        assert_eq!(p2.instructions, "Answer in C++.");
        db.set_project(&c.id, None).unwrap();
        assert!(db.set_project(&c.id, Some("nope")).is_err());
        db.set_project(&c.id, Some(&p.id)).unwrap();
        db.delete_project(&p.id).unwrap();
        let c2 = db.get_conversation(&c.id).unwrap().unwrap();
        assert_eq!(c2.project_id, None, "chat survives, leaves the project");
    }

    #[test]
    fn edit_feedback_search_stats_export() {
        let db = Db::open_in_memory().unwrap();
        let c = db.create_conversation(Some("Sorting"), None).unwrap();
        let u = db.add_message(&c.id, "user", "how to sort a Vec in Rust", &json!({"attachments": [{"name": "main.rs", "text": "fn main(){}"}]})).unwrap();
        let a = db.add_message(&c.id, "assistant", "Use `v.sort()` for Ord types.", &json!({"tokens": 12, "tok_s": 10.0})).unwrap();
        db.set_feedback(a.id, 1).unwrap();
        assert!(db.set_feedback(a.id, 5).is_err());
        assert_eq!(db.messages(&c.id).unwrap()[1].feedback, 1);

        let hits = db.search("V.SORT").unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].snippet.contains("v.sort()"));
        assert_eq!(db.search("Sorting").unwrap().len(), 1, "title match");
        assert!(db.search("100%").unwrap().is_empty(), "LIKE wildcards are escaped");

        let s = db.usage_stats().unwrap();
        assert_eq!(s["tokens_generated"], 12.0);
        assert_eq!(s["thumbs_up"], 1.0);

        let (_, md) = db.export_markdown(&c.id).unwrap();
        assert!(md.contains("# Sorting") && md.contains("*Attached: main.rs*") && md.contains("v.sort()"));
        assert_eq!(db.export_all().unwrap()["conversations"].as_array().unwrap().len(), 1);

        assert!(db.edit_user_message(a.id, "x").is_err(), "assistant messages can't be edited");
        db.edit_user_message(u.id, "how to sort descending").unwrap();
        let msgs = db.messages(&c.id).unwrap();
        assert_eq!(msgs.len(), 1, "messages after the edited one are removed");
        assert_eq!(msgs[0].content, "how to sort descending");
    }

    #[test]
    fn assistants_and_import() {
        let db = Db::open_in_memory().unwrap();
        let mut a = Assistant { id: String::new(), name: "Rustacean".into(), emoji: "🦀🦀🦀🦀🦀".into(), description: "d".into(),
            instructions: "Answer in Rust.".into(), starters: vec!["  ".into(), "Explain lifetimes".into()], created_at: 0 };
        let saved = db.save_assistant(&a).unwrap();
        assert_eq!(saved.starters, vec!["Explain lifetimes"]);
        assert_eq!(saved.emoji.chars().count(), 4);
        a.id = saved.id.clone();
        a.name = "Ferris".into();
        assert_eq!(db.save_assistant(&a).unwrap().name, "Ferris");
        a.instructions = " ".into();
        assert!(db.save_assistant(&a).is_err());
        let c = db.create_conversation_with(None, None, Some(&saved.id)).unwrap();
        assert_eq!(c.assistant_id.as_deref(), Some(saved.id.as_str()));
        db.add_message(&c.id, "user", "hi", &json!({})).unwrap();
        db.add_message(&c.id, "assistant", "yo", &json!({"tokens": 5})).unwrap();
        assert_eq!(db.usage_stats().unwrap()["tokens_today"], 5.0);

        let export = db.export_all().unwrap();
        let other = Db::open_in_memory().unwrap();
        assert_eq!(other.import_all(&export).unwrap(), (1, 2, 0));
        assert_eq!(other.import_all(&export).unwrap(), (0, 0, 0), "importing twice adds nothing");
        assert_eq!(other.messages(&c.id).unwrap()[1].content, "yo");

        db.delete_assistant(&saved.id).unwrap();
        assert_eq!(db.get_conversation(&c.id).unwrap().unwrap().assistant_id, None);
    }

    #[test]
    fn day_start_is_before_now() {
        let s = start_of_day_ms(0);
        assert!(s <= now_ms() && now_ms() - s < 86_400_000);
        assert_eq!(start_of_day_ms(1), s - 86_400_000);
    }

    #[test]
    fn migrates_old_database() {
        let dir = std::env::temp_dir().join(format!("aicoder-mig-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("chats.db");
        {
            // schema of the first app version
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE conversations (id TEXT PRIMARY KEY, title TEXT NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
                 CREATE TABLE messages (id INTEGER PRIMARY KEY AUTOINCREMENT, conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
                   role TEXT NOT NULL, content TEXT NOT NULL, created_at INTEGER NOT NULL, meta TEXT NOT NULL DEFAULT '{}');
                 INSERT INTO conversations VALUES ('c1', 'Old chat', 1, 2);
                 INSERT INTO messages (conversation_id, role, content, created_at) VALUES ('c1', 'user', 'kept', 3);",
            )
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        let c = db.get_conversation("c1").unwrap().unwrap();
        assert_eq!((c.title.as_str(), c.pinned, c.archived), ("Old chat", false, false));
        assert_eq!(db.messages("c1").unwrap()[0].content, "kept");
        drop(db);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn titles_and_snippets() {
        assert_eq!(title_from("\n  Write a   Rust fn\nmore"), "Write a Rust fn");
        assert_eq!(title_from("   "), DEFAULT_TITLE);
        assert_eq!(title_from(&"x".repeat(100)).chars().count(), 48);
        let s = snippet(&format!("{} needle {}", "a ".repeat(100), "b ".repeat(100)), "NEEDLE");
        assert!(s.starts_with('…') && s.ends_with('…') && s.contains("needle"));
    }
}
