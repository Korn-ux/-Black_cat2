//! What's playing (music, YouTube in a browser, Spotify, VLC…) through the
//! Windows media session API, the same source as the volume-key media flyout.
//! Polled once a second; changes go to the UI as `media-changed`.

use serde::Serialize;
use tauri::{AppHandle, Emitter};

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct MediaInfo {
    pub title: String,
    pub artist: String,
    /// The player, e.g. "Chrome", "Spotify".
    pub app: String,
    pub playing: bool,
    pub can_prev: bool,
    pub can_next: bool,
    pub can_play_pause: bool,
    /// The player lets us jump to a position (seek bar).
    pub can_seek: bool,
    /// Seconds; 0 when the player doesn't say.
    pub position: f64,
    pub duration: f64,
    /// Cover art as a data: URL, if the player provides one.
    pub cover: Option<String>,
}

/// Friendlier player name from its app id ("Chrome", "Spotify.exe" → "Spotify").
pub fn app_name(id: &str) -> String {
    let last = id.rsplit(['\\', '!', '/']).next().unwrap_or(id);
    let stem = last.trim_end_matches(".exe").trim_end_matches(".EXE");
    let lower = id.to_lowercase();
    for (needle, name) in [("chrome", "Chrome"), ("msedge", "Edge"), ("firefox", "Firefox"), ("spotify", "Spotify"), ("vlc", "VLC")] {
        if lower.contains(needle) {
            return name.to_string();
        }
    }
    if stem.is_empty() { id.to_string() } else { stem.to_string() }
}

/// Start the background poll.
pub fn setup(app: &AppHandle) {
    let app = app.clone();
    std::thread::Builder::new()
        .name("media".into())
        .spawn(move || imp::poll(app))
        .ok();
}

#[tauri::command]
pub async fn media_get() -> Option<MediaInfo> {
    tauri::async_runtime::spawn_blocking(|| imp::read(&mut imp::Cover::default())).await.ok().flatten()
}

/// Jump to `seconds` into the track.
#[tauri::command]
pub async fn media_seek(seconds: f64) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || imp::seek(seconds))
        .await
        .map_err(|e| e.to_string())?
}

/// "play_pause" | "next" | "previous"
#[tauri::command]
pub async fn media_control(action: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || imp::control(&action))
        .await
        .map_err(|e| e.to_string())?
}

fn emit(app: &AppHandle, info: &Option<MediaInfo>) {
    let _ = app.emit("media-changed", info.clone());
}

#[cfg(windows)]
mod imp {
    use super::{app_name, emit, MediaInfo};
    use base64::Engine;
    use std::time::Duration;
    use tauri::AppHandle;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    /// Largest cover we'll send to the UI.
    const MAX_COVER: u64 = 1_500_000;

    /// Cover art is only read again when the track changes.
    #[derive(Default)]
    pub struct Cover {
        track: String,
        data: Option<String>,
    }

    fn session() -> Option<Session> {
        let mgr = Manager::RequestAsync().ok()?.join().ok()?;
        mgr.GetCurrentSession().ok()
    }

    fn secs(t: windows::Foundation::TimeSpan) -> f64 {
        t.Duration as f64 / 10_000_000.0
    }

    fn read_cover(r: &IRandomAccessStreamReference) -> Option<String> {
        let stream = r.OpenReadAsync().ok()?.join().ok()?;
        let size = stream.Size().ok()?;
        if size == 0 || size > MAX_COVER {
            return None;
        }
        let mime = stream.ContentType().map(|s| s.to_string()).unwrap_or_default();
        let reader = DataReader::CreateDataReader(&stream).ok()?;
        reader.LoadAsync(size as u32).ok()?.join().ok()?;
        let mut buf = vec![0u8; size as usize];
        reader.ReadBytes(&mut buf).ok()?;
        let mime = if mime.starts_with("image/") { mime } else { "image/png".into() };
        Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(&buf)))
    }

    pub fn read(cover: &mut Cover) -> Option<MediaInfo> {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let s = session()?;
        let props = s.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
        let title = props.Title().map(|t| t.to_string()).unwrap_or_default();
        if title.trim().is_empty() {
            return None;
        }
        let artist = props.Artist().map(|t| t.to_string()).unwrap_or_default();
        let info = s.GetPlaybackInfo().ok()?;
        let controls = info.Controls().ok();
        let flag = |f: &dyn Fn(&windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackControls) -> windows::core::Result<bool>| {
            controls.as_ref().and_then(|c| f(c).ok()).unwrap_or(false)
        };
        let timeline = s.GetTimelineProperties().ok();
        let track = format!("{title}\u{1f}{artist}");
        if cover.track != track {
            cover.track = track;
            cover.data = props.Thumbnail().ok().and_then(|t| read_cover(&t));
        }
        Some(MediaInfo {
            title,
            artist,
            app: app_name(&s.SourceAppUserModelId().map(|t| t.to_string()).unwrap_or_default()),
            playing: info.PlaybackStatus().ok() == Some(Status::Playing),
            can_prev: flag(&|c| c.IsPreviousEnabled()),
            can_next: flag(&|c| c.IsNextEnabled()),
            can_play_pause: flag(&|c| c.IsPlayPauseToggleEnabled()),
            can_seek: flag(&|c| c.IsPlaybackPositionEnabled()),
            position: timeline.as_ref().and_then(|t| t.Position().ok()).map(secs).unwrap_or(0.0),
            duration: timeline.as_ref().and_then(|t| t.EndTime().ok()).map(secs).unwrap_or(0.0),
            cover: cover.data.clone(),
        })
    }

    pub fn poll(app: AppHandle) {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut cover = Cover::default();
        let mut last: Option<MediaInfo> = None;
        let mut sent_once = false;
        loop {
            let now = read(&mut cover);
            // Position moves every second; only tell the UI about real changes
            // (it advances the progress bar itself while playing).
            let changed = match (&last, &now) {
                (Some(a), Some(b)) => {
                    a.title != b.title
                        || a.artist != b.artist
                        || a.playing != b.playing
                        || a.can_next != b.can_next
                        || a.can_prev != b.can_prev
                        || a.cover.is_some() != b.cover.is_some()
                        || (a.position - b.position).abs() > 3.0 && !b.playing
                        || (b.position - a.position - 1.0).abs() > 3.0 && b.playing
                }
                (None, None) => false,
                _ => true,
            };
            if changed || !sent_once {
                emit(&app, &now);
                sent_once = true;
            }
            last = now;
            std::thread::sleep(Duration::from_secs(1));
        }
    }

    pub fn seek(seconds: f64) -> Result<(), String> {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let s = session().ok_or("nothing is playing")?;
        let ticks = (seconds.max(0.0) * 10_000_000.0) as i64;
        s.TryChangePlaybackPositionAsync(ticks).map_err(|e| e.to_string())?.join().map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn control(action: &str) -> Result<(), String> {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let s = session().ok_or("nothing is playing")?;
        let op = match action {
            "next" => s.TrySkipNextAsync(),
            "previous" => s.TrySkipPreviousAsync(),
            _ => s.TryTogglePlayPauseAsync(),
        }
        .map_err(|e| e.to_string())?;
        op.join().map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[cfg(not(windows))]
mod imp {
    use super::MediaInfo;
    #[derive(Default)]
    pub struct Cover;
    pub fn read(_: &mut Cover) -> Option<MediaInfo> {
        None
    }
    pub fn poll(_: tauri::AppHandle) {}
    pub fn control(_: &str) -> Result<(), String> {
        Err("not supported on this system".into())
    }
    pub fn seek(_: f64) -> Result<(), String> {
        Err("not supported on this system".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_names_are_friendly() {
        assert_eq!(app_name("Chrome"), "Chrome");
        assert_eq!(app_name("MSEdge"), "Edge");
        assert_eq!(app_name("Spotify.exe"), "Spotify");
        assert_eq!(app_name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Spotify");
        assert_eq!(app_name("C:\\Program Files\\Foo\\foo.exe"), "foo");
    }

    /// Prints what's playing now: `cargo test --lib real_media -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_media() {
        let info = imp::read(&mut Default::default());
        match info {
            Some(mut i) => {
                let cover = i.cover.take().map(|c| format!("{} bytes", c.len()));
                println!("{i:?}\ncover: {cover:?}");
            }
            None => println!("nothing playing"),
        }
    }
}
