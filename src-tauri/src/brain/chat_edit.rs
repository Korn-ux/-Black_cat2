//! Changing a saved chat by hand: rename it, or delete one message together
//! with her answer to it. A deleted message leaves the chat's summary too, so
//! she really forgets it.

use super::chats::TITLE_MAX;
use super::memory::Memory;
use rusqlite::{params, OptionalExtension};

/// Bumped on every delete; a summary started before it is thrown away.
const EDITS_KEY: &str = "chat_edits";

/// A typed chat name: one line, spaces collapsed, cut to the title length.
/// None when nothing is left.
pub fn clean_title(typed: &str) -> Option<String> {
    let one = typed.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.is_empty() {
        return None;
    }
    if one.chars().count() <= TITLE_MAX {
        return Some(one);
    }
    let cut: String = one.chars().take(TITLE_MAX - 1).collect();
    Some(format!("{}…", cut.trim_end()))
}

impl Memory {
    /// Give a chat a name. Returns the name saved, or None when the name is
    /// empty or the chat no longer exists.
    pub fn rename_chat(&self, chat: i64, typed: &str) -> rusqlite::Result<Option<String>> {
        let Some(title) = clean_title(typed) else { return Ok(None) };
        let n = self.db.execute("UPDATE chats SET title = ?1 WHERE id = ?2", params![title, chat])?;
        Ok((n > 0).then_some(title))
    }

    /// Delete the user message `id` of `chat` and her answers after it (up to
    /// the next user message). If any of it was already in the chat's summary,
    /// the summary starts over from the messages left. Returns how many
    /// messages went (0 = no such user message in that chat).
    pub fn delete_turn(&self, chat: i64, id: i64) -> rusqlite::Result<usize> {
        let is_user: Option<String> = self
            .db
            .query_row("SELECT role FROM messages WHERE id = ?1 AND chat_id = ?2", params![id, chat], |r| r.get(0))
            .optional()?;
        if is_user.as_deref() != Some("user") {
            return Ok(0);
        }
        let next: Option<i64> = self.db.query_row(
            "SELECT MIN(id) FROM messages WHERE chat_id = ?1 AND id > ?2 AND role = 'user'",
            params![chat, id],
            |r| r.get(0),
        )?;
        let gone = self.db.execute(
            "DELETE FROM messages WHERE chat_id = ?1 AND id >= ?2 AND (?3 IS NULL OR id < ?3)",
            params![chat, id, next],
        )?;
        self.db.execute(
            "UPDATE chats SET summary = '', summary_upto = 0 WHERE id = ?1 AND summary_upto >= ?2",
            params![chat, id],
        )?;
        self.set_kv(EDITS_KEY, &(self.edits() + 1).to_string())?;
        Ok(gone)
    }

    /// The row id of the message saved last (right after `add`).
    pub fn last_message_id(&self) -> i64 {
        self.db.last_insert_rowid()
    }

    /// How many deletes so far: a summary written from messages read before
    /// the count changed may hold a deleted message, so it isn't saved.
    pub fn edits(&self) -> u64 {
        self.get_kv(EDITS_KEY).and_then(|s| s.parse().ok()).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brain::Role;

    fn mem() -> Memory {
        Memory::in_memory(&std::env::temp_dir())
    }

    /// A chat with `n` turns: "qN" from the user, "aN" from her.
    fn chat_with(m: &Memory, n: usize) -> i64 {
        let mut chat = 0;
        for i in 1..=n {
            chat = m.add(chat, Role::User, &format!("q{i}")).unwrap();
            chat = m.add(chat, Role::Assistant, &format!("a{i}")).unwrap();
        }
        chat
    }

    fn texts(m: &Memory, chat: i64) -> Vec<String> {
        m.chat_lines(chat).unwrap().into_iter().map(|l| l.text).collect()
    }

    fn id_of(m: &Memory, chat: i64, text: &str) -> i64 {
        m.chat_lines(chat).unwrap().into_iter().find(|l| l.text == text).unwrap().id
    }

    #[test]
    fn titles_are_one_line_and_not_empty() {
        assert_eq!(clean_title("  ລົດ   Vios \n ນ້ຳມັນ "), Some("ລົດ Vios ນ້ຳມັນ".into()));
        assert_eq!(clean_title(" \n\t "), None);
        let long = "ກ".repeat(100);
        let t = clean_title(&long).unwrap();
        assert_eq!(t.chars().count(), TITLE_MAX);
        assert!(t.ends_with('…'));
    }

    #[test]
    fn renaming_changes_only_that_chat() {
        let m = mem();
        let a = chat_with(&m, 1);
        m.set_current_chat(0).unwrap();
        let b = chat_with(&m, 1);
        assert_eq!(m.rename_chat(a, " ເລື່ອງລົດ ").unwrap(), Some("ເລື່ອງລົດ".into()));
        assert_eq!(m.rename_chat(a, "   ").unwrap(), None);
        assert_eq!(m.rename_chat(9999, "x").unwrap(), None);
        let list = m.list_chats().unwrap();
        assert!(list.iter().any(|c| c.id == a && c.title == "ເລື່ອງລົດ"));
        assert!(list.iter().any(|c| c.id == b && c.title == "q1"));
    }

    #[test]
    fn the_saved_message_id_is_the_one_to_delete() {
        let m = mem();
        let c = m.add(0, Role::User, "q1").unwrap();
        let id = m.last_message_id();
        m.add(c, Role::Assistant, "a1").unwrap();
        assert_eq!(id, id_of(&m, c, "q1"));
        assert_eq!(m.delete_turn(c, id).unwrap(), 2);
    }

    #[test]
    fn deleting_a_middle_turn_takes_its_answers_only() {
        let m = mem();
        let c = chat_with(&m, 3);
        // A turn whose answer came in two parts.
        m.add(c, Role::Assistant, "a3b").unwrap();
        assert_eq!(m.delete_turn(c, id_of(&m, c, "q2")).unwrap(), 2);
        assert_eq!(texts(&m, c), ["q1", "a1", "q3", "a3", "a3b"]);
        assert_eq!(m.delete_turn(c, id_of(&m, c, "q3")).unwrap(), 3);
        assert_eq!(texts(&m, c), ["q1", "a1"]);
    }

    #[test]
    fn deleting_needs_a_user_message_of_that_chat() {
        let m = mem();
        let a = chat_with(&m, 1);
        m.set_current_chat(0).unwrap();
        let b = chat_with(&m, 1);
        assert_eq!(m.delete_turn(a, id_of(&m, a, "a1")).unwrap(), 0, "her answer alone");
        assert_eq!(m.delete_turn(a, id_of(&m, b, "q1")).unwrap(), 0, "another chat's message");
        assert_eq!(texts(&m, a), ["q1", "a1"]);
        assert_eq!(texts(&m, b), ["q1", "a1"]);
        assert_eq!(m.edits(), 0);
    }

    #[test]
    fn a_summarized_message_takes_the_summary_with_it() {
        let m = mem();
        let c = chat_with(&m, 20);
        let (_, upto) = m.due_for_summary(c).unwrap().expect("old messages to fold");
        m.set_summary(c, "they talked about q1..q10", upto).unwrap();

        // A message after the summary leaves it alone.
        m.delete_turn(c, id_of(&m, c, "q20")).unwrap();
        assert_eq!(m.summary(c), "they talked about q1..q10");

        // One inside it: the summary starts over from what is left.
        let before = m.edits();
        m.delete_turn(c, id_of(&m, c, "q2")).unwrap();
        assert_eq!(m.summary(c), "");
        assert_eq!(m.edits(), before + 1);
        let (again, _) = m.due_for_summary(c).unwrap().expect("refold from the start");
        assert!(again.iter().any(|x| x.content == "q1"));
        assert!(!again.iter().any(|x| x.content == "q2" || x.content == "a2"));
    }
}
