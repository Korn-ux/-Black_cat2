//! How a finished turn is saved and explained (pure parts of `commands::chat_send`).

use super::errors::BrainError;

/// The assistant row saved to history: what she said, plus a note of what was
/// done and, when the turn broke off, the error, so the next turn knows the
/// task failed. The note is for the model; the opening bubble hides it
/// (`memory::without_actions`). Seen 17/11: an error after two tools left only
/// "(actions: … → ok)", as if the task had gone fine.
pub fn history_entry(said: &str, actions: &[String], late_error: Option<&BrainError>) -> String {
    let mut note: Vec<String> = actions.to_vec();
    if let Some(e) = late_error {
        note.push(format!("stopped by an error before replying: {e}"));
    }
    let mut saved = said.trim().to_string();
    if !note.is_empty() {
        saved.push_str(&format!("\n\n(actions: {})", note.join("; ")));
    }
    saved.trim().to_string()
}

/// A turn that ended without a word and without an error: say so instead of
/// leaving an empty bubble.
pub fn empty_reply_notice(truncated: bool) -> &'static str {
    if truncated {
        "ລາວຄິດຍາວຈົນໝົດ token ກ່ອນຈະຕອບ: ລອງຖາມໃໝ່ ຫຼື ໃຊ້ model ທີ່ໃຫຍ່ກວ່າ"
    } else {
        "model ບໍ່ໄດ້ຕອບຫຍັງມາ: ລອງຖາມໃໝ່ ຫຼື ປ່ຽນ model"
    }
}

/// Two notices in one bubble.
pub fn join_notice(a: Option<String>, b: Option<String>) -> Option<String> {
    match (a, b) {
        (Some(a), Some(b)) => Some(format!("{a}\n{b}")),
        (a, b) => a.or(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_keeps_what_was_done_and_why_it_stopped() {
        let acts = vec!["list windows → ok".to_string(), "read window: index.jsp → ok".to_string()];
        assert_eq!(history_entry("ໄດ້ແລ້ວ", &[], None), "ໄດ້ແລ້ວ");
        assert_eq!(history_entry("ໄດ້ແລ້ວ", &acts[..1], None), "ໄດ້ແລ້ວ\n\n(actions: list windows → ok)");
        let e = BrainError::RateLimited(20);
        assert_eq!(
            history_entry("", &acts, Some(&e)),
            "(actions: list windows → ok; read window: index.jsp → ok; stopped by an error before replying: rate limited (wait 20 s))"
        );
        assert_eq!(history_entry("", &[], None), "");
    }

    #[test]
    fn notices_combine() {
        assert_eq!(join_notice(None, None), None);
        assert_eq!(join_notice(Some("a".into()), None).as_deref(), Some("a"));
        assert_eq!(join_notice(None, Some("b".into())).as_deref(), Some("b"));
        assert_eq!(join_notice(Some("a".into()), Some("b".into())).as_deref(), Some("a\nb"));
        assert_ne!(empty_reply_notice(true), empty_reply_notice(false));
    }
}
