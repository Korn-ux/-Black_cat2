//! Speech engines: sherpa-onnx ASR (speech → text) and TTS (text → speech),
//! plus ElevenLabs as an optional cloud voice.

use super::models::{self, path_str, pick, ModelEntry};
use super::sentences::script_lang;
use anyhow::{anyhow, bail, Result};
use sherpa_onnx::{
    GenerationConfig, OfflineRecognizer, OfflineRecognizerConfig, OfflineTts, OfflineTtsConfig,
    OfflineTtsKittenModelConfig, OfflineTtsKokoroModelConfig, OfflineTtsModelConfig, OfflineTtsVitsModelConfig,
};
use std::path::Path;

fn threads() -> i32 {
    std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 4) as i32)
}

fn need(dir: &Path, names: &[&str]) -> Result<String> {
    pick(dir, names)
        .map(path_str)
        .ok_or_else(|| anyhow!("model file {} missing in {}", names[0], dir.display()))
}

// ------------------------------------------------------------------ ASR

pub struct Asr {
    pub id: String,
    rec: OfflineRecognizer,
}

impl Asr {
    /// `language` is a hint for engines that take one (Whisper); "" = auto.
    pub fn load(entry: &ModelEntry, dir: &Path, language: &str) -> Result<Self> {
        let mut cfg = OfflineRecognizerConfig::default();
        let m = &mut cfg.model_config;
        m.num_threads = threads();
        m.tokens = Some(need(dir, &["tokens.txt", "*tokens.txt"])?);
        match entry.engine.as_str() {
            "omnilingual_ctc" => {
                m.omnilingual.model = Some(need(dir, &["*.int8.onnx", "model*.onnx", "*.onnx"])?);
            }
            "whisper" => {
                m.whisper.encoder = Some(need(dir, &["*encoder.int8.onnx", "*encoder.onnx"])?);
                m.whisper.decoder = Some(need(dir, &["*decoder.int8.onnx", "*decoder.onnx"])?);
                m.whisper.language = (!language.is_empty()).then(|| language.to_string());
                m.whisper.task = Some("transcribe".into());
                m.whisper.tail_paddings = -1;
            }
            other => bail!("unknown ASR engine {other}"),
        }
        let rec = OfflineRecognizer::create(&cfg)
            .ok_or_else(|| anyhow!("could not load speech model {}", entry.id))?;
        Ok(Self { id: entry.id.clone(), rec })
    }

    /// 16 kHz mono in, text out.
    pub fn transcribe(&self, samples: &[f32]) -> String {
        let stream = self.rec.create_stream();
        // A little silence at the end helps the last word come out.
        let mut padded = samples.to_vec();
        padded.extend(std::iter::repeat_n(0.0, super::mic::RATE as usize / 4));
        stream.accept_waveform(super::mic::RATE as i32, &padded);
        self.rec.decode(&stream);
        stream.get_result().map(|r| r.text.trim().to_string()).unwrap_or_default()
    }
}

// ------------------------------------------------------------------ TTS

/// Names the English lexicons don't know, spelled as words they do know.
const NAMES: &[(&str, &[&str])] = &[];

/// Write a small lexicon with NAMES, built from `base`'s own entries so it
/// matches that model's phoneme format. Returns its path.
fn names_lexicon(dir: &Path, base: &Path) -> Option<String> {
    names_lexicon_for(dir, base, NAMES)
}

fn names_lexicon_for(dir: &Path, base: &Path, names: &[(&str, &[&str])]) -> Option<String> {
    if names.is_empty() {
        return None;
    }
    let text = std::fs::read_to_string(base).ok()?;
    let lookup = |w: &str| {
        text.lines().find_map(|l| {
            let rest = l.strip_prefix(w)?;
            rest.starts_with([' ', '\t']).then(|| rest.to_string())
        })
    };
    let mut out = String::new();
    for (name, parts) in names {
        let pieces: Option<Vec<String>> = parts.iter().map(|p| lookup(p)).collect();
        let Some(pieces) = pieces else { continue };
        // Some lexicons put a marker such as "||" before the phonemes; keep
        // the first one's and drop it from the rest.
        let first = &pieces[0];
        let marker_len = first.len() - first.trim_start_matches([' ', '\t', '|']).len();
        let marker = &first[..marker_len];
        let phones: Vec<&str> = pieces.iter().map(|p| p.trim_start_matches([' ', '\t', '|']).trim_end()).collect();
        out.push_str(&format!("{name}{marker}{}
", phones.join(" ")));
    }
    if out.is_empty() {
        return None;
    }
    let path = dir.join("names-lexicon.txt");
    std::fs::write(&path, out).ok()?;
    Some(path_str(path))
}

#[derive(Debug)]
pub struct Audio {
    pub samples: Vec<f32>,
    pub rate: u32,
}

pub trait Tts: Send + Sync {
    /// Whether this voice can read `text` (by script); unreadable text is skipped.
    fn can_say(&self, text: &str) -> bool;
    fn synth(&self, text: &str) -> Result<Audio>;

    /// Hand the audio over in pieces as it is made (so playback can start
    /// early); `sink` returns false to stop. Default: one piece, the whole thing.
    fn synth_stream(&self, text: &str, sink: &mut dyn FnMut(Audio) -> bool) -> Result<()> {
        sink(self.synth(text)?);
        Ok(())
    }

    /// Whether this text can be made alongside other sentences (cloud voices),
    /// so later sentences are asked for while earlier ones play.
    fn parallel(&self, _text: &str) -> bool {
        false
    }
}

fn langs_allow(langs: &[String], text: &str) -> bool {
    let lang = script_lang(text);
    lang.is_empty() || langs.iter().any(|l| l == "*" || l == lang)
}

pub struct SherpaTts {
    langs: Vec<String>,
    engine: String,
    tts: OfflineTts,
    speaker: i32,
    speed: f32,
}

impl SherpaTts {
    pub fn load(entry: &ModelEntry, dir: &Path, speaker: i32, speed: f32) -> Result<Self> {
        let mut model = OfflineTtsModelConfig { num_threads: threads(), ..Default::default() };
        match entry.engine.as_str() {
            "kokoro" => {
                let en = pick(dir, &["lexicon-us-en.txt"]);
                let lexicons: Vec<String> = en
                    .as_deref()
                    .and_then(|p| names_lexicon(dir, p))
                    .into_iter()
                    .chain(en.clone().map(path_str))
                    .chain(pick(dir, &["lexicon-zh.txt"]).map(path_str))
                    .collect();
                let dict = dir.join("dict");
                model.kokoro = OfflineTtsKokoroModelConfig {
                    model: Some(need(dir, &["model.int8.onnx", "*.int8.onnx", "model.onnx", "*.onnx"])?),
                    voices: Some(need(dir, &["voices.bin"])?),
                    tokens: Some(need(dir, &["tokens.txt"])?),
                    lexicon: (!lexicons.is_empty()).then(|| lexicons.join(",")),
                    dict_dir: dict.is_dir().then(|| path_str(dict)),
                    ..Default::default()
                };
            }
            "kitten" => {
                model.kitten = OfflineTtsKittenModelConfig {
                    model: Some(need(dir, &["model.fp32.onnx", "*.onnx"])?),
                    voices: Some(need(dir, &["voices.bin"])?),
                    tokens: Some(need(dir, &["tokens.txt"])?),
                    lexicon: pick(dir, &["lexicon-us-en.txt"]).map(|p| {
                        let base = path_str(p.clone());
                        names_lexicon(dir, &p).map_or(base.clone(), |n| format!("{n},{base}"))
                    }),
                    ..Default::default()
                };
            }
            // Character-based VITS (e.g. Meta MMS voices): the model reads
            // letters directly, so no phonemizer or lexicon is needed.
            "vits_chars" => {
                model.vits = OfflineTtsVitsModelConfig {
                    model: Some(need(dir, &["*.int8.onnx", "model.onnx", "*.onnx"])?),
                    tokens: Some(need(dir, &["tokens.txt"])?),
                    ..Default::default()
                };
            }
            other => bail!("unknown TTS engine {other}"),
        }
        let tts = OfflineTts::create(&OfflineTtsConfig { model, ..Default::default() })
            .ok_or_else(|| anyhow!("could not load voice {}", entry.id))?;
        Ok(Self {
            langs: entry.langs.clone(),
            engine: entry.engine.clone(),
            tts,
            speaker,
            speed,
        })
    }
}

impl Tts for SherpaTts {
    fn can_say(&self, text: &str) -> bool {
        langs_allow(&self.langs, text)
    }

    fn synth(&self, text: &str) -> Result<Audio> {
        let mut cfg = GenerationConfig { sid: self.speaker, speed: self.speed, ..Default::default() };
        let mut input = text.to_string();
        if self.engine == "vits_chars" {
            // MMS-style models are lowercase character models.
            input = input.to_lowercase();
            cfg.phoneme_codepoints = Some(vec![input.chars().map(|c| c as i32).collect()]);
            input.clear();
        }
        let audio = self
            .tts
            .generate_with_config(&input, &cfg, None::<fn(&[f32], f32) -> bool>)
            .ok_or_else(|| anyhow!("speech synthesis failed"))?;
        Ok(Audio { samples: audio.samples().to_vec(), rate: audio.sample_rate() as u32 })
    }
}

/// ElevenLabs cloud voice. Raw PCM output, so no audio decoder is needed.
pub struct ElevenLabs {
    pub http: reqwest::Client,
    pub key: String,
    pub voice_id: String,
}

pub const ELEVEN_RATE: u32 = 22_050;

impl Tts for ElevenLabs {
    fn can_say(&self, _text: &str) -> bool {
        true
    }

    fn synth(&self, text: &str) -> Result<Audio> {
        let url = format!(
            "https://api.elevenlabs.io/v1/text-to-speech/{}?output_format=pcm_{ELEVEN_RATE}",
            self.voice_id
        );
        let body = serde_json::json!({ "text": text, "model_id": "eleven_flash_v2_5" });
        let bytes = tauri::async_runtime::block_on(async {
            let resp = self.http.post(&url).header("xi-api-key", &self.key).json(&body).send().await?;
            let status = resp.status();
            if !status.is_success() {
                let msg = resp.text().await.unwrap_or_default();
                bail!("ElevenLabs {status}: {}", msg.chars().take(200).collect::<String>());
            }
            Ok(resp.bytes().await?)
        })?;
        let samples = bytes
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0)
            .collect();
        Ok(Audio { samples, rate: ELEVEN_RATE })
    }

    fn parallel(&self, _text: &str) -> bool {
        true
    }
}

/// Every TTS model in the catalog, for the settings picker.
pub fn tts_entries() -> impl Iterator<Item = &'static ModelEntry> {
    models::catalog().iter().filter(|m| m.kind == "tts")
}

pub fn asr_entries() -> impl Iterator<Item = &'static ModelEntry> {
    models::catalog().iter().filter(|m| m.kind == "asr")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_lexicon_follows_base_format() {
        let dir = std::env::temp_dir().join(format!("mv-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let base = dir.join("lex.txt");
        std::fs::write(&base, "blacky x
black || b l ˈ æ k
cat || k ˈ æ t
").unwrap();
        let p = names_lexicon_for(&dir, &base, &[("blackcat", &["black", "cat"])]).unwrap();
        assert_eq!(std::fs::read_to_string(p).unwrap(), "blackcat || b l ˈ æ k k ˈ æ t
");
        std::fs::write(&base, "black b l æ k
cat k æ t
").unwrap();
        let p = names_lexicon_for(&dir, &base, &[("blackcat", &["black", "cat"])]).unwrap();
        assert_eq!(std::fs::read_to_string(p).unwrap(), "blackcat b l æ k k æ t
");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn language_gate_by_script() {
        let en = vec!["en".to_string(), "zh".to_string()];
        assert!(langs_allow(&en, "Hello there"));
        assert!(!langs_allow(&en, "ສະບາຍດີ"));
        assert!(langs_allow(&en, "42"));
        assert!(langs_allow(&["*".to_string()], "ສະບາຍດີ"));
    }
}

