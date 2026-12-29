//! What each tool actually does. Everything here is blocking; callers run it
//! on a blocking thread.

use crate::brain::ImageData;
use super::input::{chord, enigo, parse_keys, tap};
use super::screen::{click, click_element, drag, screenshot, scroll};
#[cfg(test)]
use super::screen::fit_width;
use enigo::{Key, Keyboard};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

/// Screenshots sent to the model are at most this wide.
pub const SHOT_MAX_WIDTH: u32 = 1280;
pub(super) const JPEG_QUALITY: u8 = 70;
const TERMINAL_TIMEOUT: Duration = Duration::from_secs(60);
const OUTPUT_LIMIT: usize = 4000;

pub struct Output {
    pub text: String,
    pub image: Option<ImageData>,
}

pub(super) fn text(s: impl Into<String>) -> Result<Output, String> {
    Ok(Output { text: s.into(), image: None })
}

/// Where the last screenshot came from, to turn its pixels back into screen pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub origin_x: i32,
    pub origin_y: i32,
    /// Screen pixels per screenshot pixel.
    pub scale: f64,
    pub width: u32,
    pub height: u32,
}

impl Shot {
    pub fn to_screen(&self, x: f64, y: f64) -> (i32, i32) {
        let x = x.clamp(0.0, self.width.saturating_sub(1) as f64);
        let y = y.clamp(0.0, self.height.saturating_sub(1) as f64);
        (self.origin_x + (x * self.scale).round() as i32, self.origin_y + (y * self.scale).round() as i32)
    }
}

pub struct Ctx<'a> {
    pub app: &'a AppHandle,
    pub local_time: &'a str,
    pub last_shot: &'a Mutex<Option<Shot>>,
}

pub(super) fn s<'a>(input: &'a Value, k: &str) -> &'a str {
    input.get(k).and_then(Value::as_str).unwrap_or("")
}

pub fn run(name: &str, input: &Value, ctx: &Ctx) -> Result<Output, String> {
    match name {
        "get_time" => text(format!("Local time: {}", ctx.local_time)),
        "open_website" => open_website(ctx.app, s(input, "url")),
        "search_youtube" => {
            let url = youtube_search_url(s(input, "query"))?;
            ctx.app.opener().open_url(&url, None::<&str>).map_err(|e| e.to_string())?;
            text(format!("opened YouTube search: {url}"))
        }
        "generate_image" => text(super::image_gen::generate(
            ctx.app,
            s(input, "prompt"),
            s(input, "title"),
            s(input, "aspect_ratio"),
        )?),
        "project_files" | "project_read" | "run_check" | "probe_url" => Err("this tool is only for the team's tester".into()),
        "search_web" => text(super::web::search(
            s(input, "query"),
            input.get("max_results").and_then(Value::as_u64).unwrap_or(6) as usize,
        )?),
        "fetch_url" => text(super::web::fetch(s(input, "url"))?),
        "dispatch_agent" => text(crate::brain::agents::dispatch(ctx.app, input)?),
        "run_team_workflow" => text(crate::brain::agents::workflow::start_from_tool(ctx.app, input)?),
        "configure_team_agent" => text(crate::brain::agents::models::configure_from_tool(
            ctx.app,
            s(input, "agent"),
            s(input, "provider"),
            s(input, "base_url"),
            s(input, "model"),
            input.get("tools_mode").and_then(Value::as_str),
            input.get("reset_brain").and_then(Value::as_bool).unwrap_or(false),
        )?),
        "agent_jobs" => text(crate::brain::agents::jobs_text(ctx.app)),
        "adjust_blackcat" => text(super::self_adapt::adjust_blackcat(ctx.app, input)?),
        "diagnose_blackcat" => text(super::self_adapt::diagnose_blackcat(ctx.app)?),
        "propose_self_fix" => text(super::self_adapt::propose_self_fix(ctx.app, input)?),
        "git_commit_push" => text(super::self_adapt::git_commit_push(input)?),
        "release_version" => text(super::self_adapt::release_version(input)?),
        "get_news" => {
            let max = input.get("max").and_then(Value::as_u64).map(|n| n as usize);
            text(crate::news::get_news(ctx.app, s(input, "topic"), s(input, "query"), max)?)
        }
        "media_control" => {
            let key = match s(input, "action") {
                "next" => Key::MediaNextTrack,
                "previous" => Key::MediaPrevTrack,
                _ => Key::MediaPlayPause,
            };
            tap(&[key], 1)?;
            text("done")
        }
        "volume" => {
            let steps = input.get("steps").and_then(Value::as_f64).unwrap_or(5.0).clamp(1.0, 25.0) as usize;
            match s(input, "action") {
                "up" => tap(&[Key::VolumeUp], steps)?,
                "down" => tap(&[Key::VolumeDown], steps)?,
                _ => tap(&[Key::VolumeMute], 1)?,
            }
            text("done")
        }
        "open_app" => open_app(ctx.app, s(input, "name")),
        "read_skill" => crate::skills::read(ctx.app, s(input, "name").trim()).map(|t| Output { text: t, image: None }),
        "list_windows" => super::screen_text::list_windows().map(|t| Output { text: t, image: None }),
        "read_window" => super::screen_text::read_window(s(input, "window")).map(|t| Output { text: t, image: None }),
        "save_note" => {
            let path = super::notes::save(&super::notes::root(ctx.app)?, s(input, "section"), s(input, "title"), s(input, "content"), ctx.local_time)?;
            crate::docs::wrote(ctx.app, &path);
            text(format!("Saved to {} (shown to the user in the document window)", path.display()))
        }
        "list_notes" => text(super::notes::list(&super::notes::root(ctx.app)?, s(input, "section"), std::time::SystemTime::now())?),
        "read_note" => text(super::notes::read(&super::notes::root(ctx.app)?, s(input, "name"))?),
        "search_notes" => text(super::notes::search(&super::notes::root(ctx.app)?, s(input, "query"), s(input, "section"))?),
        "remember" => text(crate::brain::memory::remember(&data_dir(ctx.app)?.join("memories.md"), s(input, "fact"))?),
        "forget" => text(crate::brain::memory::forget(&data_dir(ctx.app)?.join("memories.md"), s(input, "text"))?),
        "read_file" => {
            let start = input.get("start_line").and_then(Value::as_u64).unwrap_or(1) as usize;
            text(super::files::read_file(&user_path(ctx.app, s(input, "path"))?, start)?)
        }
        "list_folder" => text(super::files::list_folder(&user_path(ctx.app, s(input, "path"))?)?),
        "write_file" => {
            let overwrite = input.get("overwrite").and_then(Value::as_bool).unwrap_or(false);
            let path = user_path(ctx.app, s(input, "path"))?;
            let done = super::files::write_file(&path, s(input, "content"), overwrite, &data_dir(ctx.app)?)?;
            crate::docs::wrote(ctx.app, &path);
            text(done)
        }
        "install_skill" => text(crate::skills::install_text(
            ctx.app,
            s(input, "name"),
            s(input, "description"),
            s(input, "instructions"),
            input.get("replace").and_then(Value::as_bool).unwrap_or(false),
        )?),
        "create_agent" => {
            let str_list = |key: &str| -> Vec<String> {
                input
                    .get(key)
                    .and_then(Value::as_array)
                    .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
                    .unwrap_or_default()
            };
            text(crate::brain::agents::custom::create_from_tool(
                ctx.app,
                s(input, "id"),
                s(input, "label"),
                s(input, "role"),
                s(input, "craft"),
                s(input, "default_section"),
                s(input, "provider"),
                s(input, "base_url"),
                s(input, "model"),
                s(input, "tools_mode"),
                str_list("quality_gates"),
                str_list("anti_patterns"),
            )?)
        }
        "screenshot" => screenshot(ctx.last_shot, input.get("screen").and_then(Value::as_u64).map(|n| n as usize)),
        "click" => click(input, ctx.last_shot),
        "click_element" => click_element(s(input, "name"), s(input, "window")),
        "scroll" => scroll(input, ctx.last_shot),
        "drag" => drag(input, ctx.last_shot),
        "plan_task" => text("The user approved this plan. Do the steps now without asking again; screen tools won't ask until this message is done."),
        "type_text" => {
            if super::uia::focused_is_password() {
                return Err("the focused field is a password box. Never type passwords: ask the user to type it themselves.".into());
            }
            let t = s(input, "text");
            if t.chars().count() > 2000 {
                return Err("text too long (max 2000 characters)".into());
            }
            enigo()?.text(t).map_err(|e| e.to_string())?;
            text(format!("typed {} characters", t.chars().count()))
        }
        "press_keys" => {
            let keys = parse_keys(s(input, "keys"))?;
            chord(&keys)?;
            text("done")
        }
        "run_terminal" => run_terminal(s(input, "command")),
        "power" => power(s(input, "action")),
        "delete_file" => delete_file(s(input, "path")),
        other => Err(format!("unknown tool {other}")),
    }
}

fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    use tauri::Manager;
    app.path().app_data_dir().map_err(|e| e.to_string())
}

fn user_path(app: &AppHandle, path: &str) -> Result<PathBuf, String> {
    use tauri::Manager;
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    super::files::resolve(path, &home)
}

// ------------------------------------------------------------------ web & apps

/// Accept "youtube.com" as well as full URLs; only http(s) is opened.
pub fn normalize_url(url: &str) -> Result<String, String> {
    let url = url.trim();
    let full = if url.contains("://") { url.to_string() } else { format!("https://{url}") };
    let parsed = reqwest::Url::parse(&full).map_err(|_| format!("not a valid URL: {url}"))?;
    match parsed.scheme() {
        "http" | "https" if parsed.host_str().is_some_and(|h| h.contains('.') || h == "localhost") => Ok(parsed.to_string()),
        "http" | "https" => Err(format!("not a valid web address: {url}")),
        other => Err(format!("only web links can be opened, not {other}:")),
    }
}

/// The YouTube results page for a query, properly encoded.
pub fn youtube_search_url(query: &str) -> Result<String, String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("say what to search for".into());
    }
    reqwest::Url::parse_with_params("https://www.youtube.com/results", &[("search_query", q)])
        .map(|u| u.to_string())
        .map_err(|e| e.to_string())
}

fn open_website(app: &AppHandle, url: &str) -> Result<Output, String> {
    let url = normalize_url(url)?;
    app.opener().open_url(&url, None::<&str>).map_err(|e| e.to_string())?;
    text(format!("opened {url}"))
}

fn start_menu_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for var in ["APPDATA", "ProgramData"] {
        if let Ok(base) = std::env::var(var) {
            dirs.push(PathBuf::from(base).join("Microsoft\\Windows\\Start Menu\\Programs"));
        }
    }
    dirs
}

fn shortcuts(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() && depth < 3 {
            shortcuts(&p, depth + 1, out);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
            out.push(p);
        }
    }
}

/// Best Start-menu shortcut for `name`: exact title first, then "Vendor Name"
/// (title ends with the word, so "chrome" opens Google Chrome, not Chrome Remote
/// Desktop), then a prefix, then a substring; uninstallers and help links never win.
pub fn best_shortcut(name: &str, candidates: &[PathBuf]) -> Option<PathBuf> {
    let want = name.trim().to_lowercase();
    let stem = |p: &PathBuf| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let junk = |s: &str| ["uninstall", "help", "readme", "website", "release notes"].iter().any(|j| s.contains(j));
    let pool: Vec<&PathBuf> = candidates.iter().filter(|p| !junk(&stem(p))).collect();
    let pick = |f: &dyn Fn(&str) -> bool| pool.iter().filter(|p| f(&stem(p))).min_by_key(|p| stem(p).len()).map(|p| (*p).clone());
    let suffix = format!(" {want}");
    pick(&|s| s == want)
        .or_else(|| pick(&|s| s.ends_with(&suffix)))
        .or_else(|| pick(&|s| s.starts_with(&want)))
        .or_else(|| pick(&|s| s.contains(&want)))
}

fn open_app(app: &AppHandle, name: &str) -> Result<Output, String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 80 || name.contains(['/', '\\', ':', '"', '|', '<', '>', '&', ';']) {
        return Err(format!("not an app name: {name}"));
    }
    let mut all = Vec::new();
    for d in start_menu_dirs() {
        shortcuts(&d, 0, &mut all);
    }
    if let Some(lnk) = best_shortcut(name, &all) {
        let label = lnk.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        app.opener().open_path(lnk.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())?;
        return text(format!("opened {label}"));
    }
    // Not in the Start menu: let Windows resolve it (PATH / App Paths), e.g. "notepad".
    app.opener().open_path(name, None::<&str>).map_err(|_| format!("couldn't find an app called {name}"))?;
    text(format!("opened {name}"))
}

// ------------------------------------------------------------------ dangerous

#[cfg(windows)]
fn hidden(cmd: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW)
}
#[cfg(not(windows))]
fn hidden(cmd: &mut std::process::Command) -> &mut std::process::Command {
    cmd
}

fn run_terminal(command: &str) -> Result<Output, String> {
    if command.trim().is_empty() {
        return Err("empty command".into());
    }
    let mut cmd = if cfg!(windows) {
        let mut c = std::process::Command::new("powershell.exe");
        c.args(["-NoProfile", "-NonInteractive", "-Command", command]);
        c
    } else {
        let mut c = std::process::Command::new("sh");
        c.args(["-c", command]);
        c
    };
    let mut child = hidden(&mut cmd)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let start = std::time::Instant::now();
    loop {
        if child.try_wait().map_err(|e| e.to_string())?.is_some() {
            break;
        }
        if start.elapsed() > TERMINAL_TIMEOUT {
            let _ = child.kill();
            return Err("command took longer than 60 s and was stopped".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let mut s = String::from_utf8_lossy(&out.stdout).into_owned();
    let err = String::from_utf8_lossy(&out.stderr);
    if !err.trim().is_empty() {
        s.push_str("\n[stderr]\n");
        s.push_str(&err);
    }
    let code = out.status.code().unwrap_or(-1);
    text(format!("exit code {code}\n{}", truncate(&s, OUTPUT_LIMIT)))
}

pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    format!("{cut}\n…(cut)")
}

fn power(action: &str) -> Result<Output, String> {
    let (prog, args, msg): (&str, &[&str], &str) = match action {
        "shutdown" => ("shutdown", &["/s", "/t", "60"], "shutting down in 60 s (run `shutdown /a` to cancel)"),
        "restart" => ("shutdown", &["/r", "/t", "60"], "restarting in 60 s (run `shutdown /a` to cancel)"),
        "lock" => ("rundll32.exe", &["user32.dll,LockWorkStation"], "locked"),
        "sleep" => ("rundll32.exe", &["powrprof.dll,SetSuspendState", "0,1,0"], "going to sleep"),
        other => return Err(format!("unknown power action {other}")),
    };
    hidden(&mut std::process::Command::new(prog)).args(args).spawn().map_err(|e| e.to_string())?;
    text(msg)
}

fn delete_file(path: &str) -> Result<Output, String> {
    let p = Path::new(path.trim());
    if !p.is_absolute() {
        return Err("give the full path (e.g. C:\\Users\\...\\file.txt)".into());
    }
    let lower = p.to_string_lossy().to_lowercase();
    let protected = ["c:\\windows", "c:\\program files", "c:\\programdata"];
    if p.parent().is_none() || protected.iter().any(|d| lower.starts_with(d)) {
        return Err("refusing to delete a system location".into());
    }
    if !p.exists() {
        return Err(format!("not found: {}", p.display()));
    }
    trash::delete(p).map_err(|e| e.to_string())?;
    text(format!("moved {} to the Recycle Bin", p.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn youtube_search_is_encoded() {
        assert_eq!(youtube_search_url("ເພງ ລາວ &x=1").unwrap(), "https://www.youtube.com/results?search_query=%E0%BB%80%E0%BA%9E%E0%BA%87+%E0%BA%A5%E0%BA%B2%E0%BA%A7+%26x%3D1");
        assert!(youtube_search_url("  ").is_err());
    }

    #[test]
    fn urls_are_normalized_and_limited_to_web() {
        assert_eq!(normalize_url("youtube.com").unwrap(), "https://youtube.com/");
        assert_eq!(normalize_url("https://www.youtube.com/results?search_query=lofi").unwrap(), "https://www.youtube.com/results?search_query=lofi");
        assert!(normalize_url("file:///C:/Windows/system32").is_err());
        assert!(normalize_url("javascript:alert(1)").is_err());
        assert!(normalize_url("calc").is_err());
    }

    #[test]
    fn shortcut_matching_prefers_exact_and_skips_uninstallers() {
        let c: Vec<PathBuf> = [
            "Spotify.lnk",
            "Uninstall Spotify.lnk",
            "Google Chrome.lnk",
            "Chrome Remote Desktop.lnk",
            "Notepad++.lnk",
            "WordPad.lnk",
            "Microsoft Word.lnk",
            "Remote Desktop Connection.lnk",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        let name = |q| best_shortcut(q, &c).map(|p| p.to_string_lossy().into_owned());
        assert_eq!(name("spotify").as_deref(), Some("Spotify.lnk"));
        // Seen in the tool log: "Chrome" opened Chrome Remote Desktop.
        assert_eq!(name("Chrome").as_deref(), Some("Google Chrome.lnk"));
        assert_eq!(name("word").as_deref(), Some("Microsoft Word.lnk"));
        assert_eq!(name("google").as_deref(), Some("Google Chrome.lnk")); // prefix
        assert_eq!(name("remote").as_deref(), Some("Remote Desktop Connection.lnk"));
        assert_eq!(name("notepad").as_deref(), Some("Notepad++.lnk"));
        assert_eq!(name("zoom"), None);
    }

    #[test]
    fn screenshot_scaling_maps_back_to_screen() {
        assert_eq!(fit_width(1920, 1080, 1280), (1280, 720));
        assert_eq!(fit_width(1024, 768, 1280), (1024, 768));
        let shot = Shot { origin_x: 0, origin_y: 0, scale: 1.5, width: 1280, height: 720 };
        assert_eq!(shot.to_screen(640.0, 360.0), (960, 540));
        assert_eq!(shot.to_screen(5000.0, -3.0), (1919, 0), "clamped into the screen");
    }

    #[test]
    fn key_specs_parse() {
        assert_eq!(parse_keys("ctrl+l").unwrap(), vec![Key::Control, Key::Unicode('l')]);
        assert_eq!(parse_keys("Enter").unwrap(), vec![Key::Return]);
        assert_eq!(parse_keys("alt+F4").unwrap(), vec![Key::Alt, Key::F4]);
        assert!(parse_keys("ctrl+banana").is_err());
        assert!(parse_keys("").is_err());
    }

    #[test]
    fn delete_refuses_relative_and_system_paths() {
        assert!(delete_file("notes.txt").is_err());
        assert!(delete_file("C:\\Windows\\notepad.exe").is_err());
        assert!(delete_file("C:\\").is_err());
    }
}

#[cfg(test)]
mod real {
    /// Takes a real screenshot (kept in memory only): `cargo test --lib real_screenshot -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_screenshot() {
        let last = std::sync::Mutex::new(None);
        let t = std::time::Instant::now();
        let out = super::screenshot(&last, None).unwrap();
        let shot = last.lock().unwrap().unwrap();
        let img = out.image.unwrap();
        println!("{} | {:?} | jpeg base64 {} KB | {:?}", out.text, shot, img.base64.len() / 1024, t.elapsed());
        assert!(shot.width <= super::SHOT_MAX_WIDTH);
        assert!(img.base64.len() < 1_500_000);
        let center = shot.to_screen(shot.width as f64 / 2.0, shot.height as f64 / 2.0);
        println!("center of screenshot -> screen {center:?}");
    }
}
