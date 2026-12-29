//! Smoke check for the team, inside the real app (AppHandle, job queue,
//! tool state, approval flow) with a fake brain: a job is queued, drafted,
//! checked by agent-devil, reaches the save card, and is cancelled there.
//! Nothing is saved and no real AI service is called.

use crate::brain::agents::run::{self, Job};
use crate::brain::agents::{Agent, Stage};
use crate::brain::Settings;
use std::io::{Read, Write};
use std::time::{Duration, Instant};
use tauri::AppHandle;

/// An OpenAI-style server that streams `replies` in order, one per request.
fn fake_brain(replies: Vec<&'static str>) -> std::io::Result<String> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let base = format!("http://{}/v1", listener.local_addr()?);
    std::thread::spawn(move || {
        for text in replies {
            let Ok((mut sock, _)) = listener.accept() else { return };
            read_request(&mut sock);
            let chunk = serde_json::json!({ "choices": [{ "delta": { "content": text } }] });
            let body = format!("data: {chunk}\n\ndata: {{\"choices\":[{{\"delta\":{{}},\"finish_reason\":\"stop\"}}]}}\n\ndata: [DONE]\n\n");
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            let _ = sock.write_all(resp.as_bytes());
        }
    });
    Ok(base)
}

fn read_request(sock: &mut std::net::TcpStream) {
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
}

/// Wait until the job is at a stage `want` accepts (or has finished).
async fn wait_for(app: &AppHandle, id: u64, want: impl Fn(&Stage) -> bool, limit: Duration) -> Result<Stage, String> {
    let started = Instant::now();
    loop {
        let stage = run::stage_of(app, id).ok_or("the job vanished")?;
        if want(&stage) || stage.finished() {
            return Ok(stage);
        }
        if started.elapsed() > limit {
            return Err(format!("stuck at {stage:?}"));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

pub async fn check_team(app: &AppHandle) -> Result<String, String> {
    let draft = "# ທົດສອບທີມ\n\nງານທົດສອບຂອງ smoke test: ທີມໄດ້ຮັບວຽກ, ຂຽນ, ຜ່ານການກວດ ແລະ ໄປຮອດບັດຂໍບັນທຶກ.";
    let base = fake_brain(vec![draft, r#"{"pass": true, "problems": []}"#]).map_err(|e| e.to_string())?;
    let settings = Settings { provider: "custom".into(), base_url: base, model: "smoke".into(), share_apps: false };
    let job = Job { title: "smoke test".into(), brief: "Write two lines about the team for a smoke test.".into(), section: "notes".into(), project: None, start_round: 0, resume_feedback: None, custom_label: None, custom_prompt: None };
    let id = run::start(app, Agent::Creative, job, settings, None)?;

    let at = wait_for(app, id, |s| matches!(s, Stage::Saving), Duration::from_secs(30)).await?;
    if at != Stage::Saving {
        return Err(format!("expected the save card, got {at:?}"));
    }
    run::cancel_job(app, id);
    let end = wait_for(app, id, |s| matches!(s, Stage::Cancelled), Duration::from_secs(5)).await?;
    if end != Stage::Cancelled {
        return Err(format!("cancel ended at {end:?}"));
    }
    Ok("queue → draft → agent-devil → save card → cancel (fake brain)".into())
}
