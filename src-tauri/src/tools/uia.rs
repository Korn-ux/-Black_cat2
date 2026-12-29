//! Acting through UI Automation: press a control by its visible name (more
//! exact than pixel clicks, and works without a vision model), name what is
//! under a point, and tell whether the focused field is a password box.

/// Buttons that spend money, send something on the user's behalf, delete or
/// sign in. Clicking one always asks, even inside an approved task.
const SENSITIVE: &[&str] = &[
    "send", "pay", "purchase", "buy", "checkout", "check out", "place order", "order now", "transfer", "donate",
    "subscribe", "delete", "remove", "post", "publish", "sign in", "log in", "login", "password",
    "ສົ່ງ", "ຈ່າຍ", "ຊື້", "ໂອນ", "ລຶບ", "ເຂົ້າສູ່ລະບົບ", "ລະຫັດ",
];

pub fn sensitive(name: &str) -> bool {
    let n = name.to_lowercase();
    SENSITIVE.iter().any(|w| n.contains(w))
}

/// The best candidate for a name: exact, then starts-with, then contains;
/// ties go to the more button-like control (lower rank). Case-insensitive.
pub fn pick_best(cands: &[(String, u8)], query: &str) -> Option<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return None;
    }
    cands
        .iter()
        .enumerate()
        .filter_map(|(i, (name, rank))| {
            let n = name.trim().to_lowercase();
            let how = if n == q {
                0
            } else if n.starts_with(&q) {
                1
            } else if n.contains(&q) {
                2
            } else {
                return None;
            };
            Some((how, *rank, i))
        })
        .min()
        .map(|(_, _, i)| i)
}

#[cfg(windows)]
mod imp {
    use super::pick_best;
    use std::ffi::c_void;
    use windows::Win32::Foundation::{HWND, POINT};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::UI::Accessibility::*;

    fn with_uia<T>(f: impl FnOnce(&IUIAutomation) -> windows::core::Result<T>) -> Result<T, String> {
        let init = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let out = unsafe { CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.and_then(|uia| f(&uia));
        if init.is_ok() {
            unsafe { CoUninitialize() };
        }
        out.map_err(|e| e.to_string())
    }

    pub fn focused_is_password() -> bool {
        with_uia(|uia| unsafe { uia.GetFocusedElement()?.CurrentIsPassword() }).map(|b| b.as_bool()).unwrap_or(false)
    }

    pub fn name_at(x: i32, y: i32) -> Option<String> {
        with_uia(|uia| unsafe { uia.ElementFromPoint(POINT { x, y })?.CurrentName() }).ok().map(|b| b.to_string()).filter(|s| !s.trim().is_empty())
    }

    /// Lower = more likely what "click X" means. None = not clickable.
    #[allow(non_upper_case_globals)] // Windows' own constant names
    fn rank(ct: UIA_CONTROLTYPE_ID) -> Option<(u8, &'static str)> {
        Some(match ct {
            UIA_ButtonControlTypeId => (0, "button"),
            UIA_SplitButtonControlTypeId => (0, "button"),
            UIA_MenuItemControlTypeId => (1, "menu item"),
            UIA_HyperlinkControlTypeId => (1, "link"),
            UIA_TabItemControlTypeId => (2, "tab"),
            UIA_CheckBoxControlTypeId => (2, "checkbox"),
            UIA_RadioButtonControlTypeId => (2, "option"),
            UIA_ListItemControlTypeId => (3, "list item"),
            UIA_TreeItemControlTypeId => (3, "tree item"),
            UIA_DataItemControlTypeId => (3, "item"),
            UIA_ComboBoxControlTypeId => (4, "drop-down"),
            UIA_EditControlTypeId => (5, "text field"),
            _ => return None,
        })
    }

    pub struct Hit {
        pub name: String,
        pub kind: &'static str,
        /// Center, physical screen pixels.
        pub x: i32,
        pub y: i32,
        pub invoked: bool,
    }

    /// Find the named control in a window and press it (Invoke, or focus for
    /// a text field). Not invokable: hand back its center to click instead.
    pub fn press(window: i64, name: &str) -> Result<Hit, String> {
        find(window, name, true)
    }

    /// Find only, press nothing (for tests).
    #[cfg(test)]
    pub fn locate(window: i64, name: &str) -> Result<Hit, String> {
        find(window, name, false)
    }

    fn find(window: i64, name: &str, act: bool) -> Result<Hit, String> {
        with_uia(|uia| {
            let root = unsafe { uia.ElementFromHandle(HWND(window as isize as *mut c_void)) }?;
            let cache = unsafe { uia.CreateCacheRequest() }?;
            unsafe {
                for p in [UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_BoundingRectanglePropertyId, UIA_IsEnabledPropertyId, UIA_IsOffscreenPropertyId] {
                    cache.AddProperty(p)?;
                }
            }
            let all = unsafe { root.FindAllBuildCache(TreeScope_Subtree, &uia.CreateTrueCondition()?, &cache) }?;
            let n = unsafe { all.Length() }?.min(8000);
            let mut found: Vec<(IUIAutomationElement, String, u8, &'static str)> = Vec::new();
            for i in 0..n {
                let Ok(e) = (unsafe { all.GetElement(i) }) else { continue };
                let Some((r, kind)) = unsafe { e.CachedControlType() }.ok().and_then(rank) else { continue };
                let usable = unsafe { e.CachedIsEnabled() }.map(|b| b.as_bool()).unwrap_or(true)
                    && !unsafe { e.CachedIsOffscreen() }.map(|b| b.as_bool()).unwrap_or(false);
                let label = unsafe { e.CachedName() }.map(|b| b.to_string()).unwrap_or_default();
                if usable && !label.trim().is_empty() {
                    found.push((e, label, r, kind));
                }
            }
            let cands: Vec<(String, u8)> = found.iter().map(|(_, l, r, _)| (l.clone(), *r)).collect();
            let Some(best) = pick_best(&cands, name) else {
                return Err(windows::core::Error::new(windows::core::HRESULT(1), "not found"));
            };
            let (e, label, _, kind) = &found[best];
            let rect = unsafe { e.CachedBoundingRectangle() }.unwrap_or_default();
            let (x, y) = ((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2);
            let invoked = if !act {
                false
            } else if *kind == "text field" {
                unsafe { e.SetFocus() }.is_ok()
            } else {
                unsafe { e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).and_then(|p| p.Invoke()) }.is_ok()
            };
            Ok(Hit { name: label.clone(), kind, x, y, invoked })
        })
        .map_err(|e| if e.contains("not found") { format!("no visible control named \"{name}\" in that window") } else { e })
    }
}

#[cfg(not(windows))]
mod imp {
    pub struct Hit {
        pub name: String,
        pub kind: &'static str,
        pub x: i32,
        pub y: i32,
        pub invoked: bool,
    }
    pub fn focused_is_password() -> bool {
        false
    }
    pub fn name_at(_x: i32, _y: i32) -> Option<String> {
        None
    }
    pub fn press(_window: i64, _name: &str) -> Result<Hit, String> {
        Err("only supported on Windows".into())
    }
}

pub use imp::{focused_is_password, name_at, press};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensitive_buttons_are_caught_in_both_languages() {
        for n in ["Send", "Pay now", "Place order", "Delete account", "Sign in", "ສົ່ງຂໍ້ຄວາມ", "ຈ່າຍເງິນ", "ຢືນຢັນການໂອນ"] {
            assert!(sensitive(n), "{n}");
        }
        for n in ["Save", "Open", "File", "Cancel", "ບັນທຶກ", "ເປີດ"] {
            assert!(!sensitive(n), "{n}");
        }
    }

    #[test]
    fn best_match_prefers_exact_then_prefix_then_buttons() {
        let c = |v: &[(&str, u8)]| v.iter().map(|(n, r)| (n.to_string(), *r)).collect::<Vec<_>>();
        let cands = c(&[("Save as", 0), ("Save", 1), ("Autosave", 0), ("save", 3)]);
        assert_eq!(pick_best(&cands, "SAVE"), Some(1), "exact match beats prefix, rank breaks the tie");
        assert_eq!(pick_best(&c(&[("Save as", 0), ("Autosave", 0)]), "save"), Some(0), "prefix beats contains");
        assert_eq!(pick_best(&c(&[("Autosave", 0)]), "save"), Some(0));
        assert_eq!(pick_best(&cands, "print"), None);
        assert_eq!(pick_best(&cands, "  "), None);
    }

    /// Finds (never presses) a control in a real window, and names what is
    /// under the screen's top-left corner:
    /// `BLACKCAT_WINDOW=Code BLACKCAT_CONTROL=File cargo test --lib real_uia -- --ignored --nocapture`
    #[test]
    #[ignore]
    #[cfg(windows)]
    fn real_uia() {
        let windows = crate::ledges::titled_windows();
        let win = crate::tools::screen_text::pick(&windows, &std::env::var("BLACKCAT_WINDOW").unwrap_or_default()).unwrap();
        let name = std::env::var("BLACKCAT_CONTROL").unwrap_or_else(|_| "File".into());
        let t = std::time::Instant::now();
        let hit = imp::locate(win.id, &name).unwrap();
        println!("({:?}) in \"{}\": {} \"{}\" at ({}, {}), sensitive={}", t.elapsed(), win.title, hit.kind, hit.name, hit.x, hit.y, sensitive(&hit.name));
        println!("under ({}, {}): {:?}", hit.x, hit.y, name_at(hit.x, hit.y));
        println!("focused field is a password box: {}", focused_is_password());
    }
}
