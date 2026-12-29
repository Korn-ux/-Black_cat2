//! Native Windows video keyframe extraction using WinRT `Windows.Media.Editing`
//! (`MediaClip` + `MediaComposition::GetThumbnailAsync`). Uses Windows Media
//! Foundation directly: zero external tools (no ffmpeg), zero large IPC copies,
//! and supports MP4 (H.264/HEVC), MOV, M4V, WMV, AVI, MKV natively on Windows 10/11.

use super::attach::{VideoFrame, VideoFramesResult};
use std::path::Path;

const MAX_FRAME_SIDE: u32 = 1024;

/// Choose evenly spaced timestamps across a video, avoiding exact 0.0 / end edges.
pub fn sample_times(duration: f64, max_frames: usize) -> Vec<f64> {
    let cap = max_frames.clamp(1, 8);
    if !duration.is_finite() || duration <= 0.4 {
        return vec![0.0];
    }
    let count = if duration < 4.0 {
        cap.min(3)
    } else if duration < 15.0 {
        cap.min(5)
    } else if duration < 60.0 {
        cap.min(6)
    } else {
        cap.min(8)
    };
    let end = (duration - 0.05).max(0.0);
    (0..count)
        .map(|i| ((duration * (i as f64 + 0.5)) / (count as f64)).min(end))
        .collect()
}

#[cfg(windows)]
pub fn extract_frames_windows(path: &Path, max_frames: usize) -> Result<VideoFramesResult, String> {
    use base64::Engine;
    use std::io::Cursor;
    use windows::core::HSTRING;
    use windows::Foundation::TimeSpan;
    use windows::Media::Editing::{MediaClip, MediaComposition, VideoFramePrecision};
    use windows::Storage::StorageFile;
    use windows::Storage::Streams::DataReader;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };

    // WinRT StorageFile expects a normal Windows path without `\\?\` prefix.
    let raw = path.to_string_lossy().replace('/', "\\");
    let clean = raw.strip_prefix(r"\\?\").unwrap_or(&raw);

    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(clean))
        .map_err(|e| format!("open file failed: {e}"))?
        .join()
        .map_err(|e| format!("open file async failed: {e}"))?;

    let clip = MediaClip::CreateFromFileAsync(&file)
        .map_err(|e| format!("create clip failed: {e}"))?
        .join()
        .map_err(|e| format!("decode video failed: {e}"))?;

    let dur_ticks = clip.OriginalDuration().map(|d| d.Duration).unwrap_or(0);
    let duration = if dur_ticks > 0 { dur_ticks as f64 / 10_000_000.0 } else { 0.0 };

    let (width, height) = clip
        .GetVideoEncodingProperties()
        .map(|p| (p.Width().unwrap_or(0), p.Height().unwrap_or(0)))
        .unwrap_or((0, 0));

    let (sw, sh) = if width > 0 && height > 0 {
        let longest = width.max(height);
        if longest > MAX_FRAME_SIDE {
            let k = MAX_FRAME_SIDE as f64 / longest as f64;
            (((width as f64 * k).round() as i32).max(2), ((height as f64 * k).round() as i32).max(2))
        } else {
            (width as i32, height as i32)
        }
    } else {
        (0, 0) // 0,0 tells WinRT to keep the video's native aspect ratio
    };

    let comp = MediaComposition::new().map_err(|e| format!("composition init failed: {e}"))?;
    comp.Clips()
        .map_err(|e| format!("clips list failed: {e}"))?
        .Append(&clip)
        .map_err(|e| format!("clip append failed: {e}"))?;

    let times = sample_times(duration, max_frames);
    let mut frames = Vec::with_capacity(times.len());
    let mut last_err: Option<String> = None;
    for t in times {
        let ts = TimeSpan { Duration: (t * 10_000_000.0).round() as i64 };
        let stream = match comp
            .GetThumbnailAsync(ts, sw, sh, VideoFramePrecision::NearestKeyFrame)
            .and_then(|op| op.join())
        {
            Ok(s) => s,
            Err(e) => {
                last_err = Some(format!("GetThumbnailAsync({t:.2}s, {sw}x{sh}): {e}"));
                if !frames.is_empty() {
                    break;
                }
                continue;
            }
        };
        let size = stream.Size().unwrap_or(0);
        if size == 0 || size > 32 * 1024 * 1024 {
            last_err = Some(format!("bad stream size {size}"));
            continue;
        }
        let input = match stream.GetInputStreamAt(0) {
            Ok(i) => i,
            Err(e) => {
                last_err = Some(format!("GetInputStreamAt(0): {e}"));
                continue;
            }
        };
        let reader = match DataReader::CreateDataReader(&input) {
            Ok(r) => r,
            Err(e) => {
                last_err = Some(format!("CreateDataReader: {e}"));
                continue;
            }
        };
        if let Err(e) = reader.LoadAsync(size as u32).and_then(|op| op.join()) {
            last_err = Some(format!("LoadAsync({size}): {e}"));
            continue;
        }
        let mut buf = vec![0u8; size as usize];
        if let Err(e) = reader.ReadBytes(&mut buf) {
            last_err = Some(format!("ReadBytes: {e}"));
            continue;
        }
        // Re-encode PNG/BMP thumbnail into compact JPEG (quality 82) for fast LLM upload.
        let (media_type, encoded_bytes) = if let Ok(img) = image::load_from_memory(&buf) {
            let mut out = Cursor::new(Vec::new());
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82);
            if enc.encode_image(&img.to_rgb8()).is_ok() {
                ("image/jpeg".to_string(), out.into_inner())
            } else {
                ("image/png".to_string(), buf)
            }
        } else {
            ("image/png".to_string(), buf)
        };
        frames.push(VideoFrame {
            time: (t * 100.0).round() / 100.0,
            media_type,
            base64: base64::engine::general_purpose::STANDARD.encode(encoded_bytes),
        });
    }

    if frames.is_empty() {
        return Err(format!(
            "Windows Media Foundation could not decode any frame (dur={duration:.2}s, {width}x{height}): {}",
            last_err.unwrap_or_else(|| "unknown".into())
        ));
    }
    Ok(VideoFramesResult { duration, width, height, frames })
}

#[cfg(not(windows))]
pub fn extract_frames_windows(_path: &Path, _max_frames: usize) -> Result<VideoFramesResult, String> {
    Err("native Windows video extraction is only available on Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_times_scales_with_duration() {
        assert_eq!(sample_times(0.0, 6), vec![0.0]);
        assert_eq!(sample_times(2.5, 6).len(), 3);
        assert_eq!(sample_times(10.0, 6).len(), 5);
        assert_eq!(sample_times(30.0, 6).len(), 6);
        assert_eq!(sample_times(120.0, 8).len(), 8);
    }

    /// Real video test: `BLACKCAT_VIDEO="C:\path\to\video.mp4" cargo test --lib real_video_extract -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_video_extract() {
        let path = std::env::var("BLACKCAT_VIDEO").expect("set BLACKCAT_VIDEO to a local mp4 path");
        let res = extract_frames_windows(Path::new(&path), 6).expect("extract_frames_windows failed");
        println!(
            "OK: duration={:.2}s, {}x{}, frames={} (first frame {} bytes base64, {})",
            res.duration,
            res.width,
            res.height,
            res.frames.len(),
            res.frames[0].base64.len(),
            res.frames[0].media_type
        );
        assert!(!res.frames.is_empty());
    }
}
