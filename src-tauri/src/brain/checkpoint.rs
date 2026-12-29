//! Crash- and disconnect-safe checkpoints for long-running turns (`chat_send`)
//! and background team jobs (`brain::agents`). Stored in `memory.db` so a user
//! can resume from the last completed round/stage after a timeout or restart.

use super::memory::Memory;
use super::{Msg, Role, ToolCall, ToolResult};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter, State};

/// Shown in the UI's resume banner.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct CheckpointSummary {
    pub id: String,
    /// "chat" or "job"
    pub kind: String,
    pub title: String,
    pub chat_id: i64,
    pub error: String,
    pub updated_at: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct SavedToolCall {
    pub id: String,
    pub name: String,
    pub input: Option<Value>,
    #[serde(default)]
    pub raw_input: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct SavedToolResult {
    pub call_id: String,
    pub text: String,
    pub is_error: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct SavedMsg {
    pub role: Role,
    pub content: String,
    #[serde(default)]
    pub calls: Vec<SavedToolCall>,
    #[serde(default)]
    pub results: Vec<SavedToolResult>,
    #[serde(default)]
    pub raw: Option<Value>,
}

impl SavedMsg {
    pub fn from_msg(m: &Msg) -> Self {
        Self {
            role: m.role,
            content: m.content.clone(),
            calls: m
                .calls
                .iter()
                .map(|c| match &c.input {
                    Ok(v) => SavedToolCall { id: c.id.clone(), name: c.name.clone(), input: Some(v.clone()), raw_input: None },
                    Err(raw) => SavedToolCall { id: c.id.clone(), name: c.name.clone(), input: None, raw_input: Some(raw.clone()) },
                })
                .collect(),
            results: m
                .results
                .iter()
                .map(|r| SavedToolResult {
                    call_id: r.call_id.clone(),
                    text: if r.image.is_some() && !r.text.contains("[screenshot omitted in checkpoint]") {
                        if r.text.is_empty() {
                            "[screenshot omitted in checkpoint]".into()
                        } else {
                            format!("{}\n[screenshot omitted in checkpoint]", r.text)
                        }
                    } else {
                        r.text.clone()
                    },
                    is_error: r.is_error,
                })
                .collect(),
            raw: m.raw.clone(),
        }
    }

    pub fn into_msg(self) -> Msg {
        Msg {
            role: self.role,
            content: self.content,
            calls: self
                .calls
                .into_iter()
                .map(|c| ToolCall {
                    id: c.id,
                    name: c.name,
                    input: match c.input {
                        Some(v) => Ok(v),
                        None => Err(c.raw_input.unwrap_or_default()),
                    },
                })
                .collect(),
            results: self
                .results
                .into_iter()
                .map(|r| ToolResult {
                    call_id: r.call_id,
                    text: r.text,
                    image: None,
                    is_error: r.is_error,
                })
                .collect(),
            raw: self.raw,
            images: Vec::new(),
        }
    }
}

/// Snapshot of an in-progress multi-round `chat_send` turn.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ChatCheckpoint {
    pub chat: i64,
    pub text: String,
    pub messages: Vec<SavedMsg>,
    pub texts: Vec<String>,
    pub actions: Vec<String>,
    pub rounds: usize,
    pub step: usize,
    pub suggest_high: Option<String>,
}

/// Snapshot of an in-progress background team job.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct JobCheckpoint {
    pub agent: String,
    pub title: String,
    pub brief: String,
    pub section: String,
    pub project: Option<String>,
    pub round: usize,
    pub draft: Option<String>,
    pub problems: Vec<String>,
    #[serde(default)]
    pub custom_label: Option<String>,
    #[serde(default)]
    pub custom_prompt: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub tools_mode: Option<String>,
}

pub fn chat_checkpoint_id(chat_id: i64) -> String {
    format!("chat:{chat_id}")
}

pub fn job_checkpoint_id(job_id: u64) -> String {
    format!("job:{job_id}")
}

pub(super) fn migrate(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS checkpoints (
             id TEXT PRIMARY KEY,
             kind TEXT NOT NULL,
             title TEXT NOT NULL,
             chat_id INTEGER NOT NULL DEFAULT 0,
             state_json TEXT NOT NULL,
             error TEXT NOT NULL DEFAULT '',
             updated_at INTEGER NOT NULL
         );",
    )
}

impl Memory {
    pub fn save_checkpoint(
        &self,
        id: &str,
        kind: &str,
        title: &str,
        chat_id: i64,
        state_json: &str,
        error: &str,
    ) -> rusqlite::Result<()> {
        let now = super::usage::now_secs() as i64;
        self.db.execute(
            "INSERT INTO checkpoints (id, kind, title, chat_id, state_json, error, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
               title = excluded.title,
               chat_id = excluded.chat_id,
               state_json = excluded.state_json,
               error = excluded.error,
               updated_at = excluded.updated_at",
            params![id, kind, title, chat_id, state_json, error, now],
        )?;
        Ok(())
    }

    pub fn delete_checkpoint(&self, id: &str) -> rusqlite::Result<()> {
        self.db.execute("DELETE FROM checkpoints WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn list_checkpoints(&self) -> rusqlite::Result<Vec<CheckpointSummary>> {
        let mut stmt = self.db.prepare(
            "SELECT id, kind, title, chat_id, error, updated_at
             FROM checkpoints
             ORDER BY updated_at DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(CheckpointSummary {
                id: r.get(0)?,
                kind: r.get(1)?,
                title: r.get(2)?,
                chat_id: r.get(3)?,
                error: r.get(4)?,
                updated_at: r.get(5)?,
            })
        })?;
        rows.collect()
    }

    pub fn load_checkpoint(&self, id: &str) -> rusqlite::Result<Option<(String, String)>> {
        self.db
            .query_row("SELECT kind, state_json FROM checkpoints WHERE id = ?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()
    }
}

pub fn emit_checkpoints(app: &AppHandle, mem: &Memory) {
    if let Ok(list) = mem.list_checkpoints() {
        let _ = app.emit("checkpoints-changed", list);
    }
}

#[tauri::command]
pub fn checkpoint_list(state: State<'_, super::commands::BrainState>) -> Result<Vec<CheckpointSummary>, String> {
    state.mem().list_checkpoints().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn checkpoint_dismiss(
    app: AppHandle,
    state: State<'_, super::commands::BrainState>,
    id: String,
) -> Result<Vec<CheckpointSummary>, String> {
    let mem = state.mem();
    mem.delete_checkpoint(&id).map_err(|e| e.to_string())?;
    let list = mem.list_checkpoints().map_err(|e| e.to_string())?;
    let _ = app.emit("checkpoints-changed", &list);
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_lists_loads_and_deletes_checkpoints() {
        let mem = Memory::in_memory(std::path::Path::new("."));
        let cp = JobCheckpoint {
            agent: "dev".into(),
            title: "Build dashboard".into(),
            brief: "Create a dashboard".into(),
            section: "documents".into(),
            project: None,
            round: 1,
            draft: Some("# Draft".into()),
            problems: vec!["fix chart".into()],
            custom_label: None,
            custom_prompt: None,
            provider: Some("codex-cli".into()),
            base_url: Some("local://codex-cli".into()),
            model: Some("gpt-5.4".into()),
            tools_mode: Some("balanced".into()),
        };
        let json = serde_json::to_string(&cp).unwrap();
        mem.save_checkpoint("job:1", "job", &cp.title, 0, &json, "timeout").unwrap();

        let list = mem.list_checkpoints().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "job:1");
        assert_eq!(list[0].kind, "job");
        assert_eq!(list[0].error, "timeout");

        let (kind, loaded_json) = mem.load_checkpoint("job:1").unwrap().unwrap();
        assert_eq!(kind, "job");
        let loaded: JobCheckpoint = serde_json::from_str(&loaded_json).unwrap();
        assert_eq!(loaded.round, 1);
        assert_eq!(loaded.draft.as_deref(), Some("# Draft"));

        mem.delete_checkpoint("job:1").unwrap();
        assert!(mem.list_checkpoints().unwrap().is_empty());
    }

    #[test]
    fn saved_msg_round_trips_calls_and_results_without_images() {
        let mut m = Msg::new(Role::Assistant, "checking");
        m.calls.push(ToolCall {
            id: "t1".into(),
            name: "read_file".into(),
            input: Ok(serde_json::json!({ "path": "a.txt" })),
        });
        let back = SavedMsg::from_msg(&m).into_msg();
        assert_eq!(back.role, Role::Assistant);
        assert_eq!(back.content, "checking");
        assert_eq!(back.calls.len(), 1);
        assert_eq!(back.calls[0].name, "read_file");
    }
}
