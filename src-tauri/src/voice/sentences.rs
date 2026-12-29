//! Cut streamed reply text into sentences so speech can start on the first
//! one while the rest is still arriving.

/// Lao seldom uses sentence punctuation; clauses are separated by spaces.
/// Past this many chars we break at the last space instead of waiting.
const SOFT_LIMIT: usize = 90;
/// Never hold more than this without speaking.
const HARD_LIMIT: usize = 220;

#[derive(Default)]
pub struct Sentencer {
    buf: String,
}

impl Sentencer {
    /// Add streamed text; returns the sentences it completed.
    pub fn push(&mut self, chunk: &str) -> Vec<String> {
        self.buf.push_str(chunk);
        let mut out = Vec::new();
        while let Some(end) = self.boundary() {
            let rest = self.buf.split_off(end);
            let sentence = std::mem::replace(&mut self.buf, rest);
            if let Some(s) = speakable(&sentence) {
                out.push(s);
            }
        }
        out
    }

    /// Whatever is left when the reply ends.
    pub fn finish(&mut self) -> Option<String> {
        speakable(&std::mem::take(&mut self.buf))
    }

    /// Byte index just past the first complete sentence, if any.
    fn boundary(&self) -> Option<usize> {
        let mut chars = self.buf.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            let end = i + c.len_utf8();
            match c {
                '\n' | '。' | '！' | '？' => return Some(end),
                // "3.5" or "e.g." mid-word: only a break when followed by a space.
                '.' | '!' | '?' | '…' | ';' => {
                    if let Some(&(_, next)) = chars.peek() {
                        if next.is_whitespace() || next == '"' || next == '”' {
                            return Some(end);
                        }
                    }
                }
                _ => {}
            }
        }
        let len = self.buf.chars().count();
        if len >= SOFT_LIMIT {
            // Break after the last space past the first few words.
            let min = self.buf.char_indices().nth(SOFT_LIMIT / 3).map_or(0, |(i, _)| i);
            if let Some(sp) = self.buf[min..].rfind(' ') {
                return Some(min + sp + 1);
            }
        }
        if len >= HARD_LIMIT {
            return self.buf.char_indices().nth(HARD_LIMIT).map(|(i, _)| i);
        }
        None
    }
}

/// Text fit to read aloud: no markdown symbols, emoji or links.
/// `None` if nothing pronounceable is left.
pub fn speakable(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if word.starts_with("http://") || word.starts_with("https://") {
            continue;
        }
        let w: String = word
            .chars()
            .filter(|&c| !matches!(c, '*' | '_' | '#' | '`' | '~' | '>' | '|' | '•') && !is_emoji(c))
            .collect();
        if !w.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&w);
        }
    }
    out.chars().any(char::is_alphanumeric).then_some(out)
}

fn is_emoji(c: char) -> bool {
    matches!(c as u32,
        0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2B00..=0x2BFF | 0xFE0F | 0x200D | 0x2300..=0x23FF)
}

/// Rough language of a sentence by script, for engines that only speak some.
pub fn script_lang(text: &str) -> &'static str {
    let mut counts = [0usize; 4]; // lo, th, zh, latin
    for c in text.chars() {
        match c as u32 {
            0x0E80..=0x0EFF => counts[0] += 1,
            0x0E00..=0x0E7F => counts[1] += 1,
            0x4E00..=0x9FFF => counts[2] += 1,
            _ if c.is_ascii_alphabetic() => counts[3] += 1,
            _ => {}
        }
    }
    let (i, &n) = counts.iter().enumerate().max_by_key(|(_, n)| **n).unwrap();
    if n == 0 {
        return "";
    }
    ["lo", "th", "zh", "en"][i]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(chunks: &[&str]) -> Vec<String> {
        let mut s = Sentencer::default();
        let mut out: Vec<String> = chunks.iter().flat_map(|c| s.push(c)).collect();
        out.extend(s.finish());
        out
    }

    #[test]
    fn splits_on_punctuation_across_chunks() {
        assert_eq!(
            feed(&["Hello the", "re! How are", " you? Fine"]),
            vec!["Hello there!", "How are you?", "Fine"]
        );
    }

    #[test]
    fn keeps_decimals_and_waits_for_space() {
        assert_eq!(feed(&["It is 3.", "5 degrees. Ok"]), vec!["It is 3.5 degrees.", "Ok"]);
    }

    #[test]
    fn long_lao_breaks_at_spaces() {
        let lao = "ສະບາຍດີ ມື້ນີ້ອາກາດດີຫຼາຍ ເຈົ້າຢາກໄປຫຼິ້ນບໍ ຂ້ອຍຢາກໄປທ່ຽວນຳ ແຕ່ຕ້ອງເຮັດວຽກກ່ອນ ແລ້ວຄ່ອຍພົບກັນ";
        let out = feed(&[lao]);
        assert!(out.len() >= 2, "{out:?}");
        assert_eq!(out.join(" "), lao);
        assert!(out.iter().all(|s| s.chars().count() <= HARD_LIMIT));
    }

    #[test]
    fn strips_markdown_emoji_links() {
        assert_eq!(speakable("**Hi** 😊 see https://x.y now").as_deref(), Some("Hi see now"));
        assert_eq!(speakable("😊 ✨"), None);
        assert_eq!(speakable("• ລາຄາ 3,500 ໂດລາ").as_deref(), Some("ລາຄາ 3,500 ໂດລາ"));
        assert_eq!(speakable("•"), None);
        assert_eq!(feed(&["✨\n", "Yes."]), vec!["Yes."]);
    }

    #[test]
    fn detects_script() {
        assert_eq!(script_lang("ສະບາຍດີ"), "lo");
        assert_eq!(script_lang("Hello ສະ"), "en");
        assert_eq!(script_lang("你好"), "zh");
        assert_eq!(script_lang("123"), "");
    }
}
