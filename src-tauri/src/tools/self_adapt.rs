//! Black Cat's safe self-adaptation tools:
//! - Level 1 (`adjust_blackcat`, `diagnose_blackcat`): instant runtime self-control
//!   (compact mode, music tag toggle, voice mute/quiet, character scale/speed,
//!   and reading her own checkpoints/timing/eval health).
//! - Level 2 (`propose_self_fix`): dispatches her dev+test team to propose and
//!   verify code fixes for her own repo while keeping Immutable Core files locked.

use crate::brain::agents::workflow;
use crate::brain::commands::BrainState;
use crate::brain::mode;
use crate::settings;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager};

/// Immutable Core source files that self-fix workflows must never overwrite.
const IMMUTABLE_CORE_SUFFIXES: &[&str] = &[
    r"src-tauri\src\tools\mod.rs",
    r"src-tauri\src\tools\catalog.rs",
    r"src-tauri\src\tools\files.rs",
    r"src-tauri\src\tools\validate.rs",
    r"src-tauri\src\brain\secrets.rs",
];

pub fn is_immutable_core(path: &Path) -> bool {
    let norm = path.to_string_lossy().replace('/', "\\").to_lowercase();
    IMMUTABLE_CORE_SUFFIXES.iter().any(|s| norm.ends_with(s))
}

/// Level 1: adjust Black Cat's own UI, music tag, voice quiet mode, or character settings.
pub fn adjust_blackcat(app: &AppHandle, input: &Value) -> Result<String, String> {
    let mut changes: Vec<String> = Vec::new();

    if let Some(show) = input.get("show_player").and_then(Value::as_bool) {
        settings::set_show_player(app.clone(), show)?;
        changes.push(if show { "show_player=on (ເປີດແທັກເພງ)" } else { "show_player=off (ປິດແທັກເພງ)" }.into());
    }

    if let Some(quiet) = input.get("quiet").and_then(Value::as_bool) {
        settings::set_quiet(app.clone(), quiet)?;
        changes.push(if quiet { "quiet=on (ປິດສຽງເວົ້າ)" } else { "quiet=off (ເປີດສຽງເວົ້າ)" }.into());
    }

    if let Some(compact) = input.get("compact").and_then(Value::as_bool) {
        let _ = app.emit("chat-compact-set", compact);
        changes.push(if compact { "compact=on (ຫຍໍ້ກ່ອງແຊັດ)" } else { "compact=off (ຂະຫຍາຍກ່ອງແຊັດ)" }.into());
    }

    let scale = input.get("scale").and_then(Value::as_f64).map(|v| v as f32);
    let speed = input.get("speed").and_then(Value::as_f64).map(|v| v as f32);
    let sunglasses = input.get("sunglasses").and_then(Value::as_bool);
    if scale.is_some() || speed.is_some() || sunglasses.is_some() {
        let mut ch = settings::character(app);
        if let Some(s) = scale {
            ch.scale = s.clamp(0.6, 1.6);
            changes.push(format!("scale={:.2}", ch.scale));
        }
        if let Some(sp) = speed {
            ch.speed = sp.clamp(0.5, 2.0);
            changes.push(format!("speed={:.2}", ch.speed));
        }
        if let Some(sg) = sunglasses {
            ch.sunglasses = sg;
            changes.push(format!("sunglasses={sg}"));
        }
        settings::character_save(app.clone(), ch)?;
    }

    if changes.is_empty() {
        return Err("specify at least one setting to adjust: show_player, quiet, compact, scale, speed, or sunglasses".into());
    }
    Ok(format!("Adjusted Black Cat settings: {}", changes.join(", ")))
}

/// Level 1: inspect Black Cat's own runtime health (settings, active brain,
/// interrupted checkpoints, recent timing/cutoffs, and team eval health).
pub fn diagnose_blackcat(app: &AppHandle) -> Result<String, String> {
    let g = settings::general(app);
    let ch = settings::character(app);
    let brain = app.state::<BrainState>();
    let mem = brain.mem();
    let (tier, active_brain) = mode::active(app, &mem);
    let brain_desc = active_brain
        .map(|s| format!("{}/{}", s.provider, s.model))
        .unwrap_or_else(|| "not configured".into());

    let checkpoints = mem.list_checkpoints().unwrap_or_default();
    let cp_lines = if checkpoints.is_empty() {
        "none".to_string()
    } else {
        checkpoints
            .iter()
            .take(5)
            .map(|c| format!("- [{}] {} (last error: {})", c.kind, c.title, c.error))
            .collect::<Vec<_>>()
            .join("\n")
    };

    let stats = mem.role_stats().unwrap_or_default();
    let stat_lines = if stats.is_empty() {
        "no team eval runs yet".to_string()
    } else {
        stats
            .iter()
            .map(|s| {
                format!(
                    "- agent-{}: {:.1}% pass ({}/{}, avg_fixes={:.2}){}",
                    s.agent_id,
                    s.success_rate,
                    s.passed_runs,
                    s.total_runs,
                    s.avg_fixes,
                    if s.needs_attention { " [NEEDS ATTENTION]" } else { "" }
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };

    // Last 5 timing entries (helps spot slow startups, timeouts, or cutoffs).
    let timing_tail = app
        .path()
        .app_data_dir()
        .ok()
        .and_then(|d| std::fs::read_to_string(d.join("timing.jsonl")).ok())
        .map(|raw| {
            let lines: Vec<&str> = raw.lines().rev().take(5).collect();
            lines.into_iter().rev().collect::<Vec<_>>().join("\n")
        })
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "no timing log yet".into());

    Ok(format!(
        "Black Cat Self-Diagnostics:\n\
         - Active brain ({tier:?}): {brain_desc}\n\
         - UI: show_player={}, quiet={}, scale={:.2}, speed={:.2}\n\
         - Interrupted checkpoints:\n{cp_lines}\n\
         - Team eval health:\n{stat_lines}\n\
         - Recent timing.jsonl (last 5):\n{timing_tail}",
        g.show_player, g.quiet, ch.scale, ch.speed
    ))
}

fn default_self_repo() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        for anc in exe.ancestors() {
            if anc.join("src-tauri").join("Cargo.toml").is_file() && anc.join("package.json").is_file() {
                return Some(anc.to_path_buf());
            }
        }
    }
    None
}

/// Level 2: dispatch a guarded 2-step self-healing workflow (agent-dev -> agent-test)
/// to investigate and propose a tested fix in Black Cat's own repository.
pub fn propose_self_fix(app: &AppHandle, input: &Value) -> Result<String, String> {
    let issue = input.get("issue").and_then(Value::as_str).unwrap_or("").trim();
    if issue.chars().count() < 8 {
        return Err("describe the issue to fix clearly (at least 8 characters)".into());
    }
    let area = input.get("area").and_then(Value::as_str).unwrap_or("general").trim();
    let project_raw = input.get("project").and_then(Value::as_str).unwrap_or("").trim();
    let project = if !project_raw.is_empty() {
        project_raw.to_string()
    } else {
        default_self_repo()
            .ok_or_else(|| "could not locate Black Cat source folder; pass `project` with the full repo path".to_string())?
            .to_string_lossy()
            .into_owned()
    };

    let dev_brief = format!(
        "Investigate and fix this Black Cat issue (area: {area}):\n{issue}\n\n\
         Immutable Core Guardrails (STRICT):\n\
         - NEVER modify security/permission core files: tools/mod.rs, tools/catalog.rs, tools/files.rs, tools/validate.rs, brain/secrets.rs.\n\
         - NEVER weaken approval cards, emergency stop, or secret blocks.\n\
         - Read the relevant source files first, keep edits minimal and modular, and write/update unit tests."
    );
    let test_brief = format!(
        "Verify the proposed fix for Black Cat (area: {area}): {issue}\n\
         Run type-check, Vitest (`npm test`), and Rust tests (`cargo test --lib`) using run_check, \
         and confirm no Immutable Core guardrails were weakened."
    );

    let wf_input = json!({
        "title": format!("Self-Fix: {area}"),
        "steps": [
            {
                "agent": "dev",
                "title": format!("Fix {area}"),
                "brief": dev_brief,
                "project": project,
                "section": "documents",
                "save": true
            },
            {
                "agent": "test",
                "title": format!("Verify {area} fix"),
                "brief": test_brief,
                "project": project,
                "section": "documents",
                "save": true
            }
        ]
    });
    workflow::start_from_tool(app, &wf_input)
}

fn hidden_cmd(program: &str) -> std::process::Command {
    let mut cmd = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn resolve_repo(input: &Value) -> Result<PathBuf, String> {
    let raw = input.get("project").and_then(Value::as_str).unwrap_or("").trim();
    if !raw.is_empty() {
        let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
        return crate::tools::project::check_root(raw, &home);
    }
    default_self_repo().ok_or_else(|| "could not locate Black Cat repository; pass `project` with the full folder path".into())
}

pub fn is_valid_semver(v: &str) -> bool {
    let parts: Vec<&str> = v.trim().split('.').collect();
    parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.len() <= 5 && p.chars().all(|c| c.is_ascii_digit()))
}

fn run_capture(program: &str, args: &[&str], cwd: &Path) -> Result<String, String> {
    let out = hidden_cmd(program)
        .args(args)
        .current_dir(cwd)
        .output()
        .map_err(|e| format!("failed to run {program}: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if !out.status.success() {
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        return Err(format!("{program} {} failed: {}", args.first().copied().unwrap_or(""), detail));
    }
    Ok(if !stdout.is_empty() { stdout } else { stderr })
}

/// Stage all changes, commit with `message`, and optionally push to remote (always Ask-gated).
pub fn git_commit_push(input: &Value) -> Result<String, String> {
    let msg: String = input
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("")
        .replace(['\r', '\n'], " ")
        .trim()
        .chars()
        .take(200)
        .collect();
    if msg.chars().count() < 3 {
        return Err("commit message must be at least 3 characters".into());
    }
    let push = input.get("push").and_then(Value::as_bool).unwrap_or(false);
    let repo = resolve_repo(input)?;

    let status = run_capture("git", &["status", "--short"], &repo)?;
    if status.is_empty() {
        if push {
            let pushed = run_capture("git", &["push"], &repo)?;
            return Ok(format!("Working tree was already clean. Pushed existing commits:\n{pushed}"));
        }
        return Ok("Nothing to commit (working tree is clean).".into());
    }

    run_capture("git", &["add", "-A"], &repo)?;
    let commit_out = run_capture("git", &["commit", "-m", &msg], &repo)?;
    if push {
        let push_out = run_capture("git", &["push"], &repo)?;
        Ok(format!("Committed and pushed in {}:\n{commit_out}\n{push_out}", repo.display()))
    } else {
        Ok(format!("Committed in {} (not pushed yet):\n{commit_out}", repo.display()))
    }
}

/// Run `scripts/release.mjs <version> <notes>` to bump, build, sign, and publish a new release,
/// then optionally commit & push the version bump (always Ask-gated).
pub fn release_version(input: &Value) -> Result<String, String> {
    let version = input.get("version").and_then(Value::as_str).unwrap_or("").trim();
    if !is_valid_semver(version) {
        return Err("version must be x.y.z (e.g. 0.2.19)".into());
    }
    let notes: String = input
        .get("notes")
        .and_then(Value::as_str)
        .unwrap_or("")
        .replace(['\r', '\n'], " ")
        .trim()
        .chars()
        .take(400)
        .collect();
    let commit_and_push = input.get("commit_and_push").and_then(Value::as_bool).unwrap_or(true);
    let repo = resolve_repo(input)?;
    let script = repo.join("scripts").join("release.mjs");
    if !script.is_file() {
        return Err(format!("release script not found at {}", script.display()));
    }

    let script_str = script.to_string_lossy().into_owned();
    let release_out = run_capture("node", &[&script_str, version, &notes], &repo)?;
    let tail: String = release_out
        .lines()
        .rev()
        .take(12)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n");

    if commit_and_push {
        let bump_msg = format!("release: v{version}");
        let _ = run_capture("git", &["commit", "-am", &bump_msg], &repo)?;
        let push_out = run_capture("git", &["push"], &repo)?;
        Ok(format!("Released v{version} and pushed version bump:\n{tail}\n{push_out}"))
    } else {
        Ok(format!("Released v{version} (version bump not committed yet):\n{tail}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn immutable_core_paths_are_protected() {
        assert!(is_immutable_core(Path::new(r"C:\Users\me\Black_Cat\src-tauri\src\tools\mod.rs")));
        assert!(is_immutable_core(Path::new(r"C:/Users/me/Black_Cat/src-tauri/src/tools/catalog.rs")));
        assert!(is_immutable_core(Path::new(r"C:\Users\me\Black_Cat\src-tauri\src\brain\secrets.rs")));
        assert!(!is_immutable_core(Path::new(r"C:\Users\me\Black_Cat\src\media\NowPlaying.tsx")));
        assert!(!is_immutable_core(Path::new(r"C:\Users\me\Black_Cat\src\chat\ChatPanel.tsx")));
    }

    #[test]
    fn semver_validation_rejects_bad_or_shell_strings() {
        assert!(is_valid_semver("0.2.19"));
        assert!(is_valid_semver("1.0.0"));
        assert!(!is_valid_semver("v0.2.19"));
        assert!(!is_valid_semver("0.2"));
        assert!(!is_valid_semver("0.2.19; calc"));
        assert!(!is_valid_semver(""));
    }
}
