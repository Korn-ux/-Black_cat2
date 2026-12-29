//! Keeps long multi-round tool conversations small so context and RAM don't
//! balloon over 10–30 rounds (especially screenshots and large tool outputs).

use super::Msg;

/// Tool-result rounds kept in full (text + screenshots).
pub const KEEP_FULL_ROUNDS: usize = 2;
/// Characters kept from an older tool result.
pub const OLD_RESULT_CHARS: usize = 1_200;
const SCREENSHOT_NOTE: &str = "[screenshot removed to save context]";

/// Shorten tool results older than the last `KEEP_FULL_ROUNDS` rounds and
/// drop their screenshots so multi-round tasks stay fast and within context.
pub fn compact_old_results(messages: &mut [Msg]) {
    let with_results: Vec<usize> = messages
        .iter()
        .enumerate()
        .filter(|(_, m)| !m.results.is_empty())
        .map(|(i, _)| i)
        .collect();
    let old = with_results.len().saturating_sub(KEEP_FULL_ROUNDS);
    for &i in &with_results[..old] {
        for r in &mut messages[i].results {
            // Test command output is evidence for the report: keep more of it.
            let keep = if r.text.starts_with("Ran `") {
                OLD_RESULT_CHARS * 4
            } else {
                OLD_RESULT_CHARS
            };
            if r.text.chars().count() > keep + 100 {
                let start: String = r.text.chars().take(keep).collect();
                r.text = format!(
                    "{start}\n… (shortened to keep the job small: call the tool again if you need the rest; your notes so far still stand)"
                );
            }
            if r.image.take().is_some() && !r.text.contains(SCREENSHOT_NOTE) {
                if !r.text.is_empty() {
                    r.text.push('\n');
                }
                r.text.push_str(SCREENSHOT_NOTE);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brain::{ImageData, Role, ToolResult};

    fn result_msg(text: &str, with_image: bool) -> Msg {
        let mut m = Msg::new(Role::User, "");
        m.results.push(ToolResult {
            call_id: "c1".into(),
            text: text.into(),
            image: with_image.then(|| ImageData {
                media_type: "image/png".into(),
                base64: "AAAA".into(),
            }),
            is_error: false,
        });
        m
    }

    #[test]
    fn keeps_last_two_rounds_full_and_compacts_older_text_and_images() {
        let big = "x".repeat(OLD_RESULT_CHARS + 500);
        let mut msgs = vec![
            Msg::new(Role::User, "start"),
            result_msg(&big, true),
            result_msg(&big, true),
            result_msg(&big, true),
        ];

        compact_old_results(&mut msgs);

        // First tool-result turn (index 1) is older than KEEP_FULL_ROUNDS (2).
        let old = &msgs[1].results[0];
        assert!(old.image.is_none(), "old screenshot should be stripped");
        assert!(old.text.contains(SCREENSHOT_NOTE));
        assert!(old.text.contains("shortened to keep the job small"));

        // Last two tool-result turns (indices 2 and 3) remain untouched.
        assert!(msgs[2].results[0].image.is_some());
        assert_eq!(msgs[2].results[0].text.len(), big.len());
        assert!(msgs[3].results[0].image.is_some());
        assert_eq!(msgs[3].results[0].text.len(), big.len());
    }

    #[test]
    fn keeps_more_chars_for_test_command_output() {
        let ran = format!("Ran `cargo test`\n{}", "y".repeat(OLD_RESULT_CHARS * 2));
        let mut msgs = vec![
            result_msg(&ran, false),
            result_msg("ok", false),
            result_msg("ok", false),
        ];
        compact_old_results(&mut msgs);
        assert_eq!(msgs[0].results[0].text, ran, "Ran output under 4x cap stays intact");
    }
}
