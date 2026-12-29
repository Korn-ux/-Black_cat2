//! The tester's view of one project folder (agent-test): list its files and
//! read them, never outside the folder the user approved for the job, and
//! never files that hold keys or tokens (files::read_blocked).

use std::path::{Component, Path, PathBuf};

/// Folders that are built, downloaded or tool state, not the project's code.
pub const SKIP_DIRS: &[&str] = &[
    "node_modules", "target", ".git", "dist", "build", "out", ".next", ".nuxt", ".svelte-kit", ".venv", "venv", "env",
    "__pycache__", ".pytest_cache", ".mypy_cache", ".idea", ".vs", ".vscode", "coverage", ".turbo", ".cache", "bin", "obj",
];
const LIST_MAX: usize = 400;
const DEPTH_MAX: usize = 6;
/// Characters per project_read (a long file comes in slices: the job's prompt stays small).
pub const READ_CHARS: usize = 8_000;

/// A folder the tester may be given: an existing folder that isn't a drive
/// root, Windows, Program Files, app data or the user's whole home folder.
pub fn check_root(raw: &str, home: &Path) -> Result<PathBuf, String> {
    let p = super::files::resolve(raw, home)?;
    let p = std::fs::canonicalize(&p).map_err(|_| format!("the project folder was not found: {raw}"))?;
    if !p.is_dir() {
        return Err(format!("not a folder: {raw}"));
    }
    let l = p.to_string_lossy().to_lowercase();
    let home_c = std::fs::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
    if p.parent().is_none() || p == home_c || l.contains("\\windows") || l.contains("\\program files") || l.contains("\\appdata\\") {
        return Err("give the project's own folder (not a whole drive, the home folder, Windows, Program Files or app data)".into());
    }
    Ok(p)
}

/// `rel` inside `root` (root must be canonical). No absolute paths, no way out.
pub fn inside(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel = rel.trim();
    let rel = rel.strip_prefix("./").or_else(|| rel.strip_prefix(".\\")).unwrap_or(rel);
    let rel = if rel.is_empty() { "." } else { rel };
    let raw = Path::new(rel);
    if raw.is_absolute() || rel.starts_with(['\\', '/']) || raw.components().any(|c| matches!(c, Component::Prefix(_) | Component::RootDir)) {
        return Err("give a path inside the project, like src\\main.rs".into());
    }
    let full = std::fs::canonicalize(root.join(raw)).map_err(|_| format!("not found in the project: {rel}"))?;
    if !full.starts_with(root) {
        return Err("that path leads outside the project folder".into());
    }
    Ok(full)
}

/// The project's files under `rel`, as paths relative to the root, skipping SKIP_DIRS.
pub fn list(root: &Path, rel: &str) -> Result<String, String> {
    let start = inside(root, rel)?;
    if !start.is_dir() {
        return Err("that is a file; use project_read".into());
    }
    let mut out = Vec::new();
    let mut more = 0usize;
    walk(root, &start, 0, &mut out, &mut more);
    let shown = start.strip_prefix(root).map(|p| p.display().to_string()).unwrap_or_default();
    let shown = if shown.is_empty() { ".".to_string() } else { shown };
    let tail = if more > 0 { format!("\n…and {more} more (list a subfolder to see them)") } else { String::new() };
    Ok(format!("Project files under {shown} ({} shown; skipped: {}):\n{}{tail}", out.len(), SKIP_DIRS.join(", "), out.join("\n")))
}

fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<String>, more: &mut usize) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name().to_string_lossy().to_lowercase());
    for e in entries {
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(kind) = e.file_type() else { continue };
        let path = e.path();
        let rel = path.strip_prefix(root).map(|p| p.display().to_string()).unwrap_or_else(|_| name.clone());
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            if SKIP_DIRS.contains(&name.to_lowercase().as_str()) {
                continue;
            }
            if out.len() < LIST_MAX {
                out.push(format!("{rel}\\"));
            } else {
                *more += 1;
            }
            if depth + 1 < DEPTH_MAX {
                walk(root, &path, depth + 1, out, more);
            }
        } else if out.len() < LIST_MAX {
            let size = e.metadata().map(|m| m.len()).unwrap_or(0);
            let mark = if super::files::read_blocked(&path) { " (secret: not readable)" } else { "" };
            out.push(format!("{rel} ({} KB){mark}", size.div_ceil(1024)));
        } else {
            *more += 1;
        }
    }
}

/// A canonical path as people write it (without Windows' \? prefix).
pub fn display(p: &Path) -> String {
    let s = p.to_string_lossy();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
}

/// One project file, as data (same rules and format as read_file).
pub fn read(root: &Path, rel: &str, start_line: usize) -> Result<String, String> {
    let p = inside(root, rel)?;
    super::files::read_file_max(&p, start_line, READ_CHARS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> (tempdir::Dir, PathBuf) {
        let d = tempdir::Dir::new("proj");
        let root = d.path().to_path_buf();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("node_modules/x")).unwrap();
        std::fs::write(root.join("src/main.ts"), "export const ok = 1;\n").unwrap();
        std::fs::write(root.join("node_modules/x/index.js"), "junk").unwrap();
        std::fs::write(root.join(".env"), "API_KEY=secret").unwrap();
        std::fs::write(root.join("package.json"), "{\"scripts\":{\"test\":\"vitest\"}}").unwrap();
        let root = std::fs::canonicalize(root).unwrap();
        (d, root)
    }

    #[test]
    fn lists_the_code_not_the_downloads() {
        let (_d, root) = project();
        let l = list(&root, ".").unwrap();
        assert!(l.contains("src\\main.ts") && l.contains("package.json"), "{l}");
        assert!(!l.contains("index.js"), "node_modules skipped: {l}");
        assert!(l.contains(".env (") && l.contains("secret: not readable"));
    }

    #[test]
    fn reads_inside_only_and_never_secrets() {
        let (d, root) = project();
        assert!(read(&root, "src\\main.ts", 1).unwrap().contains("export const ok"));
        assert!(read(&root, "./src/main.ts", 1).is_ok());
        assert!(read(&root, ".env", 1).unwrap_err().contains("keys"));
        let outside = d.path().parent().unwrap().join(format!("outside-{}.txt", std::process::id()));
        std::fs::write(&outside, "x").unwrap();
        let name = outside.file_name().unwrap().to_string_lossy().into_owned();
        assert!(read(&root, &format!("..\\{name}"), 1).is_err());
        assert!(read(&root, &format!("src\\..\\..\\{name}"), 1).is_err());
        let _ = std::fs::remove_file(outside);
        assert!(read(&root, "C:\\Windows\\win.ini", 1).is_err());
        assert!(inside(&root, "\\Windows").is_err() && inside(&root, "/etc").is_err());
    }

    #[test]
    fn roots_must_be_a_project_folder() {
        let (_d, root) = project();
        let home = std::env::temp_dir();
        assert!(check_root(env!("CARGO_MANIFEST_DIR"), &home).is_ok());
        assert!(check_root(&root.to_string_lossy(), &home).unwrap_err().contains("app data"), "temp is under AppData");
        assert!(check_root("C:\\", &home).is_err());
        assert!(check_root("C:\\Windows", &home).is_err());
        assert!(check_root("C:\\no\\such\\folder", &home).is_err());
    }
}

/// A throwaway folder for tests (removed when dropped).
#[cfg(test)]
pub(crate) mod tempdir {
    pub struct Dir(std::path::PathBuf);
    impl Dir {
        pub fn new(tag: &str) -> Self {
            let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
            let p = std::env::temp_dir().join(format!("black-cat-{tag}-{}-{nanos}", std::process::id()));
            std::fs::create_dir_all(&p).unwrap();
            Dir(p)
        }
        pub fn path(&self) -> &std::path::Path {
            &self.0
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
