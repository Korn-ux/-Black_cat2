//! Screen control: screenshots (any screen), pixel clicks, named controls,
//! scroll and drag. Coordinates come from the latest screenshot.

use super::exec::{s, text, Output, Shot, JPEG_QUALITY, SHOT_MAX_WIDTH};
use super::input::enigo;
use crate::brain::ImageData;
use base64::Engine;
use enigo::{Button, Coordinate, Direction, Mouse};
use serde_json::Value;
use std::sync::Mutex;
use std::time::Duration;

/// Capture the primary monitor as a resized JPEG (max `SHOT_MAX_WIDTH` px),
/// used by the "Watch Screen" toggle when the user shares their screen with chat.
pub fn capture_primary() -> Result<ImageData, String> {
    let monitors = xcap::Monitor::all().map_err(|e| e.to_string())?;
    let main = monitors.iter().position(|m| m.is_primary().unwrap_or(false)).unwrap_or(0);
    let mon = monitors.get(main).ok_or("no screen found")?;
    let img = mon.capture_image().map_err(|e| format!("screenshot failed: {e}"))?;
    let (w, h) = (img.width(), img.height());
    let (nw, nh) = fit_width(w, h, SHOT_MAX_WIDTH);
    let small = if nw == w { img } else { image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle) };
    let rgb = image::DynamicImage::ImageRgba8(small).to_rgb8();
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY)
        .encode_image(&rgb)
        .map_err(|e| e.to_string())?;
    Ok(ImageData {
        media_type: "image/jpeg".into(),
        base64: base64::engine::general_purpose::STANDARD.encode(&jpeg),
    })
}

/// `screen`: 1-based screen number; default the main screen.
pub(super) fn screenshot(last: &Mutex<Option<Shot>>, screen: Option<usize>) -> Result<Output, String> {
    let monitors = xcap::Monitor::all().map_err(|e| e.to_string())?;
    let count = monitors.len();
    let main = monitors.iter().position(|m| m.is_primary().unwrap_or(false)).unwrap_or(0);
    let index = match screen {
        Some(n) if n >= 1 && n <= count => n - 1,
        Some(n) => return Err(format!("there is no screen {n}; this computer has {count}")),
        None => main,
    };
    let mon = monitors.get(index).ok_or("no screen found")?;
    let img = mon.capture_image().map_err(|e| format!("screenshot failed: {e}"))?;
    let (w, h) = (img.width(), img.height());
    let (nw, nh) = fit_width(w, h, SHOT_MAX_WIDTH);
    let small = if nw == w { img } else { image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle) };
    let rgb = image::DynamicImage::ImageRgba8(small).to_rgb8();
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY)
        .encode_image(&rgb)
        .map_err(|e| e.to_string())?;
    let shot = Shot {
        origin_x: mon.x().unwrap_or(0),
        origin_y: mon.y().unwrap_or(0),
        scale: w as f64 / nw as f64,
        width: nw,
        height: nh,
    };
    *last.lock().unwrap() = Some(shot);
    Ok(Output {
        text: format!(
            "Screenshot of screen {} of {count}{}, {nw}x{nh} pixels. Use these pixel coordinates for click, scroll and drag.",
            index + 1,
            if index == main { " (main)" } else { "" }
        ),
        image: Some(ImageData {
            media_type: "image/jpeg".into(),
            base64: base64::engine::general_purpose::STANDARD.encode(&jpeg),
        }),
    })
}

pub fn fit_width(w: u32, h: u32, max_w: u32) -> (u32, u32) {
    if w <= max_w {
        return (w, h);
    }
    (max_w, ((h as f64) * max_w as f64 / w as f64).round().max(1.0) as u32)
}

pub(super) fn click(input: &Value, last: &Mutex<Option<Shot>>) -> Result<Output, String> {
    let shot = last.lock().unwrap().ok_or("take a screenshot first, then click using its coordinates")?;
    let x = input.get("x").and_then(Value::as_f64).unwrap_or(0.0);
    let y = input.get("y").and_then(Value::as_f64).unwrap_or(0.0);
    let (sx, sy) = shot.to_screen(x, y);
    let button = match s(input, "button") {
        "right" => Button::Right,
        "middle" => Button::Middle,
        _ => Button::Left,
    };
    let mut e = enigo()?;
    e.move_mouse(sx, sy, Coordinate::Abs).map_err(|e| e.to_string())?;
    std::thread::sleep(Duration::from_millis(60));
    let times = if input.get("double").and_then(Value::as_bool).unwrap_or(false) { 2 } else { 1 };
    for _ in 0..times {
        e.button(button, Direction::Click).map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(40));
    }
    text(format!("clicked at ({}, {}) in the screenshot", x.round(), y.round()))
}

/// Screen point of a click call, if there is a screenshot to map it from.
pub fn click_point(input: &Value, last: &Mutex<Option<Shot>>) -> Option<(i32, i32)> {
    let shot = (*last.lock().unwrap())?;
    Some(shot.to_screen(input.get("x")?.as_f64()?, input.get("y")?.as_f64()?))
}

pub(super) fn click_element(name: &str, window: &str) -> Result<Output, String> {
    let windows = crate::ledges::titled_windows();
    let win = super::screen_text::pick(&windows, window)
        .ok_or_else(|| format!("no open window matches \"{window}\"; call list_windows"))?;
    let hit = super::uia::press(win.id, name)?;
    if !hit.invoked {
        // Not pressable through UI Automation: click its middle instead.
        super::focus::restore(win.id as isize);
        std::thread::sleep(Duration::from_millis(150));
        let mut e = enigo()?;
        e.move_mouse(hit.x, hit.y, Coordinate::Abs).map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(60));
        e.button(Button::Left, Direction::Click).map_err(|e| e.to_string())?;
    }
    let what = if hit.kind == "text field" { "focused" } else { "pressed" };
    text(format!("{what} the {} \"{}\" in \"{}\"", hit.kind, hit.name, win.title))
}

pub(super) fn scroll(input: &Value, last: &Mutex<Option<Shot>>) -> Result<Output, String> {
    let amount = input.get("amount").and_then(Value::as_i64).unwrap_or(5).clamp(1, 30) as i32;
    let (len, axis) = match s(input, "direction") {
        "up" => (-amount, enigo::Axis::Vertical),
        "left" => (-amount, enigo::Axis::Horizontal),
        "right" => (amount, enigo::Axis::Horizontal),
        _ => (amount, enigo::Axis::Vertical),
    };
    let mut e = enigo()?;
    if let Some((x, y)) = click_point(input, last) {
        e.move_mouse(x, y, Coordinate::Abs).map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(60));
    }
    e.scroll(len, axis).map_err(|e| e.to_string())?;
    text(format!("scrolled {} by {amount}", if s(input, "direction").is_empty() { "down" } else { s(input, "direction") }))
}

pub(super) fn drag(input: &Value, last: &Mutex<Option<Shot>>) -> Result<Output, String> {
    let shot = last.lock().unwrap().ok_or("take a screenshot first, then drag using its coordinates")?;
    let f = |k: &str| input.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let (ax, ay) = shot.to_screen(f("from_x"), f("from_y"));
    let (bx, by) = shot.to_screen(f("to_x"), f("to_y"));
    let mut e = enigo()?;
    e.move_mouse(ax, ay, Coordinate::Abs).map_err(|e| e.to_string())?;
    std::thread::sleep(Duration::from_millis(80));
    e.button(Button::Left, Direction::Press).map_err(|e| e.to_string())?;
    // Move in steps so apps see a real drag.
    for i in 1..=10 {
        let t = i as f64 / 10.0;
        let (x, y) = (ax + ((bx - ax) as f64 * t) as i32, ay + ((by - ay) as f64 * t) as i32);
        e.move_mouse(x, y, Coordinate::Abs).map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(25));
    }
    e.button(Button::Left, Direction::Release).map_err(|e| e.to_string())?;
    text(format!("dragged from ({}, {}) to ({}, {})", f("from_x").round(), f("from_y").round(), f("to_x").round(), f("to_y").round()))
}

