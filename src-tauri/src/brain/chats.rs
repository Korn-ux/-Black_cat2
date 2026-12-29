//! Saved conversations: every message belongs to one chat, each chat has its
//! own rolling summary, and one chat is current (the one she answers in).
//! A new chat has no row until its first message is saved (id 0 = "new").

use super::memory::{get_kv, parse_role, role_str, set_kv, without_actions, Memory, SUMMARY_BATCH, WINDOW};
use super::{Msg, Role};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

/// Title for the conversation that existed before chats were added.
const EARLIER_TITLE: &str = "ການລົມກ່ອນໜ້າ";
/// Title when a chat's first saved message isn't from the user.
const UNTITLED: &str = "ແຊັດໃໝ່";
pub(super) const TITLE_MAX: usize = 60;

/// One saved chat, for the list in the chat panel.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct ChatInfo {
    pub id: i64,
    pub title: String,
    /// Unix seconds of the last message.
    pub updated_at: i64,
    pub messages: i64,
}

/// One message as the chat panel shows it.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct ChatLine {
    /// The message's row id (to delete it and her answer).
    pub id: i64,
    pub role: Role,
    pub text: String,
    /// Her replies: the steps she took and the files she made.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra: Option<TurnExtra>,
}

/// One tool step of a turn, as the reply bubble lists it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct SavedStep {
    pub summary: String,
    /// "asking" | "running" | "done" | "denied" | "error"
    pub status: String,
    /// Why it failed (failed steps only, shortened).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
}

/// A file she wrote during a turn.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct SavedWork {
    pub path: String,
    pub name: String,
}

/// What a turn did besides talking, saved with her reply.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct TurnExtra {
    #[serde(default)]
    pub steps: Vec<SavedStep>,
    #[serde(default)]
    pub works: Vec<SavedWork>,
    /// How long the turn took.
    #[serde(default)]
    pub secs: u64,
}

impl TurnExtra {
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty() && self.works.is_empty()
    }
}

fn now() -> i64 {
    super::usage::now_secs() as i64
}

/// A chat's title: the first line of its first message, shortened.
pub fn title_from(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    if line.is_empty() {
        return UNTITLED.to_string();
    }
    if line.chars().count() <= TITLE_MAX {
        return line.to_string();
    }
    let cut: String = line.chars().take(TITLE_MAX - 1).collect();
    format!("{}…", cut.trim_end())
}

/// Add the chats table and put messages from before it into one chat.
pub(super) fn migrate(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS chats (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             title TEXT NOT NULL,
             created_at INTEGER NOT NULL,
             updated_at INTEGER NOT NULL,
             summary TEXT NOT NULL DEFAULT '',
             summary_upto INTEGER NOT NULL DEFAULT 0
         );",
    )?;
    let has_column = db.prepare("SELECT 1 FROM pragma_table_info('messages') WHERE name = 'chat_id'")?.exists([])?;
    if !has_column {
        db.execute_batch("ALTER TABLE messages ADD COLUMN chat_id INTEGER NOT NULL DEFAULT 0;")?;
    }
    let has_extra = db.prepare("SELECT 1 FROM pragma_table_info('messages') WHERE name = 'extra'")?.exists([])?;
    if !has_extra {
        // JSON TurnExtra on her replies that used tools or made files.
        db.execute_batch("ALTER TABLE messages ADD COLUMN extra TEXT;")?;
    }
    db.execute_batch("CREATE INDEX IF NOT EXISTS messages_chat ON messages (chat_id, id);")?;

    let loose: i64 = db.query_row("SELECT COUNT(*) FROM messages WHERE chat_id = 0", [], |r| r.get(0))?;
    if loose > 0 {
        let t = now();
        let summary = get_kv(db, "summary").unwrap_or_default();
        let upto: i64 = get_kv(db, "summary_upto").and_then(|s| s.parse().ok()).unwrap_or(0);
        db.execute_batch("BEGIN")?;
        let moved = (|| {
            db.execute(
                "INSERT INTO chats (title, created_at, updated_at, summary, summary_upto) VALUES (?1, ?2, ?2, ?3, ?4)",
                params![EARLIER_TITLE, t, summary, upto],
            )?;
            let id = db.last_insert_rowid();
            db.execute("UPDATE messages SET chat_id = ?1 WHERE chat_id = 0", [id])?;
            db.execute("DELETE FROM kv WHERE key IN ('summary', 'summary_upto')", [])?;
            set_kv(db, "current_chat", &id.to_string())
        })();
        db.execute_batch(if moved.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
        moved?;
    }
    Ok(())
}

impl Memory {
    // ---------------------------------------------------------------- chats

    pub(super) fn chat_exists(&self, chat: i64) -> bool {
        self.db.prepare("SELECT 1 FROM chats WHERE id = ?1").and_then(|mut s| s.exists([chat])).unwrap_or(false)
    }

    /// The chat she answers in; 0 = a new chat with nothing saved yet.
    pub fn current_chat(&self) -> i64 {
        self.get_kv("current_chat").and_then(|s| s.parse().ok()).filter(|&id| self.chat_exists(id)).unwrap_or(0)
    }

    /// Make `chat` current (0 starts a new chat). Unknown ids are refused.
    pub fn set_current_chat(&self, chat: i64) -> rusqlite::Result<()> {
        if chat != 0 && !self.chat_exists(chat) {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        }
        self.set_kv("current_chat", &chat.to_string())
    }

    /// Saved chats, newest first.
    pub fn list_chats(&self) -> rusqlite::Result<Vec<ChatInfo>> {
        let mut st = self.db.prepare(
            "SELECT c.id, c.title, c.updated_at, (SELECT COUNT(*) FROM messages m WHERE m.chat_id = c.id)
             FROM chats c ORDER BY c.updated_at DESC, c.id DESC",
        )?;
        let rows = st.query_map([], |r| Ok(ChatInfo { id: r.get(0)?, title: r.get(1)?, updated_at: r.get(2)?, messages: r.get(3)? }))?;
        rows.collect()
    }

    /// Every message of a chat, oldest first, as the panel shows them
    /// (replies without the "(actions: …)" note for the model).
    pub fn chat_lines(&self, chat: i64) -> rusqlite::Result<Vec<ChatLine>> {
        let mut st = self.db.prepare("SELECT id, role, content, extra FROM messages WHERE chat_id = ?1 ORDER BY id")?;
        let rows = st.query_map([chat], |r| {
            let role = parse_role(&r.get::<_, String>(1)?);
            let content: String = r.get(2)?;
            let text = if role == Role::Assistant { without_actions(&content) } else { content };
            let extra = r.get::<_, Option<String>>(3)?.and_then(|j| serde_json::from_str(&j).ok());
            Ok(ChatLine { id: r.get(0)?, role, text, extra })
        })?;
        rows.collect()
    }

    /// Delete a chat and its messages. Deleting the current one starts a new chat.
    pub fn delete_chat(&self, chat: i64) -> rusqlite::Result<()> {
        let was_current = self.current_chat() == chat;
        self.db.execute("DELETE FROM messages WHERE chat_id = ?1", [chat])?;
        self.db.execute("DELETE FROM chats WHERE id = ?1", [chat])?;
        if was_current {
            self.set_current_chat(0)?;
        }
        Ok(())
    }

    /// Forget every chat. memories.md is left alone.
    pub fn clear(&self) -> rusqlite::Result<()> {
        self.db.execute_batch("DELETE FROM messages; DELETE FROM chats;")?;
        self.set_current_chat(0)
    }

    // ---------------------------------------------------------------- messages

    /// Save one message to `chat`, creating the chat when it is 0 (titled by
    /// this message); the new chat becomes current if no other one was opened
    /// meanwhile. Returns the chat's id.
    pub fn add(&self, chat: i64, role: Role, content: &str) -> rusqlite::Result<i64> {
        self.insert(chat, role, content, None)
    }

    /// Save her reply with what the turn did (steps, files), if anything.
    pub fn add_reply(&self, chat: i64, content: &str, extra: &TurnExtra) -> rusqlite::Result<i64> {
        let json = if extra.is_empty() { None } else { serde_json::to_string(extra).ok() };
        self.insert(chat, Role::Assistant, content, json.as_deref())
    }

    /// A file she wrote in an earlier turn of any chat (the document window may open it).
    pub fn is_saved_work(&self, path: &str) -> bool {
        let Ok(needle) = serde_json::to_string(path) else { return false };
        let Ok(mut st) = self.db.prepare("SELECT extra FROM messages WHERE extra IS NOT NULL AND instr(extra, ?1) > 0") else {
            return false;
        };
        let Ok(rows) = st.query_map([needle], |r| r.get::<_, String>(0)) else { return false };
        let found = rows
            .flatten()
            .filter_map(|j| serde_json::from_str::<TurnExtra>(&j).ok())
            .any(|x| x.works.iter().any(|w| w.path == path));
        found
    }

    fn insert(&self, chat: i64, role: Role, content: &str, extra: Option<&str>) -> rusqlite::Result<i64> {
        let t = now();
        let chat = if chat != 0 && self.chat_exists(chat) {
            chat
        } else {
            let title = if role == Role::User { title_from(content) } else { UNTITLED.to_string() };
            self.db.execute("INSERT INTO chats (title, created_at, updated_at) VALUES (?1, ?2, ?2)", params![title, t])?;
            let id = self.db.last_insert_rowid();
            if self.current_chat() == 0 {
                self.set_current_chat(id)?;
            }
            id
        };
        self.db.execute(
            "INSERT INTO messages (role, content, chat_id, extra) VALUES (?1, ?2, ?3, ?4)",
            params![role_str(role), content, chat, extra],
        )?;
        self.db.execute("UPDATE chats SET updated_at = ?1 WHERE id = ?2", params![t, chat])?;
        Ok(chat)
    }

    /// The last `WINDOW` messages of a chat, oldest first, starting with a user message.
    pub fn recent(&self, chat: i64) -> rusqlite::Result<Vec<Msg>> {
        self.recent_n(chat, WINDOW)
    }

    /// The last `n` messages of a chat, oldest first, starting with a user message.
    pub fn recent_n(&self, chat: i64, n: usize) -> rusqlite::Result<Vec<Msg>> {
        let mut stmt = self.db.prepare("SELECT role, content FROM messages WHERE chat_id = ?1 ORDER BY id DESC LIMIT ?2")?;
        let mut msgs: Vec<Msg> = stmt
            .query_map(params![chat, n as i64], |r| Ok(Msg::new(parse_role(&r.get::<_, String>(0)?), r.get::<_, String>(1)?)))?
            .collect::<Result<_, _>>()?;
        msgs.reverse();
        let first_user = msgs.iter().position(|m| m.role == Role::User).unwrap_or(msgs.len());
        Ok(msgs.split_off(first_user))
    }

    /// The last thing she said in a chat (a turn that was only tools falls
    /// back to the one before).
    pub fn last_reply(&self, chat: i64) -> Option<String> {
        let mut st = self
            .db
            .prepare("SELECT content FROM messages WHERE chat_id = ?1 AND role = 'assistant' ORDER BY id DESC LIMIT 10")
            .ok()?;
        let rows: Vec<String> = st.query_map([chat], |r| r.get(0)).ok()?.flatten().collect();
        rows.iter().map(|c| without_actions(c)).find(|c| !c.is_empty())
    }

    /// Messages in all chats.
    pub fn message_count(&self) -> rusqlite::Result<usize> {
        self.db.query_row("SELECT COUNT(*) FROM messages", [], |r| r.get::<_, i64>(0)).map(|n| n as usize)
    }

    // ---------------------------------------------------------------- summary

    pub fn summary(&self, chat: i64) -> String {
        self.db
            .query_row("SELECT summary FROM chats WHERE id = ?1", [chat], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    /// Messages of a chat that have left the window but aren't in its summary
    /// yet, with the id of the last one. None until there are enough of them.
    pub fn due_for_summary(&self, chat: i64) -> rusqlite::Result<Option<(Vec<Msg>, i64)>> {
        let upto: i64 = self
            .db
            .query_row("SELECT summary_upto FROM chats WHERE id = ?1", [chat], |r| r.get(0))
            .optional()?
            .unwrap_or(0);
        let mut stmt = self.db.prepare(
            "SELECT id, role, content FROM messages WHERE chat_id = ?1 AND id > ?2 AND id NOT IN
               (SELECT id FROM messages WHERE chat_id = ?1 ORDER BY id DESC LIMIT ?3)
             ORDER BY id",
        )?;
        let rows: Vec<(i64, Msg)> = stmt
            .query_map(params![chat, upto, WINDOW as i64], |r| {
                Ok((r.get(0)?, Msg::new(parse_role(&r.get::<_, String>(1)?), r.get::<_, String>(2)?)))
            })?
            .collect::<Result<_, _>>()?;
        if rows.len() < SUMMARY_BATCH {
            return Ok(None);
        }
        let last = rows.last().map(|(id, _)| *id).unwrap_or(upto);
        Ok(Some((rows.into_iter().map(|(_, m)| m).collect(), last)))
    }

    pub fn set_summary(&self, chat: i64, text: &str, upto: i64) -> rusqlite::Result<()> {
        self.db.execute("UPDATE chats SET summary = ?1, summary_upto = ?2 WHERE id = ?3", params![text, upto, chat])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Memory {
        Memory::in_memory(&std::env::temp_dir())
    }

    #[test]
    fn window_keeps_last_messages_starting_with_user() {
        let m = mem();
        let mut chat = 0;
        for i in 0..25 {
            chat = m.add(chat, if i % 2 == 0 { Role::User } else { Role::Assistant }, &format!("m{i}")).unwrap();
        }
        let r = m.recent(chat).unwrap();
        // last 20 = m5..m24; m5 is an assistant message, so it's dropped
        assert_eq!(r.len(), 19);
        assert_eq!(r[0].content, "m6");
        assert_eq!(r[0].role, Role::User);
        assert_eq!(m.last_reply(chat).as_deref(), Some("m23"));
    }

    #[test]
    fn last_reply_hides_the_actions_note() {
        let m = mem();
        assert_eq!(m.last_reply(0), None);
        let c = m.add(0, Role::User, "ເປີດ youtube").unwrap();
        m.add(c, Role::Assistant, "ເປີດໃຫ້ແລ້ວ 😑\n\n(actions: ເປີດເວັບໄຊ: https://www.youtube.com → ok)").unwrap();
        assert_eq!(m.last_reply(c).as_deref(), Some("ເປີດໃຫ້ແລ້ວ 😑"));
        // Seen 17/11: a turn that only ran tools opened the app with this note.
        m.add(c, Role::User, "ເຂົ້າໄປສ້າງ ໜ້າຮ້ານຄ້າໃຫ້ແນ່").unwrap();
        m.add(c, Role::Assistant, "(actions: ເບິ່ງລາຍຊື່ໜ້າຕ່າງ → ok; ອ່ານຂໍ້ຄວາມໃນໜ້າຕ່າງ: index.jsp → ok)").unwrap();
        assert_eq!(m.last_reply(c).as_deref(), Some("ເປີດໃຫ້ແລ້ວ 😑"));
        let lines = m.chat_lines(c).unwrap();
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[1].text, "ເປີດໃຫ້ແລ້ວ 😑", "the panel hides the note too");
        assert_eq!(lines[3].text, "");
    }

    #[test]
    fn summary_due_only_after_a_batch_leaves_the_window() {
        let m = mem();
        let mut c = 0;
        for i in 0..(WINDOW + SUMMARY_BATCH - 1) {
            c = m.add(c, Role::User, &format!("m{i}")).unwrap();
        }
        assert!(m.due_for_summary(c).unwrap().is_none());
        m.add(c, Role::User, "one more").unwrap();
        let (msgs, upto) = m.due_for_summary(c).unwrap().unwrap();
        assert_eq!(msgs.len(), SUMMARY_BATCH);
        m.set_summary(c, "they like cats", upto).unwrap();
        assert!(m.due_for_summary(c).unwrap().is_none());
        assert_eq!(m.summary(c), "they like cats");
    }

    #[test]
    fn chats_are_kept_apart() {
        let m = mem();
        assert_eq!(m.current_chat(), 0, "starts as a new chat");
        let a = m.add(0, Role::User, "ລົດ Vios ມີບັນຫາ").unwrap();
        m.add(a, Role::Assistant, "ບັນຫາຫຍັງ?").unwrap();
        assert_eq!(m.current_chat(), a, "the first message makes the chat current");

        m.set_current_chat(0).unwrap();
        let b = m.add(0, Role::User, "ແຕ່ງກອນໃຫ້ແດ່").unwrap();
        assert_ne!(a, b);
        assert_eq!(m.current_chat(), b);
        assert_eq!(m.recent(b).unwrap().len(), 1, "b doesn't see a");
        assert_eq!(m.recent(a).unwrap().len(), 2);
        m.set_summary(a, "about the car", 0).unwrap();
        assert_eq!(m.summary(b), "", "summaries are per chat");

        let list = m.list_chats().unwrap();
        assert_eq!(list.iter().map(|c| c.title.as_str()).collect::<Vec<_>>().len(), 2);
        assert!(list.iter().any(|c| c.id == a && c.title == "ລົດ Vios ມີບັນຫາ" && c.messages == 2));

        m.delete_chat(b).unwrap();
        assert_eq!(m.current_chat(), 0, "deleting the current chat starts a new one");
        assert_eq!(m.list_chats().unwrap().len(), 1);
        assert!(m.set_current_chat(b).is_err(), "a deleted chat can't be opened");
        m.set_current_chat(a).unwrap();
        assert_eq!(m.current_chat(), a);

        m.clear().unwrap();
        assert!(m.list_chats().unwrap().is_empty());
        assert_eq!(m.message_count().unwrap(), 0);
        assert_eq!(m.current_chat(), 0);
    }

    #[test]
    fn a_reply_lands_in_the_chat_it_was_asked_in() {
        // She is answering in chat a when the user opens chat b.
        let m = mem();
        let a = m.add(0, Role::User, "ຄຳຖາມ").unwrap();
        let b = m.add(0, Role::User, "ອີກເລື່ອງ").unwrap();
        assert_eq!(m.current_chat(), a, "a second new chat doesn't steal current");
        m.set_current_chat(b).unwrap();
        m.add(a, Role::Assistant, "ຄຳຕອບ").unwrap();
        assert_eq!(m.chat_lines(a).unwrap().len(), 2);
        assert_eq!(m.chat_lines(b).unwrap().len(), 1);
        assert_eq!(m.current_chat(), b);
    }

    #[test]
    fn replies_keep_their_steps_and_files() {
        let m = mem();
        let note = "C:\\Users\\a\\Documents\\Black Cat\\ບັນທຶກ\\x.md";
        let c = m.add(0, Role::User, "ຂຽນໂນດ").unwrap();
        let extra = TurnExtra {
            steps: vec![SavedStep { summary: "ຂຽນໂນດ".into(), status: "done".into(), detail: String::new() }],
            works: vec![SavedWork { path: note.into(), name: "x.md".into() }],
            secs: 7,
        };
        m.add_reply(c, "ແລ້ວ\n\n(actions: ຂຽນໂນດ → ok)", &extra).unwrap();
        m.add_reply(c, "ບໍ່ມີວຽກ", &TurnExtra::default()).unwrap();
        let lines = m.chat_lines(c).unwrap();
        assert_eq!(lines[0].extra, None);
        assert_eq!(lines[1].extra.as_ref(), Some(&extra));
        assert_eq!(lines[1].text, "ແລ້ວ");
        assert_eq!(lines[2].extra, None, "nothing done: nothing saved");
        assert!(m.is_saved_work(note));
        assert!(!m.is_saved_work("C:\\Users\\a\\Documents\\Black Cat\\ບັນທຶກ"), "whole paths only");
        assert!(!m.is_saved_work("C:\\Windows\\System32\\drivers\\etc\\hosts"));
        m.delete_chat(c).unwrap();
        assert!(!m.is_saved_work(note), "gone with its chat");
    }

    #[test]
    fn titles_are_the_first_line_shortened() {
        assert_eq!(title_from("  \n ສະບາຍດີ Black Cat \nແຖວສອງ"), "ສະບາຍດີ Black Cat");
        assert_eq!(title_from("   "), UNTITLED);
        let long = "ກ".repeat(80);
        let t = title_from(&long);
        assert_eq!(t.chars().count(), TITLE_MAX);
        assert!(t.ends_with('…'));
    }

    #[test]
    fn old_history_moves_into_one_chat() {
        // A database from v0.2.6: messages without chat_id, summary in kv.
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE messages (id INTEGER PRIMARY KEY AUTOINCREMENT, role TEXT NOT NULL,
               content TEXT NOT NULL, created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);
             CREATE TABLE kv (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO messages (role, content) VALUES ('user', 'hi'), ('assistant', 'hello');
             INSERT INTO kv VALUES ('summary', 'old summary'), ('summary_upto', '1');",
        )
        .unwrap();
        migrate(&db).unwrap();
        migrate(&db).unwrap(); // runs at every start: the second time changes nothing
        let m = Memory::from_db(db);
        let list = m.list_chats().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].title, EARLIER_TITLE);
        assert_eq!(list[0].messages, 2);
        assert_eq!(m.current_chat(), list[0].id);
        assert_eq!(m.summary(list[0].id), "old summary");
        assert_eq!(m.get_kv("summary"), None);
        assert_eq!(m.recent(list[0].id).unwrap().len(), 2);
    }
}
