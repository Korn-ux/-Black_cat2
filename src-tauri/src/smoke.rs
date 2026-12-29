//! `Black Cat.exe --smoke-test`: start the real app, check the parts that
//! must work on any machine, print PASS/FAIL per line, exit 0 or 1.
//! Release builds have no console, so the report also goes to
//! %TEMP%\black-cat-smoke.txt. Uses temp folders and a fake local AI
//! server: no network, no keys, nothing of the user's is changed.

use crate::brain::openai::OpenAiCompat;
use crate::brain::{ChatRequest, Msg, Provider, Role};
use std::io::{Read, Write};
use std::path::PathBuf;
use tauri::AppHandle;

pub const FLAG: &str = "--smoke-test";

pub fn requested() -> bool {
    std::env::args().any(|a| a == FLAG)
}

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("black-cat-smoke-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let _ = std::fs::create_dir_all(&d);
    d
}

/// One canned OpenAI-style streaming reply: some text and a get_time call.
fn fake_ai_server() -> std::io::Result<String> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let base = format!("http://{}/v1", listener.local_addr()?);
    std::thread::spawn(move || {
        let Ok((mut sock, _)) = listener.accept() else { return };
        let mut buf = vec![0u8; 65536];
        let mut req = Vec::new();
        while let Ok(n) = sock.read(&mut buf) {
            if n == 0 {
                break;
            }
            req.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&req);
            if let Some(end) = text.find("\r\n\r\n") {
                let len = text[..end]
                    .lines()
                    .find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0)))
                    .unwrap_or(0);
                if req.len() >= end + 4 + len {
                    break;
                }
            }
        }
        let body = "data: {\"choices\":[{\"delta\":{\"content\":\"ສະບາຍດີ\"}}]}\n\n\
                    data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"type\":\"function\",\"function\":{\"name\":\"get_time\",\"arguments\":\"{}\"}}]}}]}\n\n\
                    data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n\
                    data: [DONE]\n\n";
        let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        let _ = sock.write_all(resp.as_bytes());
    });
    Ok(base)
}

fn check_assets(app: &AppHandle) -> Result<String, String> {
    let names = ["sprites/idle.png", "sprites/walk.png", "sprites/perch.png", "cursors/open.png"];
    if cfg!(debug_assertions) {
        // Dev builds serve the UI from Vite; look at the files instead.
        let public = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../public");
        for n in names {
            if !public.join(n).is_file() {
                return Err(format!("missing public/{n}"));
            }
        }
    } else {
        for n in names {
            app.asset_resolver().get(n.to_string()).ok_or_else(|| format!("{n} not bundled"))?;
        }
    }
    Ok(format!("{} images", names.len()))
}

fn check_memory() -> Result<String, String> {
    let d = temp_dir("memory");
    let mem = crate::brain::memory::Memory::open(&d).map_err(|e| e.to_string())?;
    let chat = mem.add(0, Role::User, "ສະບາຍດີ").map_err(|e| e.to_string())?;
    let n = mem.recent(chat).map_err(|e| e.to_string())?.len();
    crate::brain::memory::remember(&d.join("memories.md"), "smoke test fact")?;
    let _ = std::fs::remove_dir_all(&d);
    if n == 1 { Ok("SQLite + memories.md".into()) } else { Err(format!("expected 1 message, got {n}")) }
}

fn check_prompt() -> Result<String, String> {
    let p = crate::brain::prompt::stable(crate::brain::personality::DEFAULT);
    if p.contains("# How you talk") && p.contains("# Who you are") { Ok(format!("{} chars", p.chars().count())) } else { Err("prompt is missing a section".into()) }
}

async fn check_brain() -> Result<String, String> {
    let base = fake_ai_server().map_err(|e| e.to_string())?;
    let p = OpenAiCompat { http: reqwest::Client::new(), base_url: base, model: "smoke".into(), api_key: None };
    let req = ChatRequest {
        system_stable: crate::brain::prompt::stable(crate::brain::personality::DEFAULT),
        system_memory: String::new(),
        messages: vec![Msg::new(Role::User, "ຈັກໂມງແລ້ວ?")],
        max_tokens: 100,
        tools: crate::tools::catalog::TOOLS.iter().map(crate::tools::catalog::Tool::spec).collect(),
    };
    let reply = p.chat(req, &|_| {}).await.map_err(|e| e.to_string())?;
    match reply.calls.first() {
        Some(c) if reply.text == "ສະບາຍດີ" && c.name == "get_time" => Ok("stream + tool call from a mock server".into()),
        _ => Err(format!("unexpected reply: {:?} / {:?}", reply.text, reply.calls)),
    }
}

fn check_tools(app: &AppHandle) -> Result<String, String> {
    use crate::tools::{catalog, clamp, exec, Mode};
    let open = catalog::find("open_website").ok_or("no open_website")?;
    catalog::validate(&(open.schema)(), &serde_json::json!({ "url": "https://youtube.com" }))?;
    if clamp(catalog::Level::Danger, Mode::Auto) != Mode::Ask {
        return Err("a dangerous tool could run without asking".into());
    }
    let last = std::sync::Mutex::new(None);
    let ctx = exec::Ctx { app, local_time: "Monday 16 November, 12:00", last_shot: &last };
    let out = exec::run("get_time", &serde_json::json!({}), &ctx)?;
    if !out.text.contains("12:00") {
        return Err(format!("get_time said {:?}", out.text));
    }
    Ok(format!("{} tools, permissions, get_time", catalog::TOOLS.len()))
}

fn check_files() -> Result<String, String> {
    let d = temp_dir("files");
    let saved = crate::tools::notes_save_for_smoke(&d)?;
    let _ = std::fs::remove_dir_all(&d);
    Ok(saved)
}

fn check_news() -> Result<String, String> {
    let rss = r#"<rss version="2.0"><channel><title>T</title><item><title>Hello</title><link>https://a/1</link></item></channel></rss>"#;
    let src = crate::news::Source { name: "t".into(), url: "https://a".into(), topic: "world".into(), enabled: true };
    let items = crate::news::parse_feed(rss.as_bytes(), &src)?;
    if items.len() == 1 { Ok("RSS parser".into()) } else { Err(format!("{} items", items.len())) }
}

fn check_voice_models() -> Result<String, String> {
    let n = crate::voice::models::catalog().len();
    if n > 0 { Ok(format!("{n} pinned models")) } else { Err("voice model list is empty".into()) }
}

fn check_screen() -> Result<String, String> {
    if !cfg!(windows) {
        return Ok("skipped (not Windows)".into());
    }
    crate::tools::screen_text_list().map(|_| "UI Automation".into())
}

/// Run every check; returns the exit code.
pub async fn run(app: &AppHandle) -> i32 {
    let mut lines = Vec::new();
    let mut failed = 0;
    let mut record = |name: &str, r: Result<String, String>| {
        let line = match r {
            Ok(d) => format!("PASS  {name:<14} {d}"),
            Err(e) => {
                failed += 1;
                format!("FAIL  {name:<14} {e}")
            }
        };
        println!("{line}");
        lines.push(line);
    };
    record("assets", check_assets(app));
    record("memory", check_memory());
    record("prompt", check_prompt());
    record("brain (mock)", check_brain().await);
    record("tools", check_tools(app));
    record("notes", check_files());
    record("news", check_news());
    record("voice models", check_voice_models());
    record("screen", check_screen());
    record("team (mock)", crate::smoke_team::check_team(app).await);
    let total = lines.len();
    let summary = if failed == 0 { format!("SMOKE TEST: PASS ({total}/{total})") } else { format!("SMOKE TEST: FAIL ({failed} of {total} failed)") };
    println!("{summary}");
    lines.push(summary);
    let report = std::env::temp_dir().join("black-cat-smoke.txt");
    let _ = std::fs::write(&report, lines.join("\n") + "\n");
    if failed == 0 { 0 } else { 1 }
}
