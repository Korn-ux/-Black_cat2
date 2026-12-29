//! Pictures for the plan CLIs (Antigravity goes through ACP, see agy_acp.rs):
//! - Claude Code: `--input-format stream-json`, the prompt as one user
//!   message with image blocks (Anthropic's own content format).
//! - Codex: each picture saved in the run's folder, `--image <file>`.

use super::ImageData;
use base64::Engine;
use serde_json::json;
use std::path::Path;

/// Claude Code: switch stdin to one JSON user message.
pub fn claude_args(args: &mut Vec<String>) {
    args.push("--input-format".into());
    args.push("stream-json".into());
}

/// Claude Code's stdin: the transcript text, then the pictures.
pub fn claude_stdin(text: &str, images: &[&ImageData]) -> String {
    let mut content = vec![json!({ "type": "text", "text": text })];
    content.extend(
        images.iter().map(|i| json!({ "type": "image", "source": { "type": "base64", "media_type": i.media_type, "data": i.base64 } })),
    );
    json!({ "type": "user", "message": { "role": "user", "content": content } }).to_string() + "\n"
}

/// Codex: write the pictures into `dir` and add `--image <file>` for each,
/// before `-C` so the list of files ends at a flag (never at the "-" that
/// means "prompt from stdin").
pub fn codex_args(args: &mut Vec<String>, dir: &Path, images: &[&ImageData]) -> std::io::Result<()> {
    let at = args.iter().position(|a| a == "-C").unwrap_or(args.len());
    let mut add = Vec::new();
    for (n, img) in images.iter().enumerate() {
        let ext = if img.media_type.contains("png") { "png" } else { "jpg" };
        let path = dir.join(format!("picture-{}.{ext}", n + 1));
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(img.base64.as_bytes())
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(&path, bytes)?;
        add.push("--image".to_string());
        add.push(path.to_string_lossy().into_owned());
    }
    args.splice(at..at, add);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(media_type: &str) -> ImageData {
        ImageData { media_type: media_type.into(), base64: "aGk=".into() } // "hi"
    }

    #[test]
    fn claude_gets_one_user_message_with_image_blocks() {
        let (a, b) = (img("image/png"), img("image/jpeg"));
        let line = claude_stdin("ເບິ່ງຮູບນີ້", &[&a, &b]);
        assert!(line.ends_with('\n') && line.matches('\n').count() == 1, "one NDJSON line");
        let v: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
        assert_eq!(v["type"], "user");
        assert_eq!(v["message"]["content"][0]["text"], "ເບິ່ງຮູບນີ້");
        assert_eq!(v["message"]["content"][1]["source"]["media_type"], "image/png");
        assert_eq!(v["message"]["content"][2]["source"]["data"], "aGk=");
        let mut args = vec!["-p".to_string()];
        claude_args(&mut args);
        assert_eq!(args, ["-p", "--input-format", "stream-json"]);
    }

    #[test]
    fn codex_pictures_are_files_listed_before_the_folder_flag() {
        let dir = std::env::temp_dir().join(format!("blackcat-codex-img-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut args: Vec<String> = ["exec", "--json", "-C", "D:\\run", "--model", "m", "-"].iter().map(|s| s.to_string()).collect();
        let (a, b) = (img("image/png"), img("image/jpeg"));
        codex_args(&mut args, &dir, &[&a, &b]).unwrap();
        let p1 = dir.join("picture-1.png").to_string_lossy().into_owned();
        let p2 = dir.join("picture-2.jpg").to_string_lossy().into_owned();
        assert_eq!(args, ["exec", "--json", "--image", p1.as_str(), "--image", p2.as_str(), "-C", "D:\\run", "--model", "m", "-"]);
        assert_eq!(std::fs::read(&p1).unwrap(), b"hi");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
