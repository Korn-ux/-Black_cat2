//! Turning what the user said into text: Gemini when "Lao speech: Gemini" is
//! on and a Gemini key is saved (the local model writes Lao in Thai or Latin
//! letters), the local recognizer otherwise and whenever Gemini fails.

use super::gemini_asr::GeminiAsr;
use super::{emit_error, models, VoiceState};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::AppHandle;

/// After Gemini fails, use the local model for this long (no 25 s wait per sentence when offline).
const BACKOFF: Duration = Duration::from_secs(20);
static FAILED_AT: Mutex<Option<Instant>> = Mutex::new(None);

impl VoiceState {
    /// Gemini hears the user (setting on and a key saved).
    fn gemini_key(&self) -> Option<String> {
        (self.settings().lao_asr == "gemini").then(|| crate::brain::secrets::get("gemini")).flatten()
    }

    /// Something can turn speech into text: the local model, or Gemini.
    pub(super) fn can_hear(&self) -> bool {
        let s = self.settings();
        models::find(&s.asr_model).is_some_and(|e| models::is_installed(&self.root, e)) || self.gemini_key().is_some()
    }

    /// Load the local model ahead of time, unless Gemini does the hearing.
    pub(super) fn warm_up(&self) {
        if self.gemini_key().is_none() {
            let _ = self.asr();
        }
    }

    /// What was said, as text. Blocking: call it off the async threads.
    pub(super) fn transcribe(&self, app: &AppHandle, samples: &[f32]) -> anyhow::Result<String> {
        let backing_off = FAILED_AT.lock().unwrap().is_some_and(|t| t.elapsed() < BACKOFF);
        if let (Some(key), false) = (self.gemini_key(), backing_off) {
            match GeminiAsr::new(self.http.clone(), key).transcribe(samples) {
                Ok(text) => {
                    *FAILED_AT.lock().unwrap() = None;
                    return Ok(text);
                }
                Err(e) => {
                    eprintln!("Gemini speech: {e}; using the local model");
                    let has_local = {
                        let s = self.settings();
                        models::find(&s.asr_model).is_some_and(|m| models::is_installed(&self.root, m))
                    };
                    if has_local {
                        *FAILED_AT.lock().unwrap() = Some(Instant::now());
                    }
                    emit_error(app, "lao_asr", super::gemini_tts::kind(&e));
                }
            }
        }
        self.asr().map(|a| a.transcribe(samples))
    }
}

#[cfg(test)]
mod tests {
    use crate::voice::engines::{Asr, Tts};
    use crate::voice::{gemini_asr::GeminiAsr, gemini_tts::GeminiTts, mic, models, sentences};

    /// Lao speech made by Gemini TTS (stored Gemini key), heard by the local
    /// model and by Gemini. Each line: what was said, then what each heard.
    /// `cargo test --lib real_lao_hearing -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_lao_hearing() {
        let key = crate::brain::secrets::get("gemini").expect("save a Gemini key in Settings → Brain first");
        let http = reqwest::Client::new();
        let tts = GeminiTts::new(http.clone(), key.clone(), "", "");
        let gemini = GeminiAsr::new(http, key);
        let root = std::path::PathBuf::from(std::env::var("APPDATA").unwrap()).join("com.blackcat.app").join("models");
        let e = models::find("omnilingual-300m").unwrap();
        let local = Asr::load(e, &models::model_dir(&root, e), "").unwrap();
        for (n, said) in ["ສະບາຍດີ Black Cat, ມື້ນີ້ເຈົ້າເປັນແນວໃດ?", "ຊ່ວຍເປີດເພງໃຫ້ແດ່", "ລົດ Vios ຄວນປ່ຽນນ້ຳມັນເຄື່ອງເມື່ອໃດ?"].iter().enumerate() {
            // The clip from an earlier run (16 kHz f32), else a new one from Gemini TTS.
            let saved = std::env::temp_dir().join(format!("black-cat-lao-{n}.f32"));
            let pcm: Vec<f32> = match std::fs::read(&saved) {
                Ok(raw) => raw.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect(),
                Err(_) => {
                    let audio = tts.synth(said).unwrap();
                    let pcm = mic::resample(&audio.samples, audio.rate, mic::RATE);
                    let _ = std::fs::write(&saved, pcm.iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<u8>>());
                    pcm
                }
            };
            let heard = local.transcribe(&pcm);
            println!("said:   {said}\nlocal:  {heard} ({:?})", sentences::script_lang(&heard));
            let t = std::time::Instant::now();
            println!("gemini: {:?} in {:?}\n", gemini.transcribe(&pcm), t.elapsed());
        }
    }
}
