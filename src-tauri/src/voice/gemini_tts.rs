//! Lao voice: Gemini TTS through the Interactions API (cloud; uses the same
//! Gemini key as the brain). No offline Lao voice exists, so when this fails
//! Lao sentences stay as text in the bubble.
//!
//! Request: POST {base}/interactions with `stream: true` and `response_format`
//! audio/l16. The answer is Server-Sent Events; each `step.delta` event whose
//! `delta.type` is "audio" carries base64 headerless 16-bit LE mono PCM at
//! 24 kHz in `delta.data` (~40 ms per event). Measured from Laos: the first
//! audio comes ~4.4 s after the request whatever the length or model, so
//! the speaker asks for later sentences ahead of time (`parallel`).

use super::engines::{Audio, Tts};
use super::sentences::script_lang;
use crate::brain::errors::{from_status, from_transport, BrainError};
use crate::brain::sse::{SseEvent, SseParser};
use anyhow::{anyhow, Result};
use base64::Engine as _;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const BASE: &str = "https://generativelanguage.googleapis.com/v1beta";
pub const RATE: u32 = 24_000;
pub const DEFAULT_MODEL: &str = "gemini-3.8-flash-lite-tts";
pub const DEFAULT_VOICE: &str = "Leda";
/// How she sounds (sent as the speech style; the model reads it, not says it).
const STYLE: &str = "a lively, quick-witted young woman teasing her family warmly, natural Lao from Vientiane";
/// After a failure, skip Lao for this long instead of failing every sentence.
const BACKOFF: Duration = Duration::from_secs(30);
/// Hand audio to the speaker in pieces of at least 0.25 s (not 40 ms ones).
const PIECE_BYTES: usize = RATE as usize / 4 * 2;

/// Prefix of synth errors that the voice state turns into a `lao_voice`
/// error event; the rest is a `BrainError` kind the UI explains in Lao.
pub const ERR_PREFIX: &str = "lao_voice:";

pub struct GeminiTts {
    pub http: reqwest::Client,
    pub key: String,
    pub base: String,
    pub model: String,
    pub voice: String,
    failed_at: Mutex<Option<Instant>>,
}

impl GeminiTts {
    pub fn new(http: reqwest::Client, key: String, model: &str, voice: &str) -> Self {
        Self {
            http,
            key,
            base: BASE.into(),
            model: if model.trim().is_empty() { DEFAULT_MODEL.into() } else { model.trim().into() },
            voice: if voice.trim().is_empty() { DEFAULT_VOICE.into() } else { voice.trim().into() },
            failed_at: Mutex::new(None),
        }
    }

    fn body(&self, text: &str) -> Value {
        json!({
            "model": self.model,
            "input": [{
                "type": "user_input",
                "content": [{
                    "type": "text",
                    "text": text,
                    "annotations": [{ "type": "speech_metadata", "style": STYLE }],
                }],
            }],
            "response_format": { "type": "audio", "mime_type": "audio/l16", "sample_rate": RATE },
            "generation_config": { "speech_config": [{ "voice": self.voice }] },
            "stream": true,
        })
    }

    fn backing_off(&self) -> bool {
        self.failed_at.lock().unwrap().is_some_and(|t| t.elapsed() < BACKOFF)
    }

    /// Stream one sentence; `sink` gets ≥0.25 s pieces and returns false to stop.
    /// Retries once on transient errors before any audio has been handed to `sink`.
    fn stream(&self, text: &str, sink: &mut dyn FnMut(Audio) -> bool) -> std::result::Result<(), BrainError> {
        let mut tries = 0usize;
        loop {
            let mut emitted = false;
            let mut wrapped = |a: Audio| {
                emitted = true;
                sink(a)
            };
            match self.stream_once(text, &mut wrapped) {
                Ok(()) => return Ok(()),
                Err(e) if !emitted && tries == 0 && is_retryable_tts(&e) => {
                    eprintln!("Gemini TTS transient error: {e}; retrying once in 1.5s");
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(1500));
                }
                Err(e) => return Err(e),
            }
        }
    }

    fn stream_once(&self, text: &str, sink: &mut dyn FnMut(Audio) -> bool) -> std::result::Result<(), BrainError> {
        use futures_util::StreamExt;
        let url = format!("{}/interactions", self.base.trim_end_matches('/'));
        tauri::async_runtime::block_on(async {
            let resp = self
                .http
                .post(&url)
                .header("x-goog-api-key", &self.key)
                .json(&self.body(text))
                .timeout(Duration::from_secs(45))
                .send()
                .await
                .map_err(|e| if e.is_timeout() { BrainError::Timeout(45) } else { from_transport(&e, &url) })?;
            let status = resp.status();
            if !status.is_success() {
                let body = resp.text().await.unwrap_or_default();
                return Err(from_status(status.as_u16(), &body, &self.model));
            }
            let mut parser = SseParser::default();
            let mut pcm = Pcm::default();
            let mut bytes = resp.bytes_stream();
            let chunk_limit = Duration::from_secs(25);
            while let Some(chunk) = tokio::time::timeout(chunk_limit, bytes.next())
                .await
                .map_err(|_| BrainError::Timeout(chunk_limit.as_secs()))?
            {
                let chunk = chunk.map_err(|e| from_transport(&e, &url))?;
                for ev in parser.push(&chunk) {
                    if !pcm.take(&ev, &self.model, sink)? {
                        return Ok(());
                    }
                }
            }
            if let Some(ev) = parser.finish() {
                pcm.take(&ev, &self.model, sink)?;
            }
            pcm.finish(sink)
        })
    }
}

fn is_retryable_tts(e: &BrainError) -> bool {
    matches!(e, BrainError::ServerBusy(_) | BrainError::Timeout(_) | BrainError::Offline)
}

/// Collects audio from stream events and hands it on in pieces.
#[derive(Default)]
struct Pcm {
    buf: Vec<u8>,
    any: bool,
}

impl Pcm {
    /// Handle one event. Ok(false) = the sink asked to stop.
    fn take(&mut self, ev: &SseEvent, model: &str, sink: &mut dyn FnMut(Audio) -> bool) -> std::result::Result<bool, BrainError> {
        let Ok(v) = serde_json::from_str::<Value>(&ev.data) else { return Ok(true) };
        if let Some(e) = stream_error(ev, &v, model) {
            return Err(e);
        }
        if let Some(bytes) = delta_audio(&v) {
            self.any = true;
            self.buf.extend(bytes);
            if self.buf.len() >= PIECE_BYTES {
                let n = self.buf.len() & !1;
                let samples = pcm16(&self.buf[..n]);
                self.buf.drain(..n);
                return Ok(sink(Audio { samples, rate: RATE }));
            }
        }
        Ok(true)
    }

    fn finish(mut self, sink: &mut dyn FnMut(Audio) -> bool) -> std::result::Result<(), BrainError> {
        if !self.any {
            return Err(BrainError::Other("no audio in the answer".into()));
        }
        let n = self.buf.len() & !1;
        if n > 0 {
            sink(Audio { samples: pcm16(&self.buf[..n]), rate: RATE });
            self.buf.clear();
        }
        Ok(())
    }
}

/// The PCM bytes of a `step.delta` audio event.
fn delta_audio(v: &Value) -> Option<Vec<u8>> {
    if v.get("event_type").and_then(Value::as_str) != Some("step.delta") {
        return None;
    }
    let d = v.get("delta")?;
    if d.get("type").and_then(Value::as_str) != Some("audio") {
        return None;
    }
    base64::engine::general_purpose::STANDARD.decode(d.get("data")?.as_str()?).ok()
}

/// An error reported inside the stream (an `error` event, or a failed status).
fn stream_error(ev: &SseEvent, v: &Value, model: &str) -> Option<BrainError> {
    let kind = v.get("event_type").and_then(Value::as_str).or(ev.event.as_deref()).unwrap_or("");
    let failed = v.get("status").and_then(Value::as_str) == Some("failed");
    if kind != "error" && !failed {
        return None;
    }
    let err = v.get("error").unwrap_or(v);
    let code = err.get("code").and_then(Value::as_u64).unwrap_or(500) as u16;
    Some(from_status(code, &err.to_string(), model))
}

/// 16-bit little-endian PCM → f32 samples.
pub fn pcm16(bytes: &[u8]) -> Vec<f32> {
    bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect()
}

/// Short name of a failure for the UI (matches the BrainError serde kinds).
pub(crate) fn kind(e: &BrainError) -> &'static str {
    match e {
        BrainError::Offline | BrainError::Timeout(_) => "offline",
        BrainError::BadKey | BrainError::MissingKey => "bad_key",
        BrainError::Quota(_) => "quota",
        BrainError::RateLimited(_) => "rate_limited",
        BrainError::ModelNotFound(_) | BrainError::ModelRetired(_) | BrainError::ModelCantChat(_) => "model",
        BrainError::ServerBusy(_) => "busy",
        BrainError::RegionBlocked => "region_blocked",
        _ => "other",
    }
}

impl Tts for GeminiTts {
    fn can_say(&self, _text: &str) -> bool {
        !self.backing_off()
    }

    fn synth(&self, text: &str) -> Result<Audio> {
        let mut samples = Vec::new();
        self.synth_stream(text, &mut |a| {
            samples.extend(a.samples);
            true
        })?;
        Ok(Audio { samples, rate: RATE })
    }

    fn synth_stream(&self, text: &str, sink: &mut dyn FnMut(Audio) -> bool) -> Result<()> {
        match self.stream(text, sink) {
            Ok(()) => {
                *self.failed_at.lock().unwrap() = None;
                Ok(())
            }
            Err(e) => {
                eprintln!("Gemini TTS: {e}");
                *self.failed_at.lock().unwrap() = Some(Instant::now());
                Err(anyhow!("{ERR_PREFIX}{}", kind(&e)))
            }
        }
    }

    fn parallel(&self, _text: &str) -> bool {
        true
    }
}

/// Lao sentences go to the Lao voice (when there is one); everything else,
/// and Lao when there is no Lao voice, goes to the main voice.
pub struct MixedTts {
    pub lao: Option<Arc<dyn Tts>>,
    pub main: Option<Arc<dyn Tts>>,
}

impl MixedTts {
    fn pick(&self, text: &str) -> Option<&Arc<dyn Tts>> {
        if script_lang(text) == "lo" {
            if let Some(l) = &self.lao {
                return Some(l);
            }
        }
        self.main.as_ref()
    }
}

impl Tts for MixedTts {
    fn can_say(&self, text: &str) -> bool {
        self.pick(text).is_some_and(|t| t.can_say(text))
    }

    fn synth(&self, text: &str) -> Result<Audio> {
        self.pick(text).ok_or_else(|| anyhow!("no voice"))?.synth(text)
    }

    fn synth_stream(&self, text: &str, sink: &mut dyn FnMut(Audio) -> bool) -> Result<()> {
        self.pick(text).ok_or_else(|| anyhow!("no voice"))?.synth_stream(text, sink)
    }

    fn parallel(&self, text: &str) -> bool {
        self.pick(text).is_some_and(|t| t.parallel(text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brain::tests_e2e::fake_server;
    use std::sync::Arc;

    fn tts(base: &str) -> GeminiTts {
        let mut t = GeminiTts::new(reqwest::Client::new(), "k123".into(), "", "");
        t.base = base.trim_end_matches("/v1").into();
        t
    }

    /// An SSE body shaped like the real one (captured 2026-11-18).
    fn sse(deltas: &[Vec<i16>]) -> String {
        let mut out = String::from(
            "event: interaction.created\ndata: {\"interaction\":{\"id\":\"x\"},\"event_type\":\"interaction.created\"}\n\n\
             event: step.start\ndata: {\"index\":0,\"step\":{\"type\":\"model_output\"},\"event_type\":\"step.start\"}\n\n",
        );
        for d in deltas {
            let pcm: Vec<u8> = d.iter().flat_map(|s| s.to_le_bytes()).collect();
            let data = base64::engine::general_purpose::STANDARD.encode(&pcm);
            out += &format!(
                "event: step.delta\ndata: {{\"index\":0,\"delta\":{{\"mime_type\":\"audio/l16\",\"data\":\"{data}\",\"channels\":1,\"sample_rate\":24000,\"type\":\"audio\"}},\"event_type\":\"step.delta\"}}\n\n"
            );
        }
        out
    }

    #[test]
    fn sends_text_voice_and_pcm_format_and_reads_audio() {
        let (base, seen) = fake_server("200 OK", "text/event-stream", &sse(&[vec![1000, -1000], vec![0]]));
        let t = tts(&base);
        let audio = t.synth("ສະບາຍດີ").unwrap();
        assert_eq!(audio.rate, 24_000);
        assert_eq!(audio.samples.len(), 3);
        assert!((audio.samples[0] - 1000.0 / 32768.0).abs() < 1e-6);

        let req = seen.lock().unwrap().clone();
        assert!(req.starts_with("POST /interactions"), "{req}");
        assert!(req.to_lowercase().contains("x-goog-api-key: k123"));
        let json_start = req.find("\r\n\r\n").unwrap() + 4;
        let sent: Value = serde_json::from_str(&req[json_start..]).unwrap();
        assert_eq!(sent["model"], DEFAULT_MODEL);
        assert_eq!(sent["input"][0]["content"][0]["text"], "ສະບາຍດີ");
        assert_eq!(sent["response_format"]["mime_type"], "audio/l16");
        assert_eq!(sent["generation_config"]["speech_config"][0]["voice"], DEFAULT_VOICE);
        assert_eq!(sent["stream"], true);
    }

    #[test]
    fn tiny_deltas_are_handed_on_in_quarter_seconds() {
        // 30 deltas of 40 ms (960 samples) = 1.2 s.
        let deltas: Vec<Vec<i16>> = (0..30).map(|_| vec![7; 960]).collect();
        let (base, _) = fake_server("200 OK", "text/event-stream", &sse(&deltas));
        let mut pieces = Vec::new();
        tts(&base)
            .synth_stream("ກ", &mut |a| {
                pieces.push(a.samples.len());
                true
            })
            .unwrap();
        assert_eq!(pieces.iter().sum::<usize>(), 30 * 960);
        assert!(pieces[..pieces.len() - 1].iter().all(|&n| n >= 6000), "{pieces:?}");
        assert!(pieces.len() <= 5, "{pieces:?}");
    }

    #[test]
    fn sink_can_stop_the_stream() {
        let deltas: Vec<Vec<i16>> = (0..30).map(|_| vec![7; 960]).collect();
        let (base, _) = fake_server("200 OK", "text/event-stream", &sse(&deltas));
        let mut calls = 0;
        tts(&base)
            .synth_stream("ກ", &mut |_| {
                calls += 1;
                false
            })
            .unwrap();
        assert_eq!(calls, 1);
    }

    #[test]
    fn errors_inside_the_stream_and_empty_answers_fail() {
        let body = "event: error\ndata: {\"event_type\":\"error\",\"error\":{\"code\":429,\"message\":\"Resource exhausted\"}}\n\n";
        let (base, _) = fake_server("200 OK", "text/event-stream", body);
        assert_eq!(tts(&base).synth("ກ").unwrap_err().to_string(), "lao_voice:rate_limited");
        let (base, _) = fake_server("200 OK", "text/event-stream", &sse(&[]));
        assert_eq!(tts(&base).synth("ກ").unwrap_err().to_string(), "lao_voice:other");
    }

    #[test]
    fn failures_have_plain_kinds_and_back_off() {
        let (base, _) = fake_server("401 Unauthorized", "application/json", r#"{"error":{"message":"bad key"}}"#);
        let t = tts(&base);
        assert!(t.can_say("ສະບາຍດີ"));
        let err = t.synth("ສະບາຍດີ").unwrap_err().to_string();
        assert_eq!(err, "lao_voice:bad_key");
        // Don't hammer a failing service sentence after sentence.
        assert!(!t.can_say("ສະບາຍດີ"));

        let (base, _) = fake_server("429 Too Many Requests", "application/json", r#"{"error":{"message":"slow down"}}"#);
        assert_eq!(tts(&base).synth("ກ").unwrap_err().to_string(), "lao_voice:rate_limited");

        // Nothing listening: no internet (not a local server).
        let t = tts("https://no-such-host.invalid");
        assert_eq!(t.synth("ກ").unwrap_err().to_string(), "lao_voice:offline");
    }

    #[test]
    fn audio_only_from_audio_deltas() {
        assert!(delta_audio(&json!({ "event_type": "step.start", "delta": { "type": "audio", "data": "AAA=" } })).is_none());
        assert!(delta_audio(&json!({ "event_type": "step.delta", "delta": { "type": "text", "data": "AAA=" } })).is_none());
        assert_eq!(delta_audio(&json!({ "event_type": "step.delta", "delta": { "type": "audio", "data": "AACA" } })), Some(vec![0, 0, 0x80]));
        assert_eq!(pcm16(&[0, 0x80]), vec![-1.0]);
    }

    /// Real Gemini TTS with the brain's stored Gemini key: one Lao sentence,
    /// saved to %TEMP%\black-cat-lao.wav to listen to.
    /// `cargo test --lib real_gemini_tts -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_gemini_tts() {
        let key = crate::brain::secrets::get("gemini").expect("save a Gemini key in Settings → Brain first");
        let t = GeminiTts::new(reqwest::Client::new(), key, "", "");
        let start = Instant::now();
        let audio = t.synth("ສະບາຍດີ! ຂ້ອຍແມ່ນ Black Cat ເອງ, ຍິນດີທີ່ໄດ້ລົມກັນເດີ້.").unwrap();
        let secs = audio.samples.len() as f32 / audio.rate as f32;
        println!("{secs:.2} s of audio in {:?}", start.elapsed());
        assert!(secs > 1.0, "{secs}");
        let path = std::env::temp_dir().join("black-cat-lao.wav");
        let mut wav = Vec::new();
        let data_len = (audio.samples.len() * 2) as u32;
        for (tag, v) in [(b"RIFF", 36 + data_len)] {
            wav.extend_from_slice(tag);
            wav.extend_from_slice(&v.to_le_bytes());
        }
        wav.extend_from_slice(b"WAVEfmt ");
        for v in [16u32] {
            wav.extend_from_slice(&v.to_le_bytes());
        }
        for v in [1u16, 1] {
            wav.extend_from_slice(&v.to_le_bytes());
        }
        for v in [RATE, RATE * 2] {
            wav.extend_from_slice(&v.to_le_bytes());
        }
        for v in [2u16, 16] {
            wav.extend_from_slice(&v.to_le_bytes());
        }
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_len.to_le_bytes());
        for s in &audio.samples {
            wav.extend_from_slice(&((s * 32767.0) as i16).to_le_bytes());
        }
        std::fs::write(&path, wav).unwrap();
        println!("saved {}", path.display());
    }

    /// Time to first streamed audio, cold then warm, for both TTS models.
    /// `cargo test --lib real_gemini_tts_latency -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_gemini_tts_latency() {
        let key = crate::brain::secrets::get("gemini").unwrap();
        let http = reqwest::Client::new();
        for model in ["gemini-3.8-flash-lite-tts", "gemini-3.8-flash-tts"] {
            let t = GeminiTts::new(http.clone(), key.clone(), model, "");
            for (i, text) in ["ສະບາຍດີ.", "ມື້ນີ້ອາກາດດີແທ້ເດີ້, ອອກໄປຍ່າງຫຼິ້ນບໍ່?"].iter().enumerate() {
                let body = t.body(text);
                tauri::async_runtime::block_on(async {
                    use futures_util::StreamExt;
                    let start = Instant::now();
                    let resp = t.http.post(format!("{BASE}/interactions")).header("x-goog-api-key", &t.key).json(&body).send().await.unwrap();
                    let status = resp.status();
                    let mut s = resp.bytes_stream();
                    let mut first = None;
                    while let Some(c) = s.next().await {
                        if first.is_none() && String::from_utf8_lossy(&c.unwrap()).contains("\"audio\"") {
                            first = Some(start.elapsed());
                        }
                    }
                    println!("{model} #{i} ({} chars) HTTP {status}: first audio {first:?}, done {:?}", text.chars().count(), start.elapsed());
                });
            }
        }
    }

    struct Fake(&'static str, bool);
    impl Tts for Fake {
        fn can_say(&self, _: &str) -> bool {
            self.1
        }
        fn synth(&self, _: &str) -> Result<Audio> {
            Ok(Audio { samples: vec![], rate: if self.0 == "lao" { 1 } else { 2 } })
        }
    }

    #[test]
    fn mixed_routes_lao_to_the_lao_voice() {
        let m = MixedTts { lao: Some(Arc::new(Fake("lao", true))), main: Some(Arc::new(Fake("en", false))) };
        assert_eq!(m.synth("ສະບາຍດີ ເດີ້").unwrap().rate, 1);
        assert_eq!(m.synth("Hello there").unwrap().rate, 2);
        assert!(m.can_say("ສະບາຍດີ"));
        assert!(!m.can_say("Hello")); // the English voice says no here
        // No Lao voice: Lao falls to the main voice, which decides.
        let m = MixedTts { lao: None, main: Some(Arc::new(Fake("en", false))) };
        assert!(!m.can_say("ສະບາຍດີ"));
        let m = MixedTts { lao: None, main: None };
        assert!(!m.can_say("Hello"));
    }
}
