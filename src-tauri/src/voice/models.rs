//! Voice models: listed in `voice-models.lock.json`, downloaded on first use
//! into `<app data>/models/<id>/`, verified with SHA-256 before unpacking.

use anyhow::{anyhow, bail, Context, Result};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct ModelEntry {
    pub id: String,
    /// "asr" or "tts".
    pub kind: String,
    /// "omnilingual_ctc", "whisper", "kokoro", "vits_chars".
    pub engine: String,
    pub label: String,
    /// Language codes it handles; "*" = any.
    pub langs: Vec<String>,
    pub url: String,
    pub sha256: String,
    pub size: u64,
    pub license: String,
    /// Loose files the model needs that aren't in its archive (e.g. a lexicon).
    #[serde(default)]
    pub extras: Vec<Extra>,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Extra {
    /// File name inside the model folder.
    pub name: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

impl ModelEntry {
    /// Bytes to download in all.
    pub fn total_size(&self) -> u64 {
        self.size + self.extras.iter().map(|e| e.size).sum::<u64>()
    }
}

#[derive(Deserialize)]
struct Lock {
    models: Vec<ModelEntry>,
}

const LOCK_JSON: &str = include_str!("../../voice-models.lock.json");
/// Marks a fully unpacked model; holds the archive hash it came from.
const DONE_MARK: &str = ".verified";

pub fn catalog() -> &'static [ModelEntry] {
    static CATALOG: OnceLock<Vec<ModelEntry>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str::<Lock>(LOCK_JSON)
            .expect("voice-models.lock.json is invalid")
            .models
    })
}

pub fn find(id: &str) -> Option<&'static ModelEntry> {
    catalog().iter().find(|m| m.id == id)
}

pub fn model_dir(root: &Path, entry: &ModelEntry) -> PathBuf {
    root.join(&entry.id)
}

pub fn is_installed(root: &Path, entry: &ModelEntry) -> bool {
    std::fs::read_to_string(model_dir(root, entry).join(DONE_MARK))
        .is_ok_and(|s| s.trim() == entry.sha256)
}

/// Download, verify and unpack `entry` unless it's already there.
/// `progress(done_bytes, total_bytes)` is called as data arrives.
pub async fn ensure(
    http: &reqwest::Client,
    root: &Path,
    entry: &ModelEntry,
    progress: impl Fn(u64, u64),
) -> Result<PathBuf> {
    let dir = model_dir(root, entry);
    if is_installed(root, entry) {
        return Ok(dir);
    }
    std::fs::create_dir_all(root)?;
    let total = entry.total_size();
    let part = root.join(format!("{}.part", entry.id));
    download(http, &entry.url, &entry.sha256, &part, |d| progress(d, total)).await?;

    let (part2, dir2) = (part.clone(), dir.clone());
    let unpacked = tauri::async_runtime::spawn_blocking(move || unpack(&part2, &dir2))
        .await
        .map_err(|e| anyhow!("unpack task failed: {e}"))?;
    let _ = std::fs::remove_file(&part);
    unpacked?;

    let mut offset = entry.size;
    for extra in &entry.extras {
        if extra.name.contains(['/', '\\']) || extra.name.starts_with('.') {
            bail!("bad extra file name {}", extra.name);
        }
        download(http, &extra.url, &extra.sha256, &dir.join(&extra.name), |d| progress(offset + d, total)).await?;
        offset += extra.size;
    }
    std::fs::write(dir.join(DONE_MARK), &entry.sha256)?;
    Ok(dir)
}

/// Stream `url` to `dest`, failing (and deleting it) unless its SHA-256 matches.
async fn download(
    http: &reqwest::Client,
    url: &str,
    sha256: &str,
    dest: &Path,
    progress: impl Fn(u64),
) -> Result<()> {
    let resp = http
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .with_context(|| format!("download {url}"))?;
    let mut file = std::fs::File::create(dest)?;
    let mut hasher = Sha256::new();
    let mut done = 0u64;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = match chunk {
            Ok(c) => c,
            Err(e) => {
                drop(file);
                let _ = std::fs::remove_file(dest);
                return Err(anyhow!(e).context("download interrupted"));
            }
        };
        hasher.update(&chunk);
        file.write_all(&chunk)?;
        done += chunk.len() as u64;
        progress(done);
    }
    file.flush()?;
    drop(file);
    let got = hex(&hasher.finalize());
    if !got.eq_ignore_ascii_case(sha256) {
        let _ = std::fs::remove_file(dest);
        bail!("checksum mismatch for {url} (got {got})");
    }
    Ok(())
}

/// Unpack a verified download into `dir` (a .tar.bz2 archive, or a single file).
fn unpack(archive: &Path, dir: &Path) -> Result<()> {
    let tmp = dir.with_extension("tmp");
    let _ = std::fs::remove_dir_all(&tmp);
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(&tmp)?;

    let name = archive.to_string_lossy();
    if name.contains(".tar.bz2") || is_bzip2(archive) {
        let f = std::fs::File::open(archive)?;
        // `unpack` refuses entries that would land outside `tmp`.
        tar::Archive::new(bzip2::read::BzDecoder::new(f)).unpack(&tmp)?;
    } else {
        std::fs::copy(archive, tmp.join("model.onnx"))?;
    }

    // Archives hold one top-level folder; lift its contents up.
    let entries: Vec<_> = std::fs::read_dir(&tmp)?.filter_map(|e| e.ok()).collect();
    let src = match entries.as_slice() {
        [only] if only.path().is_dir() => only.path(),
        _ => tmp.clone(),
    };
    std::fs::rename(&src, dir)?;
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(())
}

fn is_bzip2(path: &Path) -> bool {
    use std::io::Read;
    let mut magic = [0u8; 3];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .is_ok()
        && &magic == b"BZh"
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Find a file in a model folder (one level of subfolders too), preferring
/// names earlier in `names`. Patterns: exact name, or "prefix*suffix".
pub fn pick(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    let mut files = Vec::new();
    collect(dir, 0, &mut files);
    names.iter().find_map(|pat| {
        files
            .iter()
            .find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| matches(pat, n)))
            .cloned()
    })
}

fn collect(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut subdirs = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            subdirs.push(p);
        } else {
            out.push(p);
        }
    }
    if depth < 1 {
        for d in subdirs {
            collect(&d, depth + 1, out);
        }
    }
}

fn matches(pat: &str, name: &str) -> bool {
    match pat.split_once('*') {
        Some((pre, suf)) => name.len() >= pre.len() + suf.len() && name.starts_with(pre) && name.ends_with(suf),
        None => pat == name,
    }
}

pub fn path_str(p: PathBuf) -> String {
    p.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_parses_and_has_hashes() {
        assert!(catalog().iter().any(|m| m.kind == "asr"));
        assert!(catalog().iter().any(|m| m.kind == "tts"));
        for m in catalog() {
            assert_eq!(m.sha256.len(), 64, "{} needs a sha256", m.id);
            assert!(m.url.starts_with("https://"));
            for x in &m.extras {
                assert_eq!(x.sha256.len(), 64, "{}/{} needs a sha256", m.id, x.name);
            }
        }
    }

    #[test]
    fn pick_prefers_earlier_patterns() {
        let dir = std::env::temp_dir().join(format!("mv-pick-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        for f in ["model.onnx", "model.int8.onnx", "tokens.txt"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        std::fs::write(dir.join("sub").join("voices.bin"), "").unwrap();
        let name = |p: Option<PathBuf>| p.unwrap().file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(name(pick(&dir, &["*.int8.onnx", "*.onnx"])), "model.int8.onnx");
        assert_eq!(name(pick(&dir, &["voices.bin"])), "voices.bin");
        assert!(pick(&dir, &["nope.txt"]).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn unpack_lifts_single_top_folder() {
        let base = std::env::temp_dir().join(format!("mv-unpack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        // Build a tiny .tar.bz2 holding top/tokens.txt
        let archive = base.join("m.tar.bz2");
        {
            let f = std::fs::File::create(&archive).unwrap();
            let enc = bzip2::write::BzEncoder::new(f, bzip2::Compression::fast());
            let mut tb = tar::Builder::new(enc);
            let data = b"a 1\n";
            let mut h = tar::Header::new_gnu();
            h.set_size(data.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            tb.append_data(&mut h, "top/tokens.txt", &data[..]).unwrap();
            tb.into_inner().unwrap().finish().unwrap();
        }
        let dir = base.join("model");
        unpack(&archive, &dir).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("tokens.txt")).unwrap(), "a 1\n");
        assert!(!dir.join(DONE_MARK).exists(), "marked only after extras arrive");
        std::fs::remove_dir_all(&base).unwrap();
    }
}
