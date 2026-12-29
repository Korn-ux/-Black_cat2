//! How long each reply took, to find what makes her slow.
//!
//! One JSON line per reply in `timing.jsonl` (app data folder), newest last,
//! trimmed to the newest lines past `MAX_BYTES`. Nothing leaves the computer and
//! no message text is written: only sizes, counts and milliseconds.

use super::ChatRequest;
use serde::Serialize;
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;

/// Keep the log small: past this, only the newest lines stay.
const MAX_BYTES: usize = 256 * 1024;

/// One request to the model (a reply with tools has several).
#[derive(Serialize, Default, Clone, Debug, PartialEq)]
pub struct Round {
    /// Plan CLIs: process start to its first output line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub startup_ms: Option<u64>,
    /// Request sent to the first visible text of this round.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_text_ms: Option<u64>,
    /// Request sent to the model's full answer.
    pub model_ms: u64,
    /// Tools run after this answer, and how long they took (approval included).
    pub tools: usize,
    pub tools_ms: u64,
}

#[derive(Serialize, Debug)]
pub struct Record {
    pub time: String,
    pub provider: String,
    pub model: String,
    /// Characters sent in the first request: instructions + tools + history.
    pub prompt_chars: usize,
    pub history_msgs: usize,
    pub tools_offered: usize,
    pub total_ms: u64,
    /// Message sent to the first visible text of the reply.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_text_ms: Option<u64>,
    pub rounds: Vec<Round>,
    /// "ok", "stopped", "error", …
    pub outcome: String,
}

struct RoundClock {
    start: Instant,
    first: Option<Instant>,
    model_end: Option<Instant>,
}

/// Times one reply. Every method takes `&self`, so the streaming callback can
/// hold it while the reply loop goes on.
pub struct Clock {
    start: Instant,
    first: Mutex<Option<Instant>>,
    round: Mutex<RoundClock>,
    rounds: Mutex<Vec<Round>>,
}

fn ms(from: Instant, to: Instant) -> u64 {
    to.saturating_duration_since(from).as_millis() as u64
}

impl Default for Clock {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            start: now,
            first: Mutex::new(None),
            round: Mutex::new(RoundClock { start: now, first: None, model_end: None }),
            rounds: Mutex::new(Vec::new()),
        }
    }
}

impl Clock {
    /// A request is about to go out.
    pub fn round_start(&self) {
        if let Ok(mut r) = self.round.lock() {
            *r = RoundClock { start: Instant::now(), first: None, model_end: None };
        }
    }

    /// Visible reply text arrived.
    pub fn text(&self) {
        let now = Instant::now();
        if let Ok(mut r) = self.round.lock() {
            r.first.get_or_insert(now);
        }
        if let Ok(mut f) = self.first.lock() {
            f.get_or_insert(now);
        }
    }

    /// The model's answer for this round is complete.
    pub fn model_done(&self, startup_ms: Option<u64>) {
        let now = Instant::now();
        let Ok(mut r) = self.round.lock() else { return };
        r.model_end = Some(now);
        let round = Round {
            startup_ms,
            first_text_ms: r.first.map(|f| ms(r.start, f)),
            model_ms: ms(r.start, now),
            tools: 0,
            tools_ms: 0,
        };
        if let Ok(mut all) = self.rounds.lock() {
            all.push(round);
        }
    }

    /// `n` tools ran after the last answer.
    pub fn tools_done(&self, n: usize) {
        let now = Instant::now();
        let end = self.round.lock().ok().and_then(|r| r.model_end);
        if let (Some(end), Ok(mut all)) = (end, self.rounds.lock()) {
            if let Some(last) = all.last_mut() {
                last.tools = n;
                last.tools_ms = ms(end, now);
            }
        }
    }

    pub fn finish(&self, base: Record) -> Record {
        let now = Instant::now();
        Record {
            total_ms: ms(self.start, now),
            first_text_ms: self.first.lock().ok().and_then(|f| f.map(|f| ms(self.start, f))),
            rounds: self.rounds.lock().map(|r| r.clone()).unwrap_or_default(),
            ..base
        }
    }
}

impl Record {
    /// What is known before the first request; `Clock::finish` fills the times.
    pub fn new(time: &str, provider: &str, model: &str, req: &ChatRequest) -> Self {
        Self {
            time: time.into(),
            provider: provider.into(),
            model: model.into(),
            prompt_chars: prompt_chars(req),
            // The last message is the new one, not history.
            history_msgs: req.messages.len().saturating_sub(1),
            tools_offered: req.tools.len(),
            total_ms: 0,
            first_text_ms: None,
            rounds: Vec::new(),
            outcome: String::new(),
        }
    }
}

/// Finish the record with `outcome` and add it to the log in the app data folder.
pub fn save(app: &tauri::AppHandle, clock: &Clock, base: &Record, outcome: &str) {
    use tauri::Manager;
    // Errors can be long: their kind is enough here.
    let outcome: String = outcome.chars().take(120).collect();
    let rec = clock.finish(Record { outcome, ..clone_base(base) });
    match app.path().app_data_dir() {
        Ok(dir) => append(&dir, &rec),
        Err(e) => eprintln!("timing log not written: {e}"),
    }
}

fn clone_base(b: &Record) -> Record {
    Record {
        time: b.time.clone(),
        provider: b.provider.clone(),
        model: b.model.clone(),
        prompt_chars: b.prompt_chars,
        history_msgs: b.history_msgs,
        tools_offered: b.tools_offered,
        total_ms: 0,
        first_text_ms: None,
        rounds: Vec::new(),
        outcome: String::new(),
    }
}

/// Characters the model reads in one request (a rough size of the prompt).
pub fn prompt_chars(req: &ChatRequest) -> usize {
    let tools: usize = req.tools.iter().map(|t| t.name.len() + t.description.len() + t.schema.to_string().len()).sum();
    let msgs: usize = req.messages.iter().map(|m| m.content.chars().count()).sum();
    req.system_stable.chars().count() + req.system_memory.chars().count() + tools + msgs
}

/// The newest whole lines of `log` that fit in `max` bytes.
fn keep_tail(log: &str, max: usize) -> &str {
    if log.len() <= max {
        return log;
    }
    let cut = log.len() - max;
    match log[cut..].find('\n') {
        Some(i) => &log[cut + i + 1..],
        None => "",
    }
}

/// Add one record to `timing.jsonl` in `dir`.
pub fn append(dir: &Path, rec: &Record) {
    let Ok(line) = serde_json::to_string(rec) else { return };
    let path = dir.join("timing.jsonl");
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut all = format!("{old}{line}\n");
    if all.len() > MAX_BYTES {
        all = keep_tail(&all, MAX_BYTES).to_string();
    }
    if let Err(e) = std::fs::write(&path, all) {
        eprintln!("timing log not written: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Record {
        Record {
            time: "t".into(),
            provider: "p".into(),
            model: "m".into(),
            prompt_chars: 0,
            history_msgs: 0,
            tools_offered: 0,
            total_ms: 0,
            first_text_ms: None,
            rounds: Vec::new(),
            outcome: "ok".into(),
        }
    }

    #[test]
    fn rounds_and_tools_are_recorded_in_order() {
        let c = Clock::default();
        c.round_start();
        c.model_done(Some(5));
        c.tools_done(2);
        c.round_start();
        c.text();
        c.text();
        c.model_done(None);
        let r = c.finish(base());
        assert_eq!(r.rounds.len(), 2);
        assert_eq!((r.rounds[0].tools, r.rounds[0].startup_ms), (2, Some(5)));
        assert_eq!(r.rounds[0].first_text_ms, None);
        assert!(r.rounds[1].first_text_ms.is_some());
        assert_eq!(r.rounds[1].tools, 0);
        assert!(r.first_text_ms.is_some());
    }

    #[test]
    fn tools_before_any_answer_are_ignored() {
        let c = Clock::default();
        c.tools_done(3);
        assert!(c.finish(base()).rounds.is_empty());
    }

    #[test]
    fn the_log_keeps_the_newest_whole_lines() {
        let log = "aaaa\nbbbb\ncccc\n";
        assert_eq!(keep_tail(log, 100), log);
        assert_eq!(keep_tail(log, 7), "cccc\n");
        assert_eq!(keep_tail(log, 11), "bbbb\ncccc\n");
    }

    #[test]
    fn append_writes_one_json_line_without_text() {
        let dir = std::env::temp_dir().join(format!("blackcat-timing-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        append(&dir, &base());
        append(&dir, &base());
        let got = std::fs::read_to_string(dir.join("timing.jsonl")).unwrap();
        assert_eq!(got.lines().count(), 2);
        assert!(got.lines().all(|l| serde_json::from_str::<serde_json::Value>(l).is_ok()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
