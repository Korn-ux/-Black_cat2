//! Image generation tool (`generate_image`).
//!
//! Uses existing API keys from Windows Credential Manager (`brain::secrets`):
//! Gemini Image API first (`gemini-2.5-flash-image` -> Imagen fallback),
//! falling back to OpenAI Images API (`gpt-image-1` -> `dall-e-3`).
//! Saves PNG/JPEG/WebP files into `Documents\Black Cat\ງານສ້າງສັນ\images\`.

use base64::Engine;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::AppHandle;

const GEMINI_BASE: &str = "https://generativelanguage.googleapis.com/v1beta";
const OPENAI_IMAGES: &str = "https://api.openai.com/v1/images/generations";
const GEMINI_IMAGE_MODELS: &[&str] = &["gemini-2.5-flash-image", "gemini-2.0-flash-exp-image-generation"];
const IMAGEN_MODEL: &str = "imagen-3.0-generate-002";
const TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Debug, PartialEq, Eq)]
pub struct GeneratedImage {
    pub bytes: Vec<u8>,
    pub mime: String,
    pub model: String,
}

fn extension_for_mime(mime: &str) -> &'static str {
    match mime.to_ascii_lowercase().as_str() {
        "image/jpeg" | "image/jpg" => "jpg",
        "image/webp" => "webp",
        _ => "png",
    }
}

fn normalize_aspect(aspect: &str) -> &'static str {
    match aspect.trim() {
        "16:9" | "landscape" => "16:9",
        "9:16" | "portrait" => "9:16",
        "4:3" => "4:3",
        "3:4" => "3:4",
        _ => "1:1",
    }
}

fn openai_size(aspect: &str, model: &str) -> &'static str {
    let is_dalle3 = model == "dall-e-3";
    match normalize_aspect(aspect) {
        "16:9" | "4:3" => {
            if is_dalle3 {
                "1792x1024"
            } else {
                "1536x1024"
            }
        }
        "9:16" | "3:4" => {
            if is_dalle3 {
                "1024x1792"
            } else {
                "1024x1536"
            }
        }
        _ => "1024x1024",
    }
}

/// Extract image bytes + mime type from Gemini `generateContent` JSON.
pub fn parse_gemini_image(v: &Value, model: &str) -> Result<GeneratedImage, String> {
    let parts = v
        .pointer("/candidates/0/content/parts")
        .and_then(Value::as_array)
        .ok_or_else(|| "Gemini ບໍ່ໄດ້ສົ່ງຮູບກັບມາ".to_string())?;
    for part in parts {
        let inline = part.get("inlineData").or_else(|| part.get("inline_data"));
        let Some(inline) = inline else { continue };
        let Some(b64) = inline.get("data").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
            continue;
        };
        let mime = inline
            .get("mimeType")
            .or_else(|| inline.get("mime_type"))
            .and_then(Value::as_str)
            .unwrap_or("image/png")
            .to_string();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .map_err(|e| format!("decode ຮູບບໍ່ໄດ້: {e}"))?;
        if !bytes.is_empty() {
            return Ok(GeneratedImage { bytes, mime, model: model.to_string() });
        }
    }
    let text_reason = parts
        .iter()
        .filter_map(|p| p.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join(" ");
    if !text_reason.is_empty() {
        Err(format!("Gemini ບໍ່ສາມາດສ້າງຮູບນີ້ໄດ້: {text_reason}"))
    } else {
        Err("Gemini ບໍ່ໄດ້ສົ່ງຂໍ້ມູນຮູບກັບມາ".into())
    }
}

/// Extract image bytes from Imagen `:predict` JSON.
pub fn parse_imagen_predict(v: &Value, model: &str) -> Result<GeneratedImage, String> {
    let pred = v
        .pointer("/predictions/0")
        .ok_or_else(|| "Imagen ບໍ່ໄດ້ສົ່ງຮູບກັບມາ".to_string())?;
    let b64 = pred
        .get("bytesBase64Encoded")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Imagen ບໍ່ມີຂໍ້ມູນຮູບ".to_string())?;
    let mime = pred
        .get("mimeType")
        .and_then(Value::as_str)
        .unwrap_or("image/png")
        .to_string();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64.trim())
        .map_err(|e| format!("decode ຮູບ Imagen ບໍ່ໄດ້: {e}"))?;
    Ok(GeneratedImage { bytes, mime, model: model.to_string() })
}

/// Extract base64 image from OpenAI `/v1/images/generations` JSON.
pub fn parse_openai_image(v: &Value, model: &str) -> Result<GeneratedImage, String> {
    let b64 = v
        .pointer("/data/0/b64_json")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "OpenAI ບໍ່ໄດ້ສົ່ງຮູບກັບມາ".to_string())?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64.trim())
        .map_err(|e| format!("decode ຮູບ OpenAI ບໍ່ໄດ້: {e}"))?;
    Ok(GeneratedImage { bytes, mime: "image/png".into(), model: model.to_string() })
}

async fn generate_via_gemini(client: &reqwest::Client, api_key: &str, prompt: &str, aspect: &str) -> Result<GeneratedImage, String> {
    let aspect = normalize_aspect(aspect);
    let mut last_err = String::new();
    for model in GEMINI_IMAGE_MODELS {
        let url = format!("{GEMINI_BASE}/models/{model}:generateContent");
        let body = json!({
            "contents": [{ "parts": [{ "text": prompt }] }],
            "generationConfig": {
                "responseModalities": ["IMAGE", "TEXT"],
                "imageConfig": { "aspectRatio": aspect }
            }
        });
        match client.post(&url).header("x-goog-api-key", api_key).json(&body).send().await {
            Ok(resp) if resp.status().is_success() => {
                let v: Value = resp.json().await.map_err(|e| format!("ອ່ານຜົນ Gemini ບໍ່ໄດ້: {e}"))?;
                match parse_gemini_image(&v, model) {
                    Ok(img) => return Ok(img),
                    Err(e) => last_err = e,
                }
            }
            Ok(resp) => {
                let code = resp.status();
                let msg = resp.text().await.unwrap_or_default();
                last_err = format!("Gemini {model} HTTP {code}: {}", super::exec::truncate(&msg, 200));
            }
            Err(e) => last_err = format!("ເຊື່ອມຕໍ່ Gemini ບໍ່ໄດ້: {e}"),
        }
    }

    // Fallback to Imagen predict endpoint.
    let url = format!("{GEMINI_BASE}/models/{IMAGEN_MODEL}:predict");
    let body = json!({
        "instances": [{ "prompt": prompt }],
        "parameters": { "sampleCount": 1, "aspectRatio": aspect }
    });
    match client.post(&url).header("x-goog-api-key", api_key).json(&body).send().await {
        Ok(resp) if resp.status().is_success() => {
            let v: Value = resp.json().await.map_err(|e| format!("ອ່ານຜົນ Imagen ບໍ່ໄດ້: {e}"))?;
            parse_imagen_predict(&v, IMAGEN_MODEL)
        }
        Ok(resp) => {
            let code = resp.status();
            let msg = resp.text().await.unwrap_or_default();
            Err(if last_err.is_empty() {
                format!("Imagen HTTP {code}: {}", super::exec::truncate(&msg, 200))
            } else {
                last_err
            })
        }
        Err(_) if !last_err.is_empty() => Err(last_err),
        Err(e) => Err(format!("ເຊື່ອມຕໍ່ Gemini Imagen ບໍ່ໄດ້: {e}")),
    }
}

async fn generate_via_openai(client: &reqwest::Client, api_key: &str, prompt: &str, aspect: &str) -> Result<GeneratedImage, String> {
    let mut last_err = String::new();
    for model in ["gpt-image-1", "dall-e-3"] {
        let mut body = json!({
            "model": model,
            "prompt": prompt,
            "n": 1,
            "size": openai_size(aspect, model),
        });
        if model == "dall-e-3" {
            body["response_format"] = json!("b64_json");
        }
        match client.post(OPENAI_IMAGES).bearer_auth(api_key).json(&body).send().await {
            Ok(resp) if resp.status().is_success() => {
                let v: Value = resp.json().await.map_err(|e| format!("ອ່ານຜົນ OpenAI ບໍ່ໄດ້: {e}"))?;
                if let Ok(img) = parse_openai_image(&v, model) {
                    return Ok(img);
                }
                if let Some(img_url) = v.pointer("/data/0/url").and_then(Value::as_str) {
                    let resp = client
                        .get(img_url)
                        .send()
                        .await
                        .map_err(|e| format!("ດາວໂຫຼດຮູບຈາກ OpenAI ບໍ່ໄດ້: {e}"))?;
                    let bytes = resp
                        .bytes()
                        .await
                        .map_err(|e| format!("ອ່ານຮູບຈາກ OpenAI ບໍ່ໄດ້: {e}"))?
                        .to_vec();
                    return Ok(GeneratedImage { bytes, mime: "image/png".into(), model: model.to_string() });
                }
                last_err = format!("OpenAI {model} ບໍ່ໄດ້ສົ່ງຂໍ້ມູນຮູບ");
            }
            Ok(resp) => {
                let code = resp.status();
                let msg = resp.text().await.unwrap_or_default();
                last_err = format!("OpenAI {model} HTTP {code}: {}", super::exec::truncate(&msg, 200));
            }
            Err(e) => last_err = format!("ເຊື່ອມຕໍ່ OpenAI ບໍ່ໄດ້: {e}"),
        }
    }
    Err(last_err)
}

/// Save generated image bytes into `<notes_root>\ງານສ້າງສັນ\images\<title>-<ts>.<ext>`.
pub fn save_image_in(notes_root: &Path, title: &str, img: &GeneratedImage) -> Result<PathBuf, String> {
    let dir = notes_root.join("ງານສ້າງສັນ").join("images");
    std::fs::create_dir_all(&dir).map_err(|e| format!("ສ້າງໂຟນເດີຮູບບໍ່ໄດ້: {e}"))?;
    let base = super::notes::safe_name(if title.trim().is_empty() { "image" } else { title });
    let ext = extension_for_mime(&img.mime);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut path = dir.join(format!("{base}-{ts}.{ext}"));
    let mut n = 2usize;
    while path.exists() {
        path = dir.join(format!("{base}-{ts}-{n}.{ext}"));
        n += 1;
    }
    std::fs::write(&path, &img.bytes).map_err(|e| format!("ບັນທຶກຮູບບໍ່ໄດ້: {e}"))?;
    Ok(path)
}

/// Generate an image using available API keys (Gemini first, then OpenAI),
/// save it to `Documents\Black Cat\ງານສ້າງສັນ\images\`, and notify the chat UI.
pub fn generate(app: &AppHandle, prompt: &str, title: &str, aspect_ratio: &str) -> Result<String, String> {
    let prompt = prompt.trim();
    if prompt.is_empty() {
        return Err("ກະລຸນາລະບຸຄຳອະທິບາຍຮູບ (prompt) ກ່ອນ".into());
    }
    let gemini_key = crate::brain::secrets::get("gemini");
    let openai_key = crate::brain::secrets::get("openai");
    if gemini_key.is_none() && openai_key.is_none() {
        return Err(
            "ຍັງບໍ່ມີ API key ສຳລັບສ້າງຮູບ: ກະລຸນາໃສ່ Gemini API key ຫຼື OpenAI API key ໃນ Settings → ສະໝອງ (AI) ກ່ອນ"
                .into(),
        );
    }

    let client = reqwest::Client::builder()
        .timeout(TIMEOUT)
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let img = tauri::async_runtime::block_on(async {
        match (gemini_key, openai_key) {
            (Some(gk), Some(ok)) => match generate_via_gemini(&client, &gk, prompt, aspect_ratio).await {
                Ok(i) => Ok(i),
                Err(ge) => generate_via_openai(&client, &ok, prompt, aspect_ratio)
                    .await
                    .map_err(|oe| format!("ສ້າງຮູບບໍ່ສຳເລັດ (Gemini: {ge} | OpenAI: {oe})")),
            },
            (Some(gk), None) => generate_via_gemini(&client, &gk, prompt, aspect_ratio).await,
            (None, Some(ok)) => generate_via_openai(&client, &ok, prompt, aspect_ratio).await,
            (None, None) => unreachable!(),
        }
    })?;

    let notes_root = super::notes::root(app)?;
    let name_hint = if title.trim().is_empty() { prompt } else { title };
    let path = save_image_in(&notes_root, name_hint, &img)?;
    crate::docs::wrote(app, &path);
    Ok(format!(
        "Generated image ({}) and saved to {} (shown inline in the chat bubble).",
        img.model,
        path.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gemini_inline_image_response() {
        let raw = b"fake-png-bytes";
        let b64 = base64::engine::general_purpose::STANDARD.encode(raw);
        let camel = json!({
            "candidates": [{
                "content": { "parts": [{ "inlineData": { "mimeType": "image/png", "data": b64 } }] }
            }]
        });
        let img = parse_gemini_image(&camel, "gemini-2.5-flash-image").unwrap();
        assert_eq!(img.bytes, raw);
        assert_eq!(img.mime, "image/png");

        let snake = json!({
            "candidates": [{
                "content": { "parts": [{ "inline_data": { "mime_type": "image/jpeg", "data": b64 } }] }
            }]
        });
        let img2 = parse_gemini_image(&snake, "gemini-2.5-flash-image").unwrap();
        assert_eq!(img2.mime, "image/jpeg");
    }

    #[test]
    fn parses_imagen_and_openai_responses() {
        let raw = b"img-bytes";
        let b64 = base64::engine::general_purpose::STANDARD.encode(raw);
        let imagen = json!({ "predictions": [{ "bytesBase64Encoded": b64, "mimeType": "image/webp" }] });
        let img = parse_imagen_predict(&imagen, IMAGEN_MODEL).unwrap();
        assert_eq!(img.bytes, raw);
        assert_eq!(img.mime, "image/webp");

        let oa = json!({ "data": [{ "b64_json": b64 }] });
        let img2 = parse_openai_image(&oa, "gpt-image-1").unwrap();
        assert_eq!(img2.bytes, raw);
        assert_eq!(img2.mime, "image/png");
    }

    #[test]
    fn maps_aspect_ratio_and_saves_unique_file() {
        assert_eq!(openai_size("16:9", "gpt-image-1"), "1536x1024");
        assert_eq!(openai_size("16:9", "dall-e-3"), "1792x1024");
        assert_eq!(openai_size("9:16", "gpt-image-1"), "1024x1536");
        assert_eq!(openai_size("1:1", "gpt-image-1"), "1024x1024");

        let root = std::env::temp_dir().join(format!("blackcat-imggen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let img = GeneratedImage { bytes: b"hello".to_vec(), mime: "image/png".into(), model: "test".into() };
        let p1 = save_image_in(&root, "ແມວນ້ອຍ", &img).unwrap();
        let p2 = save_image_in(&root, "ແມວນ້ອຍ", &img).unwrap();
        assert!(p1.is_file());
        assert!(p2.is_file());
        assert_ne!(p1, p2);
        assert!(p1.to_string_lossy().contains("ງານສ້າງສັນ"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
