//! Minimal Server-Sent Events parser, fed raw bytes as they arrive.

#[derive(Debug, PartialEq, Eq)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

#[derive(Default)]
pub struct SseParser {
    buf: Vec<u8>,
    event: Option<String>,
    data: Vec<String>,
}

impl SseParser {
    /// Feed bytes; returns every event completed by them.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<SseEvent> {
        self.buf.extend_from_slice(bytes);
        let mut out = Vec::new();
        // Split on '\n' only: a multi-byte UTF-8 char never contains that byte.
        while let Some(pos) = self.buf.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\n', '\r']);
            if line.is_empty() {
                if !self.data.is_empty() {
                    out.push(SseEvent {
                        event: self.event.take(),
                        data: self.data.join("\n"),
                    });
                    self.data.clear();
                }
                self.event = None;
            } else if let Some(v) = line.strip_prefix("data:") {
                self.data.push(v.strip_prefix(' ').unwrap_or(v).to_string());
            } else if let Some(v) = line.strip_prefix("event:") {
                self.event = Some(v.trim().to_string());
            } // comments (":...") and other fields are ignored
        }
        out
    }

    /// Flush a final event if the stream ended without a blank line.
    pub fn finish(&mut self) -> Option<SseEvent> {
        if self.data.is_empty() {
            return None;
        }
        Some(SseEvent {
            event: self.event.take(),
            data: std::mem::take(&mut self.data).join("\n"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_events_split_across_chunks() {
        let mut p = SseParser::default();
        assert!(p.push(b"event: content_block_delta\r\nda").is_empty());
        let evs = p.push(b"ta: {\"x\":1}\r\n\r\ndata: [DONE]\n\n");
        assert_eq!(
            evs,
            vec![
                SseEvent { event: Some("content_block_delta".into()), data: "{\"x\":1}".into() },
                SseEvent { event: None, data: "[DONE]".into() },
            ]
        );
    }

    #[test]
    fn keeps_multibyte_text_intact_across_chunks() {
        let mut p = SseParser::default();
        let full = "data: ສະບາຍດີ\n\n".as_bytes();
        let (a, b) = full.split_at(9); // splits inside a Lao character
        assert!(p.push(a).is_empty());
        assert_eq!(p.push(b)[0].data, "ສະບາຍດີ");
    }
}
