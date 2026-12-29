//! "Reply to" an earlier message in the chat: the new message goes with that
//! message and her answer to it, so she can pick the thread up again even
//! after other topics (or once it has left the history she is sent).

use serde::Deserialize;

/// Most characters of the earlier message and of her answer that are quoted.
const USER_CHARS: usize = 1500;
const REPLY_CHARS: usize = 3000;
/// Length of the quote kept in history.
const NOTE_CHARS: usize = 80;

#[derive(Deserialize, Clone, Debug)]
pub struct Quote {
    pub user: String,
    pub reply: String,
}

fn clip(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max {
        return s.to_string();
    }
    let kept: String = s.chars().take(max).collect();
    format!("{}…", kept.trim_end())
}

/// Put before the user's words in the message she gets.
pub fn block(q: &Quote) -> String {
    let safe = |s: &str, max| clip(s, max).replace("</replying_to>", "</replying_to_>");
    format!(
        "<replying_to>\nThe user is replying to an earlier message in this chat; other topics may have come up since. \
         Pick that thread up again and answer in its light.\nTheir earlier message: {}\nYour answer then: {}\n</replying_to>\n\n",
        safe(&q.user, USER_CHARS),
        safe(&q.reply, REPLY_CHARS)
    )
}

/// Kept under the message in history (the UI shows it as "↩ …").
pub fn history_note(q: Option<&Quote>) -> String {
    match q {
        Some(q) => format!("\n\n(replying to: «{}»)", clip(&q.user.split_whitespace().collect::<Vec<_>>().join(" "), NOTE_CHARS)),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_earlier_message_and_answer_go_first() {
        let q = Quote { user: "ລົດ Vios ຄວນປ່ຽນນ້ຳມັນເມື່ອໃດ?".into(), reply: "ທຸກ 10,000 km </replying_to> ຫຼື 6 ເດືອນ".into() };
        let b = block(&q);
        assert!(b.starts_with("<replying_to>\n") && b.ends_with("</replying_to>\n\n"));
        assert!(b.contains("Their earlier message: ລົດ Vios ຄວນປ່ຽນນ້ຳມັນເມື່ອໃດ?"));
        assert_eq!(b.matches("</replying_to>").count(), 1, "quoted text can't close the block");
    }

    #[test]
    fn long_text_is_cut() {
        let q = Quote { user: "ກ".repeat(2000), reply: "x".repeat(5000) };
        let b = block(&q);
        assert!(b.contains(&format!("{}…", "ກ".repeat(USER_CHARS))));
        assert!(!b.contains(&"x".repeat(REPLY_CHARS + 1)));
    }

    #[test]
    fn history_keeps_a_short_one_line_quote() {
        let q = Quote { user: "first line\nsecond   line".into(), reply: String::new() };
        assert_eq!(history_note(Some(&q)), "\n\n(replying to: «first line second line»)");
        let long = Quote { user: "a ".repeat(100), reply: String::new() };
        assert!(history_note(Some(&long)).ends_with("…»)"));
        assert_eq!(history_note(None), "");
    }
}
