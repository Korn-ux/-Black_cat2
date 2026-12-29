//! Self-evolving team memory (native SQLite, zero Docker):
//! - `eval_runs`: pass/fail & fix-round telemetry per role (for Weekly Audit)
//! - `episodic_memory`: short record of past jobs and what went wrong/right
//! - `playbooks`: Do/Don't lessons distilled from `agent-devil` reviews,
//!   retrieved via SQLite FTS5 before each new job so specialists don't repeat mistakes.

use super::memory::Memory;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use tauri::State;

use super::commands::BrainState;

const MAX_PLAYBOOKS_PER_JOB: usize = 5;
const MAX_LESSONS_PER_RUN: usize = 3;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Playbook {
    pub id: i64,
    pub agent_id: String,
    pub kind: String, // "do" | "dont"
    pub rule: String,
    pub source_title: String,
    pub hits: i64,
    pub enabled: bool,
    pub updated_at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RoleStat {
    pub agent_id: String,
    pub total_runs: i64,
    pub passed_runs: i64,
    pub success_rate: f64,
    pub avg_fixes: f64,
    pub last_run_ts: i64,
    pub needs_attention: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct EvalRun {
    pub id: i64,
    pub ts: i64,
    pub agent_id: String,
    pub title: String,
    pub passed: bool,
    pub fixes: i64,
    pub problems_found: Vec<String>,
    pub problems_left: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Episode {
    pub id: i64,
    pub ts: i64,
    pub agent_id: String,
    pub title: String,
    pub outcome: String,
    pub lessons: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct AuditView {
    pub stats: Vec<RoleStat>,
    pub playbooks: Vec<Playbook>,
    pub recent_evals: Vec<EvalRun>,
    pub episodes: Vec<Episode>,
}

pub(super) fn migrate(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS eval_runs (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             ts INTEGER NOT NULL,
             agent_id TEXT NOT NULL,
             title TEXT NOT NULL,
             passed INTEGER NOT NULL,
             fixes INTEGER NOT NULL DEFAULT 0,
             problems_found TEXT NOT NULL DEFAULT '[]',
             problems_left TEXT NOT NULL DEFAULT '[]'
         );
         CREATE INDEX IF NOT EXISTS idx_eval_runs_agent ON eval_runs(agent_id, ts DESC);

         CREATE TABLE IF NOT EXISTS episodic_memory (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             ts INTEGER NOT NULL,
             agent_id TEXT NOT NULL,
             title TEXT NOT NULL,
             brief_summary TEXT NOT NULL,
             outcome TEXT NOT NULL,
             lessons TEXT NOT NULL DEFAULT ''
         );
         CREATE INDEX IF NOT EXISTS idx_episodic_agent ON episodic_memory(agent_id, ts DESC);

         CREATE TABLE IF NOT EXISTS playbooks (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             agent_id TEXT NOT NULL,
             kind TEXT NOT NULL DEFAULT 'dont',
             rule TEXT NOT NULL,
             source_title TEXT NOT NULL DEFAULT '',
             hits INTEGER NOT NULL DEFAULT 0,
             enabled INTEGER NOT NULL DEFAULT 1,
             created_at INTEGER NOT NULL,
             updated_at INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_playbooks_agent ON playbooks(agent_id, enabled, updated_at DESC);

         CREATE VIRTUAL TABLE IF NOT EXISTS playbooks_fts USING fts5(
             rule, agent_id, source_title,
             content='playbooks', content_rowid='id'
         );
         CREATE TRIGGER IF NOT EXISTS playbooks_ai AFTER INSERT ON playbooks BEGIN
             INSERT INTO playbooks_fts(rowid, rule, agent_id, source_title)
             VALUES (new.id, new.rule, new.agent_id, new.source_title);
         END;
         CREATE TRIGGER IF NOT EXISTS playbooks_ad AFTER DELETE ON playbooks BEGIN
             INSERT INTO playbooks_fts(playbooks_fts, rowid, rule, agent_id, source_title)
             VALUES ('delete', old.id, old.rule, old.agent_id, old.source_title);
         END;
         CREATE TRIGGER IF NOT EXISTS playbooks_au AFTER UPDATE ON playbooks BEGIN
             INSERT INTO playbooks_fts(playbooks_fts, rowid, rule, agent_id, source_title)
             VALUES ('delete', old.id, old.rule, old.agent_id, old.source_title);
             INSERT INTO playbooks_fts(rowid, rule, agent_id, source_title)
             VALUES (new.id, new.rule, new.agent_id, new.source_title);
         END;",
    )
}

fn clean_rule(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(220).collect()
}

/// Build a safe FTS5 MATCH query from arbitrary user text (words >= 2 chars, OR-joined).
fn fts_query(text: &str) -> Option<String> {
    let mut terms: Vec<String> = Vec::new();
    for tok in text.split(|c: char| !c.is_alphanumeric() && c != '_') {
        let t = tok.trim();
        if t.chars().count() < 2 {
            continue;
        }
        let escaped = t.replace('"', "");
        if !escaped.is_empty() && !terms.iter().any(|x| x.eq_ignore_ascii_case(&escaped)) {
            terms.push(format!("\"{escaped}\""));
            if terms.len() >= 10 {
                break;
            }
        }
    }
    if terms.is_empty() { None } else { Some(terms.join(" OR ")) }
}

/// Format retrieved playbooks as a concise data block appended to a specialist's brief.
pub fn format_playbooks(playbooks: &[Playbook]) -> String {
    if playbooks.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "\n\n<team_playbooks>\n\
         Lessons learned from past quality reviews for this role (apply these to avoid repeating mistakes):\n",
    );
    for p in playbooks {
        let tag = if p.kind == "do" { "DO" } else { "AVOID" };
        out.push_str(&format!("- [{tag}] {}\n", p.rule));
    }
    out.push_str("</team_playbooks>");
    out
}

impl Memory {
    /// Record one completed team job into `eval_runs` and `episodic_memory`,
    /// and (zero-waste Reflexion) distill any caught problems into `playbooks`.
    #[allow(clippy::too_many_arguments)]
    pub fn record_job_evolution(
        &self,
        agent_id: &str,
        title: &str,
        brief: &str,
        passed: bool,
        fixes: usize,
        problems_found: &[String],
        problems_left: &[String],
    ) -> rusqlite::Result<usize> {
        let now = super::usage::now_secs() as i64;
        let found_json = serde_json::to_string(problems_found).unwrap_or_else(|_| "[]".into());
        let left_json = serde_json::to_string(problems_left).unwrap_or_else(|_| "[]".into());
        self.db.execute(
            "INSERT INTO eval_runs (ts, agent_id, title, passed, fixes, problems_found, problems_left)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![now, agent_id, title, if passed { 1 } else { 0 }, fixes as i64, found_json, left_json],
        )?;

        let outcome = if passed && fixes == 0 {
            "passed"
        } else if passed {
            "fixed"
        } else if problems_left.is_empty() {
            "failed"
        } else {
            "partial"
        };
        let brief_short: String = brief.trim().chars().take(200).collect();
        let lessons = if problems_found.is_empty() {
            String::new()
        } else {
            problems_found.iter().take(4).cloned().collect::<Vec<_>>().join("; ")
        };
        self.db.execute(
            "INSERT INTO episodic_memory (ts, agent_id, title, brief_summary, outcome, lessons)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![now, agent_id, title, brief_short, outcome, lessons],
        )?;

        // Zero-waste Reflexion: distill unique lessons only when devil/verify caught problems.
        let mut added = 0usize;
        for raw in problems_found.iter().take(MAX_LESSONS_PER_RUN) {
            let rule = clean_rule(raw);
            if rule.chars().count() < 8 {
                continue;
            }
            if self.upsert_playbook(agent_id, "dont", &rule, title)? {
                added += 1;
            }
        }
        // Keep history tidy: retain newest 500 eval runs & 300 episodes.
        let _ = self.db.execute(
            "DELETE FROM eval_runs WHERE id NOT IN (SELECT id FROM eval_runs ORDER BY id DESC LIMIT 500)",
            [],
        );
        let _ = self.db.execute(
            "DELETE FROM episodic_memory WHERE id NOT IN (SELECT id FROM episodic_memory ORDER BY id DESC LIMIT 300)",
            [],
        );
        Ok(added)
    }

    /// Insert a playbook rule if an identical one (case-insensitive) doesn't exist for this role.
    pub fn upsert_playbook(&self, agent_id: &str, kind: &str, rule: &str, source_title: &str) -> rusqlite::Result<bool> {
        let rule = clean_rule(rule);
        if rule.is_empty() {
            return Ok(false);
        }
        let kind = if kind == "do" { "do" } else { "dont" };
        let now = super::usage::now_secs() as i64;
        let exists: Option<i64> = self
            .db
            .query_row(
                "SELECT id FROM playbooks WHERE agent_id = ?1 AND lower(rule) = lower(?2) LIMIT 1",
                params![agent_id, rule],
                |r| r.get(0),
            )
            .ok();
        if let Some(id) = exists {
            self.db.execute("UPDATE playbooks SET updated_at = ?1, enabled = 1 WHERE id = ?2", params![now, id])?;
            return Ok(false);
        }
        self.db.execute(
            "INSERT INTO playbooks (agent_id, kind, rule, source_title, hits, enabled, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 0, 1, ?5, ?5)",
            params![agent_id, kind, rule, source_title, now],
        )?;
        Ok(true)
    }

    /// Retrieve top enabled playbooks for `agent_id` (plus global `"*"`),
    /// prioritizing FTS5 relevance to `query` and falling back to most recent role playbooks.
    pub fn relevant_playbooks(&self, agent_id: &str, query: &str, limit: usize) -> rusqlite::Result<Vec<Playbook>> {
        let cap = limit.clamp(1, MAX_PLAYBOOKS_PER_JOB);
        let mut out: Vec<Playbook> = Vec::new();
        if let Some(q) = fts_query(query) {
            if let Ok(mut st) = self.db.prepare(
                "SELECT p.id, p.agent_id, p.kind, p.rule, p.source_title, p.hits, p.enabled, p.updated_at
                 FROM playbooks p
                 JOIN playbooks_fts f ON p.id = f.rowid
                 WHERE p.enabled = 1 AND (p.agent_id = ?1 OR p.agent_id = '*') AND playbooks_fts MATCH ?2
                 ORDER BY bm25(playbooks_fts), p.updated_at DESC
                 LIMIT ?3",
            ) {
                if let Ok(rows) = st.query_map(params![agent_id, q, cap as i64], row_to_playbook) {
                    for p in rows.flatten() {
                        out.push(p);
                    }
                }
            }
        }
        if out.len() < cap {
            let mut st = self.db.prepare(
                "SELECT id, agent_id, kind, rule, source_title, hits, enabled, updated_at
                 FROM playbooks
                 WHERE enabled = 1 AND (agent_id = ?1 OR agent_id = '*')
                 ORDER BY CASE WHEN agent_id = ?1 THEN 0 ELSE 1 END, updated_at DESC
                 LIMIT ?2",
            )?;
            let rows = st.query_map(params![agent_id, cap as i64], row_to_playbook)?;
            for p in rows.flatten() {
                if !out.iter().any(|x| x.id == p.id) {
                    out.push(p);
                    if out.len() >= cap {
                        break;
                    }
                }
            }
        }
        for p in &out {
            let _ = self.db.execute("UPDATE playbooks SET hits = hits + 1 WHERE id = ?1", [p.id]);
        }
        Ok(out)
    }

    pub fn role_stats(&self) -> rusqlite::Result<Vec<RoleStat>> {
        let mut st = self.db.prepare(
            "SELECT agent_id,
                    COUNT(*) AS total_runs,
                    SUM(passed) AS passed_runs,
                    AVG(fixes) AS avg_fixes,
                    MAX(ts) AS last_run_ts
             FROM eval_runs
             GROUP BY agent_id
             ORDER BY total_runs DESC, agent_id ASC",
        )?;
        let rows = st.query_map([], |r| {
            let total: i64 = r.get(1)?;
            let passed: i64 = r.get(2)?;
            let rate = if total > 0 { (passed as f64) * 100.0 / (total as f64) } else { 0.0 };
            Ok(RoleStat {
                agent_id: r.get(0)?,
                total_runs: total,
                passed_runs: passed,
                success_rate: (rate * 10.0).round() / 10.0,
                avg_fixes: ((r.get::<_, f64>(3).unwrap_or(0.0)) * 100.0).round() / 100.0,
                last_run_ts: r.get(4)?,
                needs_attention: total >= 2 && rate < 80.0,
            })
        })?;
        Ok(rows.flatten().collect())
    }

    pub fn list_playbooks(&self, limit: usize) -> rusqlite::Result<Vec<Playbook>> {
        let mut st = self.db.prepare(
            "SELECT id, agent_id, kind, rule, source_title, hits, enabled, updated_at
             FROM playbooks
             ORDER BY enabled DESC, updated_at DESC
             LIMIT ?1",
        )?;
        let rows = st.query_map([limit as i64], row_to_playbook)?;
        Ok(rows.flatten().collect())
    }

    pub fn recent_evals(&self, limit: usize) -> rusqlite::Result<Vec<EvalRun>> {
        let mut st = self.db.prepare(
            "SELECT id, ts, agent_id, title, passed, fixes, problems_found, problems_left
             FROM eval_runs
             ORDER BY id DESC
             LIMIT ?1",
        )?;
        let rows = st.query_map([limit as i64], |r| {
            let found: String = r.get(6)?;
            let left: String = r.get(7)?;
            Ok(EvalRun {
                id: r.get(0)?,
                ts: r.get(1)?,
                agent_id: r.get(2)?,
                title: r.get(3)?,
                passed: r.get::<_, i64>(4)? != 0,
                fixes: r.get(5)?,
                problems_found: serde_json::from_str(&found).unwrap_or_default(),
                problems_left: serde_json::from_str(&left).unwrap_or_default(),
            })
        })?;
        Ok(rows.flatten().collect())
    }

    pub fn recent_episodes(&self, limit: usize) -> rusqlite::Result<Vec<Episode>> {
        let mut st = self.db.prepare(
            "SELECT id, ts, agent_id, title, outcome, lessons
             FROM episodic_memory
             ORDER BY id DESC
             LIMIT ?1",
        )?;
        let rows = st.query_map([limit as i64], |r| {
            Ok(Episode {
                id: r.get(0)?,
                ts: r.get(1)?,
                agent_id: r.get(2)?,
                title: r.get(3)?,
                outcome: r.get(4)?,
                lessons: r.get(5)?,
            })
        })?;
        Ok(rows.flatten().collect())
    }

    pub fn toggle_playbook(&self, id: i64, enabled: bool) -> rusqlite::Result<()> {
        let now = super::usage::now_secs() as i64;
        self.db.execute(
            "UPDATE playbooks SET enabled = ?1, updated_at = ?2 WHERE id = ?3",
            params![if enabled { 1 } else { 0 }, now, id],
        )?;
        Ok(())
    }

    pub fn delete_playbook(&self, id: i64) -> rusqlite::Result<()> {
        self.db.execute("DELETE FROM playbooks WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn audit_view(&self) -> rusqlite::Result<AuditView> {
        Ok(AuditView {
            stats: self.role_stats()?,
            playbooks: self.list_playbooks(100)?,
            recent_evals: self.recent_evals(30)?,
            episodes: self.recent_episodes(30)?,
        })
    }
}

fn row_to_playbook(r: &rusqlite::Row<'_>) -> rusqlite::Result<Playbook> {
    Ok(Playbook {
        id: r.get(0)?,
        agent_id: r.get(1)?,
        kind: r.get(2)?,
        rule: r.get(3)?,
        source_title: r.get(4)?,
        hits: r.get(5)?,
        enabled: r.get::<_, i64>(6)? != 0,
        updated_at: r.get(7)?,
    })
}

#[tauri::command]
pub fn evolution_audit(state: State<'_, BrainState>) -> Result<AuditView, String> {
    state.mem().audit_view().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn evolution_playbook_add(
    state: State<'_, BrainState>,
    agent_id: String,
    kind: String,
    rule: String,
) -> Result<AuditView, String> {
    let mem = state.mem();
    let aid = agent_id.trim();
    let aid = if aid.is_empty() { "*" } else { aid };
    if rule.trim().chars().count() < 4 {
        return Err("ກົດ Playbook ສັ້ນເກີນໄປ".into());
    }
    mem.upsert_playbook(aid, &kind, &rule, "Manual")
        .map_err(|e| e.to_string())?;
    mem.audit_view().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn evolution_playbook_toggle(state: State<'_, BrainState>, id: i64, enabled: bool) -> Result<AuditView, String> {
    let mem = state.mem();
    mem.toggle_playbook(id, enabled).map_err(|e| e.to_string())?;
    mem.audit_view().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn evolution_playbook_delete(state: State<'_, BrainState>, id: i64) -> Result<AuditView, String> {
    let mem = state.mem();
    mem.delete_playbook(id).map_err(|e| e.to_string())?;
    mem.audit_view().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflexion_distills_playbooks_and_tracks_role_stats() {
        let dir = std::env::temp_dir().join(format!("blackcat-evo-{}", std::process::id()));
        let mem = Memory::in_memory(&dir);

        // First run: passed on first try -> no playbook added
        let added = mem
            .record_job_evolution("dev", "API server", "build REST API", true, 0, &[], &[])
            .unwrap();
        assert_eq!(added, 0);

        // Second run: devil caught 2 problems, fixed in 1 round -> 2 playbooks distilled
        let caught = vec![
            "Missing error handling for invalid JSON payload".to_string(),
            "Forgot to include unit tests for edge cases".to_string(),
        ];
        let added = mem
            .record_job_evolution("dev", "JSON parser", "parse webhook JSON", true, 1, &caught, &[])
            .unwrap();
        assert_eq!(added, 2);

        // Duplicate lesson is not inserted twice
        let added_dup = mem
            .record_job_evolution("dev", "Another parser", "parse JSON", false, 2, &caught, &["Still broken".into()])
            .unwrap();
        assert_eq!(added_dup, 0);

        // FTS5 retrieval ranks JSON lesson first
        let pbs = mem.relevant_playbooks("dev", "build a JSON webhook parser", 5).unwrap();
        assert_eq!(pbs.len(), 2);
        assert!(pbs[0].rule.contains("JSON"));
        assert!(format_playbooks(&pbs).contains("<team_playbooks>"));

        // Stats: 2 passed out of 3 = 66.7% -> needs_attention = true
        let stats = mem.role_stats().unwrap();
        assert_eq!(stats.len(), 1);
        assert_eq!(stats[0].agent_id, "dev");
        assert_eq!(stats[0].total_runs, 3);
        assert_eq!(stats[0].passed_runs, 2);
        assert!(stats[0].needs_attention);
    }
}
