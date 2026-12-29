//! Small things she can sit on besides window edges: desktop icons and the
//! program buttons on the taskbar. Neither has a window of its own (and the
//! Windows 11 taskbar is XAML), so their rectangles come from UI Automation,
//! the accessibility API screen readers use.

use serde::Serialize;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Perch {
    /// "icon" (desktop) or "taskbar" (program button).
    pub kind: &'static str,
    /// Stable enough to find the same item again: kind + name.
    pub key: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Desktop icons and taskbar program buttons, in physical pixels.
#[tauri::command]
pub async fn list_perches() -> Vec<Perch> {
    tauri::async_runtime::spawn_blocking(imp::list).await.unwrap_or_default()
}

/// Give duplicates (two icons named "New folder") distinct keys.
fn dedupe_keys(items: &mut [Perch]) {
    let mut seen = std::collections::HashMap::<String, usize>::new();
    for p in items.iter_mut() {
        let n = seen.entry(p.key.clone()).or_insert(0);
        if *n > 0 {
            p.key = format!("{}#{n}", p.key);
        }
        *n += 1;
    }
}

#[cfg(windows)]
mod imp {
    use super::{dedupe_keys, Perch};
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationElement, TreeScope, TreeScope_Children, TreeScope_Descendants,
    };
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, FindWindowExW, FindWindowW, IsWindowVisible};
    use windows::core::BOOL;

    const MIN_SIDE: i32 = 16;

    pub fn list() -> Vec<Perch> {
        let init = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let out = (|| {
            let uia: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.ok()?;
            let mut all = desktop_icons(&uia);
            all.extend(taskbar_buttons(&uia));
            Some(all)
        })()
        .unwrap_or_default();
        if init.is_ok() {
            unsafe { CoUninitialize() };
        }
        out
    }

    fn find_child(parent: HWND, class: PCWSTR) -> Option<HWND> {
        unsafe { FindWindowExW(Some(parent), None, class, PCWSTR::null()) }.ok().filter(|h| !h.0.is_null())
    }

    unsafe extern "system" fn find_defview(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let out = &mut *(lparam.0 as *mut Option<HWND>);
        if let Some(view) = find_child(hwnd, w!("SHELLDLL_DefView")) {
            *out = Some(view);
            return BOOL(0); // stop
        }
        BOOL(1)
    }

    /// The desktop's icon list. Usually Progman → SHELLDLL_DefView →
    /// SysListView32; with a wallpaper slideshow the view moves to a WorkerW.
    fn desktop_listview() -> Option<HWND> {
        let progman = unsafe { FindWindowW(w!("Progman"), PCWSTR::null()) }.ok()?;
        let view = find_child(progman, w!("SHELLDLL_DefView")).or_else(|| {
            let mut found: Option<HWND> = None;
            let _ = unsafe { EnumWindows(Some(find_defview), LPARAM(&mut found as *mut _ as isize)) };
            found
        })?;
        find_child(view, w!("SysListView32")).filter(|h| unsafe { IsWindowVisible(*h) }.as_bool())
    }

    fn rect_of(e: &IUIAutomationElement) -> Option<RECT> {
        let r = unsafe { e.CurrentBoundingRectangle() }.ok()?;
        (r.right - r.left >= MIN_SIDE && r.bottom - r.top >= MIN_SIDE).then_some(r)
    }

    fn name_of(e: &IUIAutomationElement) -> String {
        unsafe { e.CurrentName() }.map(|b| b.to_string()).unwrap_or_default()
    }

    fn elements(uia: &IUIAutomation, root: HWND, scope: TreeScope) -> Vec<IUIAutomationElement> {
        let Ok(el) = (unsafe { uia.ElementFromHandle(root) }) else { return Vec::new() };
        let Ok(cond) = (unsafe { uia.CreateTrueCondition() }) else { return Vec::new() };
        let Ok(arr) = (unsafe { el.FindAll(scope, &cond) }) else { return Vec::new() };
        let n = unsafe { arr.Length() }.unwrap_or(0);
        (0..n).filter_map(|i| unsafe { arr.GetElement(i) }.ok()).collect()
    }

    fn perch(kind: &'static str, name: String, r: RECT) -> Perch {
        Perch { kind, key: format!("{kind}:{name}"), x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
    }

    fn desktop_icons(uia: &IUIAutomation) -> Vec<Perch> {
        let Some(lv) = desktop_listview() else { return Vec::new() };
        let mut out: Vec<Perch> = elements(uia, lv, TreeScope_Children)
            .iter()
            .filter_map(|e| Some(perch("icon", name_of(e), rect_of(e)?)))
            .collect();
        dedupe_keys(&mut out);
        out
    }

    fn taskbar_buttons(uia: &IUIAutomation) -> Vec<Perch> {
        let Ok(tray) = (unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }) else { return Vec::new() };
        // Windows 10: real toolbar windows hold the buttons.
        let win10 = find_child(tray, w!("ReBarWindow32"))
            .and_then(|r| find_child(r, w!("MSTaskSwWClass")))
            .and_then(|s| find_child(s, w!("MSTaskListWClass")));
        // Windows 11 keeps those windows around but empty: then look for the
        // XAML buttons, recognised by their automation class.
        let mut items: Vec<IUIAutomationElement> = win10.map(|l| elements(uia, l, TreeScope_Children)).unwrap_or_default();
        if items.is_empty() {
            items = elements(uia, tray, TreeScope_Descendants)
                .into_iter()
                .filter(|e| {
                    unsafe { e.CurrentClassName() }
                        .map(|c| c.to_string().contains("TaskListButton"))
                        .unwrap_or(false)
                })
                .collect();
        }
        let mut out: Vec<Perch> = items.iter().filter_map(|e| Some(perch("taskbar", name_of(e), rect_of(e)?))).collect();
        dedupe_keys(&mut out);
        out
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn list() -> Vec<super::Perch> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_names_get_distinct_keys() {
        let p = |k: &str| Perch { kind: "icon", key: k.into(), x: 0, y: 0, w: 20, h: 20 };
        let mut v = vec![p("icon:New folder"), p("icon:New folder"), p("icon:a")];
        dedupe_keys(&mut v);
        assert_eq!(v[0].key, "icon:New folder");
        assert_eq!(v[1].key, "icon:New folder#1");
        assert_eq!(v[2].key, "icon:a");
    }

    /// Prints what she can sit on right now: `cargo test --lib real_perches -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_perches() {
        let t = std::time::Instant::now();
        let all = imp::list();
        println!("{} perches in {:?}", all.len(), t.elapsed());
        for p in &all {
            println!("{:8} {:>5},{:>5} {:>4}x{:<4} {}", p.kind, p.x, p.y, p.w, p.h, p.key);
        }
    }
}

