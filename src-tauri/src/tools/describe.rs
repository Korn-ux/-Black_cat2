//! One line describing a call, for the step list and the Allow/Deny card.

use super::catalog::find;
use serde_json::Value;

pub fn describe(name: &str, input: &Value) -> String {
    let s = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let label = find(name).map_or(name, |t| t.label);
    let detail = match name {
        "open_website" => s("url"),
        "search_youtube" => s("query"),
        "search_web" => s("query"),
        "fetch_url" => s("url"),
        "adjust_blackcat" => "ປັບຕັ້ງຄ່າໜ້າຈໍ/ເພງ/ສຽງ".into(),
        "diagnose_blackcat" => "ກວດສະຖານະລະບົບ Black Cat".into(),
        "propose_self_fix" => format!("{} — {}", s("area"), s("issue")),
        "git_commit_push" => {
            let push = input.get("push").and_then(Value::as_bool) == Some(true);
            format!("{}{}", s("message"), if push { " (+ push)" } else { "" })
        }
        "release_version" => format!("v{} — {}", s("version"), s("notes")),
        "probe_url" => format!("{} {}", if s("method").is_empty() { "GET".to_string() } else { s("method") }, s("url")),
        "run_check" => s("command"),
        "project_files" | "project_read" => s("path"),
        "dispatch_agent" => {
            let model = s("model");
            if model.is_empty() {
                format!("agent-{} · {}", s("agent"), s("title"))
            } else {
                format!("agent-{} ({model}) · {}", s("agent"), s("title"))
            }
        }
        "run_team_workflow" => {
            let count = input.get("steps").and_then(Value::as_array).map_or(0, Vec::len);
            format!("{} ({count} ຂັ້ນ)", s("title"))
        }
        "configure_team_agent" => {
            if input.get("reset_brain").and_then(Value::as_bool) == Some(true) {
                format!("{} → ສະໝອງຫຼັກ", s("agent"))
            } else {
                let target = [s("provider"), s("model")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("/");
                format!("{} → {target}", s("agent"))
            }
        }
        "get_news" => [s("topic"), s("query")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · "),
        "open_app" => s("name"),
        "media_control" | "volume" | "power" => {
            let steps = input.get("steps").and_then(Value::as_f64).map(|n| format!(" ×{n}")).unwrap_or_default();
            format!("{}{steps}", s("action"))
        }
        "click" => format!(
            "({}, {}){}",
            input.get("x").and_then(Value::as_f64).unwrap_or(0.0).round(),
            input.get("y").and_then(Value::as_f64).unwrap_or(0.0).round(),
            if input.get("double").and_then(Value::as_bool) == Some(true) { " ×2" } else { "" }
        ),
        "type_text" => format!("“{}”", super::exec::truncate(&s("text"), 60)),
        "click_element" => {
            let w = s("window");
            if w.is_empty() { format!("“{}”", s("name")) } else { format!("“{}” · {w}", s("name")) }
        }
        "scroll" => {
            let n = input.get("amount").and_then(Value::as_i64).map(|n| format!(" ×{n}")).unwrap_or_default();
            format!("{}{n}", s("direction"))
        }
        "drag" => {
            let f = |k: &str| input.get(k).and_then(Value::as_f64).unwrap_or(0.0).round();
            format!("({}, {}) → ({}, {})", f("from_x"), f("from_y"), f("to_x"), f("to_y"))
        }
        "plan_task" => s("goal"),
        "press_keys" => s("keys"),
        "run_terminal" => super::exec::truncate(&s("command"), 120),
        "delete_file" => s("path"),
        "read_window" => s("window"),
        "save_note" => format!("{} / {}", s("section"), s("title")),
        "read_note" => s("name"),
        "search_notes" => s("query"),
        "remember" => format!("“{}”", super::exec::truncate(&s("fact"), 80)),
        "forget" => s("text"),
        "read_file" | "list_folder" => s("path"),
        "write_file" => {
            let warn = if input.get("overwrite").and_then(Value::as_bool) == Some(true) { " ⚠ ຂຽນທັບໄຟລ໌ເກົ່າ" } else { "" };
            format!("{}{warn}", s("path"))
        }
        "install_skill" => {
            let warn = if input.get("replace").and_then(Value::as_bool) == Some(true) { " ⚠ ແທນ skill ເກົ່າ" } else { "" };
            format!("{}{warn}", s("name"))
        }
        "create_agent" => format!("{} ({})", s("label"), s("id")),
        "generate_image" => {
            let t = s("title");
            if t.is_empty() { super::exec::truncate(&s("prompt"), 60) } else { t }
        }
        _ => String::new(),
    };
    if detail.is_empty() { label.to_string() } else { format!("{label}: {detail}") }
}
