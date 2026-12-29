//! Lao speech to text with Gemini (cloud; the brain's Gemini key). The local
//! recognizer (Omnilingual 300M CTC) can't be told the language and writes
//! Lao speech in Thai or Latin letters (checked 2026-11-19), so speech goes
//! to Gemini when the user turns this on, and to the local model when Gemini
//! fails (no internet, quota, overloaded).
//!
//! Request: POST {base}/models/{model}:generateContent with the audio as
//! inline WAV and a short instruction; the text answer is the transcript.

use crate::brain::errors::{from_status, from_transport, BrainError};
use base64::Engine as _;
use serde_json::{json, Value};
use std::time::Duration;

pub const BASE: &str = "https://generativelanguage.googleapis.com/v1beta";
/// Tried in order: the next one when a model is overloaded, rate limited or gone.
pub const MODELS: &[&str] = &["gemini-3.8-flash", "gemini-2.5-flash", "gemini-3.5-flash-lite", "gemini-2.5-flash-lite"];
const TIMEOUT: Duration = Duration::from_secs(25);

const INSTRUCTION: &str = "Transcribe the speech in this audio exactly as spoken. The speaker talks Lao, \
Thai, English, or a mix. Write Lao in Lao script (never write Lao words in Thai script), Thai in Thai script, \
and English in Latin letters. Output only the transcript, with no notes or quotes. If there is no speech, output nothing.";

pub struct GeminiAsr {
    pub http: reqwest::Client,
    pub key: String,
    pub base: String,
}

impl GeminiAsr {
    pub fn new(http: reqwest::Client, key: String) -> Self {
        Self { http, key, base: BASE.into() }
    }

    /// 16 kHz mono samples to text. Blocking (call it off the async threads).
    pub fn transcribe(&self, samples: &[f32]) -> Result<String, BrainError> {
        let body = body(samples);
        let mut last = BrainError::Other("no Gemini model to try".into());
        for model in MODELS {
            match tauri::async_runtime::block_on(self.ask(model, &body)) {
                Ok(text) => return Ok(text),
                Err(e) if next_model(&e) => {
                    eprintln!("Gemini speech ({model}): {e}; trying the next model");
                    last = e;
                }
                Err(e) => return Err(e),
            }
        }
        Err(last)
    }

    async fn ask(&self, model: &str, body: &Value) -> Result<String, BrainError> {
        let url = format!("{}/models/{model}:generateContent", self.base.trim_end_matches('/'));
        let resp = self
            .http
            .post(&url)
            .header("x-goog-api-key", &self.key)
            .json(body)
            .timeout(TIMEOUT)
            .send()
            .await
            .map_err(|e| if e.is_timeout() { BrainError::Timeout(TIMEOUT.as_secs()) } else { from_transport(&e, &url) })?;
        let status = resp.status();
        let text = resp.text().await.map_err(|e| from_transport(&e, &url))?;
        if !status.is_success() {
            return Err(from_status(status.as_u16(), &text, model));
        }
        let v: Value = serde_json::from_str(&text).map_err(|_| BrainError::Other("Gemini answered something unreadable".into()))?;
        Ok(transcript(&v))
    }
}

fn next_model(e: &BrainError) -> bool {
    matches!(e, BrainError::ServerBusy(_) | BrainError::RateLimited(_) | BrainError::ModelNotFound(_) | BrainError::ModelRetired(_) | BrainError::Timeout(_))
}

/// Trim leading/trailing silence (keeping 100 ms padding) and gently boost
/// quiet mic recordings so STT stays accurate without clipping.
pub fn prepare_audio(samples: &[f32]) -> Vec<f32> {
    if samples.len() < 160 {
        return samples.to_vec();
    }
    const SILENCE: f32 = 0.008;
    let pad = (super::mic::RATE as usize) / 10; // 100 ms
    let first = samples.iter().position(|s| s.abs() >= SILENCE);
    let last = samples.iter().rposition(|s| s.abs() >= SILENCE);
    let slice = match (first, last) {
        (Some(a), Some(b)) => &samples[a.saturating_sub(pad)..(b + 1 + pad).min(samples.len())],
        _ => samples,
    };
    let peak = slice.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    if peak > 0.02 && peak < 0.6 {
        let gain = (0.85 / peak).min(8.0);
        slice.iter().map(|s| (s * gain).clamp(-1.0, 1.0)).collect()
    } else {
        slice.to_vec()
    }
}

fn body(samples: &[f32]) -> Value {
    let clean = prepare_audio(samples);
    let wav = base64::engine::general_purpose::STANDARD.encode(wav16k(&clean));
    json!({
        "contents": [{ "role": "user", "parts": [
            { "text": INSTRUCTION },
            { "inline_data": { "mime_type": "audio/wav", "data": wav } }
        ]}],
        "generationConfig": { "temperature": 0 }
    })
}

/// The text parts of the first answer, tidied (quotes or code fences some models add).
pub fn transcript(v: &Value) -> String {
    let parts = v.pointer("/candidates/0/content/parts").and_then(Value::as_array).cloned().unwrap_or_default();
    let text: String = parts
        .iter()
        .filter(|p| !p.get("thought").and_then(Value::as_bool).unwrap_or(false))
        .filter_map(|p| p.get("text").and_then(Value::as_str))
        .collect();
    let t = text.trim().trim_start_matches("```").trim_end_matches("```").trim();
    let t = t.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(t);
    lao_spacing(&t.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn is_lao(c: char) -> bool {
    ('\u{0E80}'..='\u{0EFF}').contains(&c)
}

/// Lao is written without spaces between words; models often put one after
/// every word. Drop spaces that sit between two Lao letters.
pub fn lao_spacing(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for (i, &c) in chars.iter().enumerate() {
        let between_lao = c == ' ' && i > 0 && i + 1 < chars.len() && is_lao(chars[i - 1]) && is_lao(chars[i + 1]);
        if !between_lao {
            out.push(c);
        }
    }
    out
}

/// 16 kHz mono f32 as a 16-bit WAV file.
pub fn wav16k(samples: &[f32]) -> Vec<u8> {
    let rate = super::mic::RATE;
    let data = (samples.len() * 2) as u32;
    let mut w = Vec::with_capacity(44 + data as usize);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes()); // PCM
    w.extend_from_slice(&1u16.to_le_bytes()); // mono
    w.extend_from_slice(&rate.to_le_bytes());
    w.extend_from_slice(&(rate * 2).to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        w.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brain::tests_e2e::{fake_server, fake_server_seq};

    fn asr(base: &str) -> GeminiAsr {
        GeminiAsr { http: reqwest::Client::new(), key: "k123".into(), base: base.into() }
    }

    fn answer(text: &str) -> String {
        json!({ "candidates": [{ "content": { "parts": [{ "text": text }] } }] }).to_string()
    }

    #[test]
    fn trims_silence_and_normalizes_quiet_audio() {
        let mut s = vec![0.0f32; 4000];
        s.extend(std::iter::repeat_n(0.1f32, 320));
        s.extend(std::iter::repeat_n(0.0f32, 4000));
        let out = prepare_audio(&s);
        assert!(out.len() < s.len(), "leading/trailing silence should be trimmed");
        let peak = out.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.7 && peak <= 1.0, "quiet audio should be boosted safely: {peak}");
    }

    #[test]
    fn sends_the_audio_as_wav_and_reads_the_words() {
        let (base, seen) = fake_server("200 OK", "application/json", &answer(" ສະບາຍດີ Black Cat\n"));
        assert_eq!(asr(&base).transcribe(&[0.0, 0.5, -0.5]).unwrap(), "ສະບາຍດີ Black Cat");
        let req = seen.lock().unwrap().clone();
        assert!(req.starts_with(&format!("POST /v1/models/{}:generateContent", MODELS[0])), "{req}");
        assert!(req.to_lowercase().contains("x-goog-api-key: k123"));
        let sent: Value = serde_json::from_str(&req[req.find("\r\n\r\n").unwrap() + 4..]).unwrap();
        assert!(sent["contents"][0]["parts"][0]["text"].as_str().unwrap().contains("Lao script"));
        assert_eq!(sent["contents"][0]["parts"][1]["inline_data"]["mime_type"], "audio/wav");
        let wav = base64::engine::general_purpose::STANDARD.decode(sent["contents"][0]["parts"][1]["inline_data"]["data"].as_str().unwrap()).unwrap();
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(wav.len(), 44 + 3 * 2);
    }

    #[test]
    fn an_overloaded_model_falls_through_to_the_next() {
        let busy = r#"{"error":{"code":503,"message":"This model is currently experiencing high demand.","status":"UNAVAILABLE"}}"#;
        let (base, seen) = fake_server_seq(&[("503 Service Unavailable", "application/json", busy), ("200 OK", "application/json", &answer("ຊ່ວຍເປີດເພງໃຫ້ແດ່"))]);
        assert_eq!(asr(&base).transcribe(&[0.1; 160]).unwrap(), "ຊ່ວຍເປີດເພງໃຫ້ແດ່");
        assert!(seen.lock().unwrap().contains(MODELS[1]));
    }

    #[test]
    fn a_bad_key_stops_at_once() {
        let bad = r#"{"error":{"code":400,"message":"API key not valid. Please pass a valid API key.","status":"INVALID_ARGUMENT"}}"#;
        let (base, _) = fake_server("400 Bad Request", "application/json", bad);
        assert!(matches!(asr(&base).transcribe(&[0.0; 10]), Err(BrainError::BadKey)));
    }

    #[test]
    fn transcripts_are_tidied() {
        let v = |parts: Value| json!({ "candidates": [{ "content": { "parts": parts } }] });
        assert_eq!(transcript(&v(json!([{ "text": "\"ສະບາຍດີ\"" }]))), "ສະບາຍດີ");
        assert_eq!(transcript(&v(json!([{ "text": "hmm", "thought": true }, { "text": "ok  then\n" }]))), "ok then");
        assert_eq!(transcript(&json!({})), "");
        assert_eq!(transcript(&v(json!([{ "text": "ຊ່ວຍ ເປີດ ເພງ ໃຫ້ ແດ່" }]))), "ຊ່ວຍເປີດເພງໃຫ້ແດ່");
    }

    #[test]
    fn spaces_stay_around_other_words_and_punctuation() {
        assert_eq!(lao_spacing("ສະບາຍດີ ວິວ, ມື້ ນີ້ ເປັນ ແນວໃດ?"), "ສະບາຍດີວິວ, ມື້ນີ້ເປັນແນວໃດ?");
        assert_eq!(lao_spacing("ລົດ Vios ຄວນ ປ່ຽນ"), "ລົດ Vios ຄວນປ່ຽນ");
        assert_eq!(lao_spacing("hello world"), "hello world");
    }
}
