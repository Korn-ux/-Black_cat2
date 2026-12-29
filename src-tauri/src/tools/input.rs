//! Keyboard and mouse through enigo: key taps, chords and key specs.

use enigo::{Direction, Enigo, Key, Keyboard, Settings};
use std::time::Duration;

pub(super) fn enigo() -> Result<Enigo, String> {
    Enigo::new(&Settings::default()).map_err(|e| format!("can't control the keyboard/mouse: {e}"))
}

pub(super) fn tap(keys: &[Key], times: usize) -> Result<(), String> {
    let mut e = enigo()?;
    for _ in 0..times {
        for k in keys {
            e.key(*k, Direction::Click).map_err(|e| e.to_string())?;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    Ok(())
}

/// Hold modifiers, tap the last key, release in reverse.
pub(super) fn chord(keys: &[Key]) -> Result<(), String> {
    let mut e = enigo()?;
    let (last, mods) = keys.split_last().ok_or("no keys")?;
    for m in mods {
        e.key(*m, Direction::Press).map_err(|e| e.to_string())?;
    }
    let r = e.key(*last, Direction::Click).map_err(|e| e.to_string());
    for m in mods.iter().rev() {
        let _ = e.key(*m, Direction::Release);
    }
    r
}

pub fn parse_keys(spec: &str) -> Result<Vec<Key>, String> {
    let keys: Result<Vec<Key>, String> = spec
        .split('+')
        .map(|k| k.trim().to_lowercase())
        .filter(|k| !k.is_empty())
        .map(|k| {
            Ok(match k.as_str() {
                "ctrl" | "control" => Key::Control,
                "shift" => Key::Shift,
                "alt" => Key::Alt,
                "win" | "windows" | "meta" | "super" | "cmd" => Key::Meta,
                "enter" | "return" => Key::Return,
                "tab" => Key::Tab,
                "esc" | "escape" => Key::Escape,
                "space" => Key::Space,
                "backspace" => Key::Backspace,
                "delete" | "del" => Key::Delete,
                "home" => Key::Home,
                "end" => Key::End,
                "pageup" => Key::PageUp,
                "pagedown" => Key::PageDown,
                "up" => Key::UpArrow,
                "down" => Key::DownArrow,
                "left" => Key::LeftArrow,
                "right" => Key::RightArrow,
                f if f.len() <= 3 && f.starts_with('f') && f[1..].parse::<u8>().is_ok_and(|n| (1..=12).contains(&n)) => {
                    [Key::F1, Key::F2, Key::F3, Key::F4, Key::F5, Key::F6, Key::F7, Key::F8, Key::F9, Key::F10, Key::F11, Key::F12]
                        [f[1..].parse::<usize>().unwrap() - 1]
                }
                c if c.chars().count() == 1 => Key::Unicode(c.chars().next().unwrap()),
                other => return Err(format!("unknown key \"{other}\"")),
            })
        })
        .collect();
    let keys = keys?;
    if keys.is_empty() || keys.len() > 4 {
        return Err("give 1 to 4 keys, like \"ctrl+l\"".into());
    }
    Ok(keys)
}

