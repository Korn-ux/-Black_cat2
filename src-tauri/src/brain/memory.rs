//! The SQLite database (settings, usage; chats and their summaries are in
//! chats.rs) and memories.md (a plain file the user can read and edit).

use super::{Role, Settings};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::{Path, PathBuf};

/// How many recent messages are sent with each request.
pub const WINDOW: usize = 20;
/// Summarize once this many messages have slid out of the window unsummarized.
pub const SUMMARY_BATCH: usize = 10;

const MEMORIES_TEMPLATE: &str = "# Memories\n\n\
Things Black Cat should always remember about you. Edit freely: one fact per line.\n\
ສິ່ງທີ່ຢາກໃຫ້ Black Cat ຈື່ໄວ້ສະເໝີ. ແກ້ໄຂໄດ້ຕາມໃຈ, ໜຶ່ງແຖວຕໍ່ໜຶ່ງເລື່ອງ.\n\n\
- \n";

pub struct Memory {
    pub(super) db: Connection,
    memories_path: PathBuf,
    backup_dir: Option<PathBuf>,
}

pub(super) fn role_str(r: Role) -> &'static str {
    match r {
        Role::User => "user",
        Role::Assistant => "assistant",
    }
}

pub(super) fn parse_role(s: &str) -> Role {
    if s == "assistant" {
        Role::Assistant
    } else {
        Role::User
    }
}

/// A saved reply without the "(actions: …)" note that commands.rs appends.
pub(super) fn without_actions(saved: &str) -> String {
    match saved.rfind("(actions: ") {
        Some(i) if saved.trim_end().ends_with(')') => saved[..i].trim().to_string(),
        _ => saved.trim().to_string(),
    }
}

/// Tables shared by the real database and the test one.
const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS messages (
         id INTEGER PRIMARY KEY AUTOINCREMENT,
         role TEXT NOT NULL,
         content TEXT NOT NULL,
         created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
     );
     CREATE TABLE IF NOT EXISTS kv (key TEXT PRIMARY KEY, value TEXT NOT NULL);
     CREATE TABLE IF NOT EXISTS usage (
         ts INTEGER NOT NULL, provider TEXT NOT NULL, model TEXT NOT NULL,
         input INTEGER NOT NULL, output INTEGER NOT NULL,
         cache_read INTEGER NOT NULL, cache_write INTEGER NOT NULL
     );";

pub(super) fn get_kv(db: &Connection, key: &str) -> Option<String> {
    db.query_row("SELECT value FROM kv WHERE key = ?1", [key], |r| r.get(0)).optional().ok().flatten()
}

pub(super) fn set_kv(db: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO kv (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

impl Memory {
    pub fn open(dir: &Path) -> rusqlite::Result<Self> {
        let _ = std::fs::create_dir_all(dir);
        let db = Connection::open(dir.join("memory.db"))?;
        db.execute_batch("PRAGMA journal_mode = WAL;")?;
        db.execute_batch(SCHEMA)?;
        super::chats::migrate(&db)?;
        super::checkpoint::migrate(&db)?;
        super::patterns::migrate(&db)?;
        super::evolution::migrate(&db)?;
        Ok(Self { db, memories_path: dir.join("memories.md"), backup_dir: None })
    }

    /// Configure an external backup folder (e.g. `Documents\Black Cat\.backup`)
    /// so chat history and `memories.md` survive app reinstalls/uninstalls.
    pub fn set_backup_dir(&mut self, dir: PathBuf) {
        self.backup_dir = Some(dir);
        let _ = self.backup_now();
    }

    /// Snapshot `memory.db` (via SQLite `VACUUM INTO`) and `memories.md` into the
    /// external backup folder whenever the database has real chat/message data.
    pub fn backup_now(&self) -> Result<(), String> {
        let Some(ref bdir) = self.backup_dir else { return Ok(()) };
        self.backup_to(bdir)
    }

    pub fn backup_to(&self, backup_dir: &Path) -> Result<(), String> {
        let has_data: bool = self
            .db
            .query_row("SELECT (SELECT COUNT(*) FROM chats) + (SELECT COUNT(*) FROM messages)", [], |r| r.get::<_, i64>(0))
            .unwrap_or(0)
            > 0;
        std::fs::create_dir_all(backup_dir).map_err(|e| e.to_string())?;
        if has_data {
            let tmp = backup_dir.join("memory.db.tmp");
            let dst = backup_dir.join("memory.db");
            let _ = std::fs::remove_file(&tmp);
            self.db
                .execute("VACUUM INTO ?1", params![tmp.to_string_lossy().as_ref()])
                .map_err(|e| e.to_string())?;
            if dst.exists() {
                let _ = std::fs::remove_file(&dst);
            }
            std::fs::rename(&tmp, &dst).map_err(|e| e.to_string())?;
        }
        if let Ok(text) = std::fs::read_to_string(&self.memories_path) {
            if !facts(&text).is_empty() {
                let _ = std::fs::write(backup_dir.join("memories.md"), text);
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn in_memory(dir: &Path) -> Self {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(SCHEMA).unwrap();
        super::chats::migrate(&db).unwrap();
        super::checkpoint::migrate(&db).unwrap();
        super::patterns::migrate(&db).unwrap();
        super::evolution::migrate(&db).unwrap();
        Self { db, memories_path: dir.join("memories.md"), backup_dir: None }
    }

    /// Wrap a test database that was set up by hand.
    #[cfg(test)]
    pub fn from_db(db: Connection) -> Self {
        Self { db, memories_path: std::env::temp_dir().join("memories.md"), backup_dir: None }
    }

    pub(super) fn get_kv(&self, key: &str) -> Option<String> {
        get_kv(&self.db, key)
    }

    pub(super) fn set_kv(&self, key: &str, value: &str) -> rusqlite::Result<()> {
        set_kv(&self.db, key, value)
    }

    /// Brain settings from before they moved to the settings store (read once to migrate).
    pub fn settings(&self) -> Option<Settings> {
        self.get_kv("settings").and_then(|s| serde_json::from_str(&s).ok())
    }

    // ---------------------------------------------------------------- usage

    /// Record one request's tokens (and drop rows older than 120 days).
    pub fn add_usage(&self, provider: &str, model: &str, u: &super::usage::Usage) -> rusqlite::Result<()> {
        let now = super::usage::now_secs() as i64;
        self.db.execute(
            "INSERT INTO usage (ts, provider, model, input, output, cache_read, cache_write) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            rusqlite::params![now, provider, model, u.input as i64, u.output as i64, u.cache_read as i64, u.cache_write as i64],
        )?;
        let _ = self.backup_now();
        self.db.execute("DELETE FROM usage WHERE ts < ?1", [now - 120 * 86_400])?;
        Ok(())
    }

    /// Requests since `since` (unix seconds): (ts, provider, model, usage).
    pub fn usage_since(&self, since: i64) -> rusqlite::Result<Vec<(i64, String, String, super::usage::Usage)>> {
        let mut st = self.db.prepare(
            "SELECT ts, provider, model, input, output, cache_read, cache_write FROM usage WHERE ts >= ?1 ORDER BY ts",
        )?;
        let rows = st.query_map([since], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                super::usage::Usage {
                    input: r.get::<_, i64>(3)? as u64,
                    output: r.get::<_, i64>(4)? as u64,
                    cache_read: r.get::<_, i64>(5)? as u64,
                    cache_write: r.get::<_, i64>(6)? as u64,
                },
            ))
        })?;
        rows.collect()
    }

    // ---------------------------------------------------------------- memories.md

    pub fn memories_path(&self) -> &Path {
        &self.memories_path
    }

    /// The app's data folder (memories.md, personality.md live here).
    pub fn dir(&self) -> &Path {
        self.memories_path.parent().unwrap_or(Path::new("."))
    }

    /// Create memories.md from the template if it doesn't exist.
    pub fn ensure_memories_file(&self) -> std::io::Result<()> {
        if !self.memories_path.exists() {
            std::fs::write(&self.memories_path, MEMORIES_TEMPLATE)?;
        }
        Ok(())
    }

    /// The user's memories, or empty if the file is missing or still the bare template.
    pub fn memories(&self) -> String {
        let text = std::fs::read_to_string(&self.memories_path).unwrap_or_default();
        if text.trim() == MEMORIES_TEMPLATE.trim() {
            String::new()
        } else {
            text.trim().to_string()
        }
    }
}

/// Longest single memory line.
pub const FACT_MAX: usize = 300;

/// Add one fact to memories.md as a "- " line (the remember tool).
pub fn remember(path: &Path, fact: &str) -> Result<String, String> {
    let fact = fact.split_whitespace().collect::<Vec<_>>().join(" ");
    let fact = fact.trim_start_matches(['-', '*', ' ']).trim();
    if fact.is_empty() {
        return Err("nothing to remember".into());
    }
    if fact.chars().count() > FACT_MAX {
        return Err(format!("too long: keep a memory under {FACT_MAX} characters"));
    }
    let mut text = std::fs::read_to_string(path).unwrap_or_else(|_| MEMORIES_TEMPLATE.to_string());
    if text.lines().any(|l| l.trim_start_matches(['-', '*', ' ']).trim().eq_ignore_ascii_case(fact)) {
        return Ok(format!("already remembered: {fact}"));
    }
    // Drop the template's empty "- " placeholder line.
    let lines: Vec<&str> = text.lines().filter(|l| l.trim() != "-").collect();
    text = lines.join("\n");
    text = format!("{}\n- {fact}\n", text.trim_end());
    std::fs::write(path, text).map_err(|e| format!("could not save the memory: {e}"))?;
    Ok(format!("remembered: {fact}"))
}

/// The fact lines of memories.md ("- …" or "* …"), without the marker.
pub fn facts(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| l.starts_with('-') || l.starts_with('*'))
        .map(|l| l.trim_start_matches(['-', '*']).trim().to_string())
        .filter(|f| !f.is_empty())
        .collect()
}

/// Remove one fact, matched exactly (Settings → ຄວາມຈຳ).
pub fn remove_fact(path: &Path, fact: &str) -> Result<(), String> {
    let old = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut removed = false;
    let kept: Vec<&str> = old
        .lines()
        .filter(|l| {
            let t = l.trim();
            let is_it = !removed && (t.starts_with('-') || t.starts_with('*')) && t.trim_start_matches(['-', '*']).trim() == fact.trim();
            removed |= is_it;
            !is_it
        })
        .collect();
    if !removed {
        return Err("that memory is not there any more".into());
    }
    std::fs::write(path, format!("{}\n", kept.join("\n").trim_end())).map_err(|e| e.to_string())
}

/// Start memories.md over from the template; the old file goes to the
/// Recycle Bin so a wrong click can be undone.
pub fn erase(path: &Path) -> Result<(), String> {
    if path.exists() {
        trash::delete(path).map_err(|e| format!("could not move memories.md to the Recycle Bin: {e}"))?;
    }
    std::fs::write(path, MEMORIES_TEMPLATE).map_err(|e| e.to_string())
}

/// Remove the memory lines containing `text` (the forget tool).
pub fn forget(path: &Path, text: &str) -> Result<String, String> {
    let needle = text.trim().to_lowercase();
    if needle.chars().count() < 2 {
        return Err("say which memory to forget".into());
    }
    let old = std::fs::read_to_string(path).unwrap_or_default();
    let mut gone = Vec::new();
    let kept: Vec<&str> = old
        .lines()
        .filter(|l| {
            let is_fact = l.trim_start().starts_with('-') || l.trim_start().starts_with('*');
            let hit = is_fact && l.to_lowercase().contains(&needle);
            if hit {
                gone.push(l.trim().to_string());
            }
            !hit
        })
        .collect();
    if gone.is_empty() {
        return Err(format!("no memory mentions \"{}\"", text.trim()));
    }
    std::fs::write(path, format!("{}\n", kept.join("\n").trim_end())).map_err(|e| format!("could not update memories: {e}"))?;
    Ok(format!("forgot {} line(s): {}", gone.len(), gone.join(" | ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facts_list_and_exact_removal() {
        assert_eq!(facts(MEMORIES_TEMPLATE), Vec::<String>::new(), "the template has no facts");
        assert_eq!(facts("# M\n\n- likes cats\n* drives a Vios\nplain line\n-   \n"), ["likes cats", "drives a Vios"]);

        let d = std::env::temp_dir().join(format!("blackcat-facts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("memories.md");
        std::fs::write(&p, "# M\n- likes cats\n- likes cats a lot\n- drives a Vios\n").unwrap();
        remove_fact(&p, "likes cats").unwrap();
        assert_eq!(facts(&std::fs::read_to_string(&p).unwrap()), ["likes cats a lot", "drives a Vios"], "exact match only");
        assert!(remove_fact(&p, "likes cats").is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn remember_and_forget_lines() {
        let d = std::env::temp_dir().join(format!("blackcat-remember-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("memories.md");
        std::fs::write(&p, MEMORIES_TEMPLATE).unwrap();

        assert_eq!(remember(&p, "  - ຊື່ ສົມພອນ\n").unwrap(), "remembered: ຊື່ ສົມພອນ");
        remember(&p, "Drives a Toyota Vios 2012").unwrap();
        assert!(remember(&p, "drives a toyota vios 2012").unwrap().starts_with("already"));
        assert!(remember(&p, " ").is_err());
        assert!(remember(&p, &"x".repeat(FACT_MAX + 1)).is_err());
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.ends_with("\n- ຊື່ ສົມພອນ\n- Drives a Toyota Vios 2012\n"), "{text}");
        assert!(!text.lines().any(|l| l.trim() == "-"), "template placeholder removed");

        assert!(forget(&p, "vios").unwrap().contains("Toyota Vios"));
        assert!(forget(&p, "vios").is_err());
        assert!(forget(&p, "Memories").is_err(), "headings are not memories");
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("ສົມພອນ") && !text.contains("Vios"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn backs_up_and_restores_memory_db_automatically() {
        let root = std::env::temp_dir().join(format!("blackcat-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("appdata");
        let backup = root.join("backup");

        // Create a real DB with a message + memory fact and back it up.
        {
            let mut m = Memory::open(&data).unwrap();
            let cid = m.current_chat();
            m.db.execute("INSERT INTO messages (role, content, chat_id) VALUES ('user', 'ສະບາຍດີ', ?1)", params![cid]).unwrap();
            std::fs::write(data.join("memories.md"), "# Memories\n- ຊື່ ສົມພອນ\n").unwrap();
            m.set_backup_dir(backup.clone());
        }
        assert!(backup.join("memory.db").is_file());
        assert!(backup.join("memories.md").is_file());

        // Simulate NSIS uninstall wiping appdata completely.
        std::fs::remove_dir_all(&data).unwrap();
        restore_from_backup_if_empty(&data, &backup);
        let restored = Memory::open(&data).unwrap();
        let count: i64 = restored.db.query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0)).unwrap();
        assert_eq!(count, 1);
        assert!(std::fs::read_to_string(data.join("memories.md")).unwrap().contains("ສົມພອນ"));

        let _ = std::fs::remove_dir_all(&root);
    }
}

/// Before opening `memory.db` on startup: if `data_dir/memory.db` is missing or
/// completely empty (e.g. after a reinstall) and `backup_dir/memory.db` exists,
/// restore both `memory.db` and `memories.md` automatically.
pub fn restore_from_backup_if_empty(data_dir: &Path, backup_dir: &Path) {
    let b_db = backup_dir.join("memory.db");
    if b_db.is_file() && std::fs::metadata(&b_db).map(|m| m.len()).unwrap_or(0) > 0 {
        let d_db = data_dir.join("memory.db");
        let needs_restore = if !d_db.is_file() {
            true
        } else {
            Connection::open(&d_db)
                .ok()
                .and_then(|c| {
                    let chats: i64 = c.query_row("SELECT COUNT(*) FROM chats", [], |r| r.get(0)).unwrap_or(0);
                    let msgs: i64 = c.query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0)).unwrap_or(0);
                    Some(chats == 0 && msgs == 0)
                })
                .unwrap_or(false)
        };
        if needs_restore {
            let _ = std::fs::create_dir_all(data_dir);
            let _ = std::fs::remove_file(data_dir.join("memory.db-wal"));
            let _ = std::fs::remove_file(data_dir.join("memory.db-shm"));
            let _ = std::fs::copy(&b_db, &d_db);
        }
    }
    let b_mem = backup_dir.join("memories.md");
    if b_mem.is_file() {
        let d_mem = data_dir.join("memories.md");
        let current_empty = std::fs::read_to_string(&d_mem).map(|s| facts(&s).is_empty()).unwrap_or(true);
        if current_empty {
            let _ = std::fs::create_dir_all(data_dir);
            let _ = std::fs::copy(&b_mem, &d_mem);
        }
    }
}
