//! Cleans streamed text before it reaches the speech bubble:
//! hides `<think>…</think>` (local reasoning models), hides
//! `<tool_call>…</tool_call>` (structured tool calls from CLI brains) and
//! pulls out `[pose:NAME]` action tags.

const THINK_OPEN: &str = "<think>";
const THINK_CLOSE: &str = "</think>";
const TOOL_OPEN: &str = "<tool_call>";
const TOOL_CLOSE: &str = "</tool_call>";
const POSE_OPEN: &str = "[pose:";
/// A "[pose:" with no "]" within this many bytes is treated as plain text.
const MAX_TAG: usize = 32;

#[derive(Default)]
pub struct ReplyFilter {
    pending: String,
    hide_until: Option<&'static str>,
    pub pose: Option<String>,
}

/// Length of the longest suffix of `s` that is a proper prefix of one of `markers`.
fn partial_marker_len(s: &str, markers: &[&str]) -> usize {
    let mut best = 0;
    for m in markers {
        for len in (1..m.len()).rev() {
            if len <= s.len() && s.is_char_boundary(s.len() - len) && m.starts_with(&s[s.len() - len..]) {
                best = best.max(len);
                break;
            }
        }
    }
    best
}

impl ReplyFilter {
    /// Feed streamed text; returns the part that is safe to show now.
    pub fn push(&mut self, chunk: &str) -> String {
        self.pending.push_str(chunk);
        let mut out = String::new();
        loop {
            if let Some(close) = self.hide_until {
                if let Some(i) = self.pending.find(close) {
                    self.pending.drain(..i + close.len());
                    self.hide_until = None;
                    continue;
                }
                let keep = partial_marker_len(&self.pending, &[close]);
                self.pending.drain(..self.pending.len() - keep);
                return out;
            }

            let next = [THINK_OPEN, TOOL_OPEN, POSE_OPEN]
                .into_iter()
                .filter_map(|m| self.pending.find(m))
                .min();
            let Some(i) = next else {
                let keep = partial_marker_len(&self.pending, &[THINK_OPEN, TOOL_OPEN, POSE_OPEN]);
                let cut = self.pending.len() - keep;
                out.extend(self.pending.drain(..cut));
                return out;
            };
            out.extend(self.pending.drain(..i));

            if self.pending.starts_with(THINK_OPEN) {
                self.pending.drain(..THINK_OPEN.len());
                self.hide_until = Some(THINK_CLOSE);
                continue;
            }
            if self.pending.starts_with(TOOL_OPEN) {
                self.pending.drain(..TOOL_OPEN.len());
                self.hide_until = Some(TOOL_CLOSE);
                continue;
            }
            // A pose tag: wait for its closing bracket.
            match self.pending.find(']') {
                Some(end) if end <= MAX_TAG => {
                    let name = self.pending[POSE_OPEN.len()..end].trim().to_lowercase();
                    if !name.is_empty() {
                        self.pose = Some(name);
                    }
                    self.pending.drain(..=end);
                }
                None if self.pending.len() <= MAX_TAG => return out,
                _ => {
                    // Not really a tag; show it.
                    out.extend(self.pending.drain(..POSE_OPEN.len()));
                }
            }
        }
    }

    /// End of stream: whatever is left (unless inside an unclosed hidden block).
    pub fn finish(&mut self) -> String {
        if self.hide_until.is_some() {
            self.pending.clear();
            return String::new();
        }
        std::mem::take(&mut self.pending)
    }

    /// Clean a complete text in one go.
    pub fn clean(text: &str) -> (String, Option<String>) {
        // Some local models leak reasoning with only a closing tag: drop it all.
        let text = match (text.find(THINK_OPEN), text.rfind(THINK_CLOSE)) {
            (None, Some(i)) => &text[i + THINK_CLOSE.len()..],
            _ => text,
        };
        let mut f = ReplyFilter::default();
        let mut s = f.push(text);
        s.push_str(&f.finish());
        (s.trim().to_string(), f.pose)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(chunks: &[&str]) -> (String, Option<String>) {
        let mut f = ReplyFilter::default();
        let mut s = String::new();
        for c in chunks {
            s.push_str(&f.push(c));
        }
        s.push_str(&f.finish());
        (s, f.pose)
    }

    #[test]
    fn strips_pose_tag_split_across_chunks() {
        assert_eq!(
            run(&["ເຕັ້ນເລີຍ! [po", "se:dan", "ce]"]),
            ("ເຕັ້ນເລີຍ! ".into(), Some("dance".into()))
        );
    }

    #[test]
    fn hides_think_blocks() {
        assert_eq!(
            run(&["<thi", "nk>hmm, user said hi</th", "ink>\nHello!"]),
            ("\nHello!".into(), None)
        );
    }

    #[test]
    fn drops_leaked_reasoning_before_a_stray_close_tag() {
        let (s, pose) = ReplyFilter::clean("Okay, the user wants YouTube...
</think>

YouTube ເປີດແລ້ວ! [pose:dance]");
        assert_eq!(s, "YouTube ເປີດແລ້ວ!");
        assert_eq!(pose.as_deref(), Some("dance"));
    }

    #[test]
    fn plain_brackets_pass_through() {
        assert_eq!(run(&["a [b] c [pose without end"]).0, "a [b] c [pose without end");
        let long = format!("[pose:{}", "x".repeat(40));
        assert_eq!(run(&[&long]).0, long);
    }

    #[test]
    fn unclosed_think_is_dropped() {
        assert_eq!(run(&["hi <think>still thinking"]).0, "hi ");
    }

    #[test]
    fn hides_tool_call_blocks_split_across_chunks() {
        let (text, pose) = run(&[
            "ດຽວເບິ່ງໃຫ້ <tool_",
            "call>{\"name\":\"get_time\",",
            "\"arguments\":{}}</tool_c",
            "all> ແລ້ວໆ! [pose:dance]",
        ]);
        assert_eq!(text, "ດຽວເບິ່ງໃຫ້  ແລ້ວໆ! ");
        assert_eq!(pose.as_deref(), Some("dance"));
    }
}
