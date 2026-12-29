//! Skills: folders the user installs, each with a SKILL.md whose front matter
//! names and describes it. Black Cat sees the list (name + description) and reads a
//! skill's full instructions with the `read_skill` tool only when it fits the
//! request. The user installs skills here; Black Cat can also write one when the
//! user asks (the `install_skill` tool, which asks every time and never
//! replaces an existing skill unless told to).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

/// Longest skill text handed to the model.
const MAX_SKILL_CHARS: usize = 20_000;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Skill {
    /// Folder name (also how the model refers to it).
    pub id: String,
    pub name: String,
    pub description: String,
    pub enabled: bool,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct SkillSettings {
    disabled: Vec<String>,
}

pub fn dir(app: &AppHandle) -> Option<PathBuf> {
    let d = app.path().app_data_dir().ok()?.join("skills");
    std::fs::create_dir_all(&d).ok()?;
    Some(d)
}

/// `name:` / `description:` from a `---` front-matter block (simple YAML lines).
pub fn front_matter(text: &str) -> (Option<String>, Option<String>) {
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return (None, None);
    }
    let (mut name, mut desc) = (None, None);
    for l in lines {
        let l = l.trim();
        if l == "---" {
            break;
        }
        let unquote = |v: &str| v.trim().trim_matches('"').trim_matches('\'').to_string();
        if let Some(v) = l.strip_prefix("name:") {
            name = Some(unquote(v));
        } else if let Some(v) = l.strip_prefix("description:") {
            desc = Some(unquote(v));
        }
    }
    (name.filter(|s| !s.is_empty()), desc.filter(|s| !s.is_empty()))
}

fn disabled(app: &AppHandle) -> Vec<String> {
    crate::settings::load::<SkillSettings>(app, "skills").unwrap_or_default().disabled
}

pub fn list(app: &AppHandle) -> Vec<Skill> {
    let Some(root) = dir(app) else { return Vec::new() };
    let off = disabled(app);
    let mut out: Vec<Skill> = std::fs::read_dir(&root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let id = e.file_name().to_string_lossy().into_owned();
            let text = std::fs::read_to_string(e.path().join("SKILL.md")).ok()?;
            let (name, description) = front_matter(&text);
            Some(Skill {
                name: name.unwrap_or_else(|| id.clone()),
                description: description.unwrap_or_default(),
                enabled: !off.contains(&id),
                id,
            })
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// The list shown to the model (enabled skills only), or "" when there are none.
pub fn prompt_block(app: &AppHandle) -> String {
    let on: Vec<String> = list(app)
        .into_iter()
        .filter(|s| s.enabled)
        .map(|s| format!("- {}: {}", s.id, if s.description.is_empty() { &s.name } else { &s.description }))
        .collect();
    if on.is_empty() {
        String::new()
    } else {
        format!("<skills>\n{}\n</skills>", on.join("\n"))
    }
}

/// Full instructions of one enabled skill (for the `read_skill` tool).
pub fn read(app: &AppHandle, id: &str) -> Result<String, String> {
    let skill = list(app).into_iter().find(|s| s.id == id).ok_or_else(|| format!("no skill called {id}"))?;
    if !skill.enabled {
        return Err(format!("the skill {id} is turned off"));
    }
    let folder = dir(app).ok_or("no skills folder")?.join(&skill.id);
    let text = std::fs::read_to_string(folder.join("SKILL.md")).map_err(|e| e.to_string())?;
    let mut out: String = text.chars().take(MAX_SKILL_CHARS).collect();
    if text.chars().count() > MAX_SKILL_CHARS {
        out.push_str("\n…(cut)");
    }
    // Mention other files in the folder (not their contents).
    let others: Vec<String> = std::fs::read_dir(&folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n != "SKILL.md")
        .collect();
    if !others.is_empty() {
        out.push_str(&format!("\n\n(Other files in this skill: {})", others.join(", ")));
    }
    Ok(out)
}

/// A safe folder name from a skill's name.
pub fn slug(s: &str) -> String {
    let mut out: String = s
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c.to_ascii_lowercase() } else { '-' })
        .collect();
    while out.contains("--") {
        out = out.replace("--", "-");
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() { "skill".into() } else { out }
}

fn copy_dir(from: &Path, to: &Path, depth: usize) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.flatten() {
        let p = e.path();
        // Skip links so a skill folder can't pull in files from elsewhere.
        if e.file_type()?.is_symlink() {
            continue;
        }
        if p.is_dir() {
            if depth < 4 {
                copy_dir(&p, &to.join(e.file_name()), depth + 1)?;
            }
        } else {
            std::fs::copy(&p, to.join(e.file_name()))?;
        }
    }
    Ok(())
}

/// Copy a skill in: a folder holding SKILL.md, or a single .md file.
pub fn install_from(app: &AppHandle, src: &Path) -> Result<String, String> {
    let root = dir(app).ok_or("no skills folder")?;
    let (text, is_dir) = if src.is_dir() {
        (std::fs::read_to_string(src.join("SKILL.md")).map_err(|_| "this folder has no SKILL.md".to_string())?, true)
    } else {
        (std::fs::read_to_string(src).map_err(|e| e.to_string())?, false)
    };
    let (name, _) = front_matter(&text);
    let base = name.or_else(|| src.file_stem().map(|s| s.to_string_lossy().into_owned())).unwrap_or_default();
    let id = slug(&base);
    let dest = root.join(&id);
    if dest.exists() {
        std::fs::remove_dir_all(&dest).map_err(|e| e.to_string())?;
    }
    if is_dir {
        copy_dir(src, &dest, 0).map_err(|e| e.to_string())?;
    } else {
        std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
        std::fs::write(dest.join("SKILL.md"), text).map_err(|e| e.to_string())?;
    }
    Ok(id)
}

/// A skill Black Cat wrote: SKILL.md with front matter, in its own folder.
pub fn write_skill(root: &Path, name: &str, description: &str, instructions: &str, replace: bool) -> Result<String, String> {
    let one_line = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").replace("---", "—");
    let (name, description) = (one_line(name), one_line(description));
    if name.is_empty() || description.is_empty() || instructions.trim().is_empty() {
        return Err("a skill needs a name, a description and instructions".into());
    }
    if instructions.chars().count() > MAX_SKILL_CHARS {
        return Err(format!("instructions too long (max {MAX_SKILL_CHARS} characters)"));
    }
    let id = slug(&name);
    let dest = root.join(&id);
    if dest.exists() && !replace {
        return Err(format!("a skill \"{id}\" already exists. Only if the user wants it replaced, call again with replace true"));
    }
    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    let text = format!("---\nname: {name}\ndescription: {description}\n---\n\n{}\n", instructions.trim());
    std::fs::write(dest.join("SKILL.md"), text).map_err(|e| e.to_string())?;
    Ok(id)
}

pub fn install_text(app: &AppHandle, name: &str, description: &str, instructions: &str, replace: bool) -> Result<String, String> {
    let root = dir(app).ok_or("no skills folder")?;
    let id = write_skill(&root, name, description, instructions, replace)?;
    Ok(format!("installed the skill \"{id}\"; it is now in <skills> and can be read with read_skill"))
}

// ------------------------------------------------------------------ commands

#[tauri::command]
pub fn skills_list(app: AppHandle) -> Vec<Skill> {
    list(&app)
}

#[tauri::command]
pub fn skills_set_enabled(app: AppHandle, id: String, enabled: bool) -> Result<(), String> {
    let mut s = crate::settings::load::<SkillSettings>(&app, "skills").unwrap_or_default();
    s.disabled.retain(|d| d != &id);
    if !enabled {
        s.disabled.push(id);
    }
    crate::settings::save(&app, "skills", &s)
}

#[tauri::command]
pub fn skills_remove(app: AppHandle, id: String) -> Result<(), String> {
    if id.is_empty() || id.contains(['/', '\\', '.']) {
        return Err("bad skill id".into());
    }
    let path = dir(&app).ok_or("no skills folder")?.join(&id);
    trash::delete(&path).map_err(|e| e.to_string())
}

/// Pick a folder (or, with `file`, a .md file) and install it.
#[tauri::command]
pub async fn skills_install(app: AppHandle, file: bool) -> Result<Option<String>, String> {
    let app2 = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let d = app2.dialog().file().set_title("ເລືອກ skill");
        if file {
            d.add_filter("Skill (Markdown)", &["md"]).blocking_pick_file()
        } else {
            d.blocking_pick_folder()
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(p) = picked else { return Ok(None) };
    let path = p.into_path().map_err(|e| e.to_string())?;
    install_from(&app, &path).map(Some)
}

#[tauri::command]
pub fn skills_open_folder(app: AppHandle) -> Result<(), String> {
    let d = dir(&app).ok_or("no skills folder")?;
    app.opener().open_path(d.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_skills_round_trip_and_are_not_replaced_by_accident() {
        let root = std::env::temp_dir().join(format!("blackcat-skills-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let id = write_skill(&root, "Car Repair Log", "Log a repair\n---evil: yes", "1. Ask for the car.\n2. Save to cars.", false).unwrap();
        assert_eq!(id, "car-repair-log");
        let text = std::fs::read_to_string(root.join(&id).join("SKILL.md")).unwrap();
        assert_eq!(front_matter(&text), (Some("Car Repair Log".into()), Some("Log a repair —evil: yes".into())));
        assert!(text.ends_with("1. Ask for the car.\n2. Save to cars.\n"));
        assert!(write_skill(&root, "car repair log", "d", "i", false).unwrap_err().contains("already exists"));
        assert!(write_skill(&root, "car repair log", "d", "new", true).is_ok());
        assert!(write_skill(&root, "", "d", "i", false).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn reads_front_matter() {
        let t = "---\nname: youtube-dj\ndescription: \"Pick music on YouTube by mood\"\n---\n# Steps\n...";
        assert_eq!(front_matter(t), (Some("youtube-dj".into()), Some("Pick music on YouTube by mood".into())));
        assert_eq!(front_matter("# no front matter"), (None, None));
    }

    #[test]
    fn slugs_are_safe_folder_names() {
        assert_eq!(slug("YouTube DJ!"), "youtube-dj");
        assert_eq!(slug("../../etc"), "etc");
        assert_eq!(slug("ສຽງ"), "ສຽງ");
        assert_eq!(slug("..."), "skill");
    }
}
