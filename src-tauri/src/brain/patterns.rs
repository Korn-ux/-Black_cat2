//! Detects repeated multi-step tool workflows in `memory.db` and surfaces a
//! one-click "Create Skill" suggestion once a pattern repeats >= 3 times.

use super::memory::Memory;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

/// Minimum collapsed tool steps to count as a reusable workflow.
pub const MIN_STEPS: usize = 2;
/// Times a workflow must repeat before suggesting a Skill.
pub const SUGGEST_THRESHOLD: i64 = 3;

/// Meta tools excluded from workflow pattern signatures.
const IGNORED_TOOLS: &[&str] = &["remember", "forget", "suggest_high_mode", "install_skill", "read_skill"];

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct SkillSuggestion {
    pub signature: String,
    pub sample_prompt: String,
    pub steps_summary: String,
    pub count: i64,
}

/// Collapse consecutive duplicate tool names, drop meta tools, and join with
/// `→`. Returns `None` if fewer than `MIN_STEPS` steps remain.
pub fn normalize_signature(tool_names: &[String]) -> Option<String> {
    let mut seq: Vec<&str> = Vec::new();
    for raw in tool_names {
        let name = raw.trim();
        if name.is_empty() || IGNORED_TOOLS.contains(&name) {
            continue;
        }
        if seq.last().copied() != Some(name) {
            seq.push(name);
        }
    }
    if seq.len() < MIN_STEPS {
        return None;
    }
    Some(seq.join(" → "))
}

pub(super) fn migrate(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS workflow_patterns (
             signature TEXT PRIMARY KEY,
             sample_prompt TEXT NOT NULL,
             steps_summary TEXT NOT NULL,
             count INTEGER NOT NULL DEFAULT 1,
             dismissed INTEGER NOT NULL DEFAULT 0,
             updated_at INTEGER NOT NULL
         );",
    )
}

impl Memory {
    /// Record one completed multi-step workflow. Returns `Some(suggestion)` if
    /// it has reached `SUGGEST_THRESHOLD` and has not been dismissed.
    pub fn record_workflow_pattern(
        &self,
        tool_names: &[String],
        sample_prompt: &str,
        steps_summary: &str,
    ) -> rusqlite::Result<Option<SkillSuggestion>> {
        let Some(sig) = normalize_signature(tool_names) else {
            return Ok(None);
        };
        let now = super::usage::now_secs() as i64;
        let prompt_short: String = sample_prompt.trim().chars().take(160).collect();
        let steps_short: String = steps_summary.trim().chars().take(300).collect();
        self.db.execute(
            "INSERT INTO workflow_patterns (signature, sample_prompt, steps_summary, count, dismissed, updated_at)
             VALUES (?1, ?2, ?3, 1, 0, ?4)
             ON CONFLICT(signature) DO UPDATE SET
               sample_prompt = excluded.sample_prompt,
               steps_summary = excluded.steps_summary,
               count = workflow_patterns.count + 1,
               updated_at = excluded.updated_at",
            params![sig, prompt_short, steps_short, now],
        )?;
        self.db
            .query_row(
                "SELECT signature, sample_prompt, steps_summary, count
                 FROM workflow_patterns
                 WHERE signature = ?1 AND count >= ?2 AND dismissed = 0",
                params![sig, SUGGEST_THRESHOLD],
                |r| {
                    Ok(SkillSuggestion {
                        signature: r.get(0)?,
                        sample_prompt: r.get(1)?,
                        steps_summary: r.get(2)?,
                        count: r.get(3)?,
                    })
                },
            )
            .optional()
    }

    pub fn list_skill_suggestions(&self) -> rusqlite::Result<Vec<SkillSuggestion>> {
        let mut stmt = self.db.prepare(
            "SELECT signature, sample_prompt, steps_summary, count
             FROM workflow_patterns
             WHERE count >= ?1 AND dismissed = 0
             ORDER BY count DESC, updated_at DESC
             LIMIT 3",
        )?;
        let rows = stmt.query_map([SUGGEST_THRESHOLD], |r| {
            Ok(SkillSuggestion {
                signature: r.get(0)?,
                sample_prompt: r.get(1)?,
                steps_summary: r.get(2)?,
                count: r.get(3)?,
            })
        })?;
        rows.collect()
    }

    pub fn dismiss_skill_suggestion(&self, signature: &str) -> rusqlite::Result<()> {
        self.db.execute(
            "UPDATE workflow_patterns SET dismissed = 1 WHERE signature = ?1",
            [signature],
        )?;
        Ok(())
    }
}

pub fn emit_suggestions(app: &AppHandle, mem: &Memory) {
    if let Ok(list) = mem.list_skill_suggestions() {
        let _ = app.emit("skill-suggestions-changed", list);
    }
}

#[tauri::command]
pub fn skill_suggestions_list(state: State<'_, super::commands::BrainState>) -> Result<Vec<SkillSuggestion>, String> {
    state.mem().list_skill_suggestions().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn skill_suggestion_dismiss(
    app: AppHandle,
    state: State<'_, super::commands::BrainState>,
    signature: String,
) -> Result<Vec<SkillSuggestion>, String> {
    let mem = state.mem();
    mem.dismiss_skill_suggestion(&signature).map_err(|e| e.to_string())?;
    let list = mem.list_skill_suggestions().map_err(|e| e.to_string())?;
    let _ = app.emit("skill-suggestions-changed", &list);
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn normalizes_signatures_and_skips_short_or_meta_sequences() {
        assert_eq!(normalize_signature(&s(&["get_news"])), None);
        assert_eq!(normalize_signature(&s(&["screenshot", "screenshot"])), None);
        assert_eq!(normalize_signature(&s(&["remember", "get_news"])), None);
        assert_eq!(
            normalize_signature(&s(&["get_news", "fetch_url", "fetch_url", "save_note"])).as_deref(),
            Some("get_news → fetch_url → save_note")
        );
    }

    #[test]
    fn suggests_skill_after_threshold_and_respects_dismiss() {
        let mem = Memory::in_memory(std::path::Path::new("."));
        let tools = s(&["get_news", "save_note"]);
        assert!(mem.record_workflow_pattern(&tools, "ສະຫຼຸບຂ່າວເຊົ້າ", "get_news → save_note").unwrap().is_none());
        assert!(mem.record_workflow_pattern(&tools, "ສະຫຼຸບຂ່າວເຊົ້າ", "get_news → save_note").unwrap().is_none());
        let third = mem.record_workflow_pattern(&tools, "ສະຫຼຸບຂ່າວເຊົ້າ", "get_news → save_note").unwrap();
        assert_eq!(third.as_ref().map(|x| x.count), Some(3));
        assert_eq!(mem.list_skill_suggestions().unwrap().len(), 1);

        mem.dismiss_skill_suggestion("get_news → save_note").unwrap();
        assert!(mem.list_skill_suggestions().unwrap().is_empty());
        assert!(mem.record_workflow_pattern(&tools, "ສະຫຼຸບຂ່າວເຊົ້າ", "get_news → save_note").unwrap().is_none());
    }
}
