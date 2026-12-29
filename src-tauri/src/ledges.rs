//! Other apps' windows, so the companion can sit on their top edges.
//! All coordinates are physical pixels (the process is per-monitor DPI aware).

use serde::Serialize;

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
pub struct WinRect {
    /// The window handle, as a number; only used to ask about it again.
    pub id: i64,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Visible top-level windows of other apps, topmost first (z-order),
/// minus apps the user doesn't want her sitting on.
#[tauri::command]
pub fn list_windows(app: tauri::AppHandle) -> Vec<WinRect> {
    let blocked: Vec<String> = crate::settings::character(&app).no_perch.iter().map(|s| s.to_lowercase()).collect();
    let all = imp::list_windows();
    if blocked.is_empty() {
        return all;
    }
    all.into_iter()
        .filter(|r| imp::app_of(r.id).is_none_or(|a| !blocked.contains(&a.to_lowercase())))
        .collect()
}

/// Where that window is now, or None if it was closed, hidden or minimized.
#[tauri::command]
pub fn window_rect(id: i64) -> Option<WinRect> {
    imp::window_rect(id)
}

/// Move and resize her window in one step (physical px). Two separate calls
/// showed her jumping for a frame when the chat opened or closed.
#[tauri::command]
pub fn set_window_bounds(window: tauri::WebviewWindow, x: i32, y: i32, w: i32, h: i32) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER};
        let raw = window.hwnd().map_err(|e| e.to_string())?;
        let hwnd = HWND(raw.0 as *mut core::ffi::c_void);
        unsafe { SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE) }.map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        window.set_position(tauri::PhysicalPosition::new(x, y)).map_err(|e| e.to_string())?;
        window.set_size(tauri::PhysicalSize::new(w.max(1) as u32, h.max(1) as u32)).map_err(|e| e.to_string())
    }
}

/// Names of the apps with visible windows (e.g. "Code", "chrome"), topmost first,
/// at most 8. Executable names only, never window titles, which can be private.
pub fn open_app_names() -> Vec<String> {
    imp::open_app_names()
}

/// Another app's window, for the read tools.
#[derive(Debug, Clone, PartialEq)]
pub struct WinInfo {
    pub id: i64,
    /// Exe name, e.g. "chrome".
    pub app: String,
    pub title: String,
}

/// Visible windows of other apps with their titles, topmost first. Titles can
/// be private: only tools that ask the user first may use this.
pub fn titled_windows() -> Vec<WinInfo> {
    imp::list_windows()
        .into_iter()
        .map(|r| WinInfo { id: r.id, app: imp::app_of(r.id).unwrap_or_default(), title: imp::title_of(r.id) })
        .collect()
}

#[cfg(windows)]
mod imp {
    use super::WinRect;
    use std::ffi::c_void;
    use windows::core::{BOOL, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::Graphics::Dwm::{
        DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowLongW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, GWL_EXSTYLE,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };

    /// Desktop, taskbar and other shell surfaces that look like windows.
    const SHELL_CLASSES: &[&str] = &[
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
        "Windows.UI.Core.CoreWindow",
    ];
    const MIN_W: i32 = 200;
    const MIN_H: i32 = 80;

    fn hwnd_of(id: i64) -> HWND {
        HWND(id as isize as *mut c_void)
    }

    fn class_name(hwnd: HWND) -> String {
        let mut buf = [0u16; 256];
        let n = unsafe { GetClassNameW(hwnd, &mut buf) };
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }

    fn is_cloaked(hwnd: HWND) -> bool {
        let mut cloaked: u32 = 0;
        unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                &mut cloaked as *mut u32 as *mut c_void,
                std::mem::size_of::<u32>() as u32,
            )
        }
        .is_ok()
            && cloaked != 0
    }

    /// The visible frame. GetWindowRect includes the invisible resize border
    /// on Windows 10+, so prefer DWM's extended frame bounds.
    fn rect_of(hwnd: HWND) -> Option<WinRect> {
        let mut r = RECT::default();
        let dwm = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut r as *mut RECT as *mut c_void,
                std::mem::size_of::<RECT>() as u32,
            )
        };
        if dwm.is_err() {
            unsafe { GetWindowRect(hwnd, &mut r) }.ok()?;
        }
        Some(WinRect {
            id: hwnd.0 as isize as i64,
            x: r.left,
            y: r.top,
            w: r.right - r.left,
            h: r.bottom - r.top,
        })
    }

    /// Shown, not minimized, not hidden by DWM (other virtual desktop, suspended UWP).
    fn is_showing(hwnd: HWND) -> bool {
        let shown = unsafe {
            IsWindow(Some(hwnd)).as_bool()
                && IsWindowVisible(hwnd).as_bool()
                && !IsIconic(hwnd).as_bool()
        };
        shown && !is_cloaked(hwnd)
    }

    fn is_candidate(hwnd: HWND) -> Option<WinRect> {
        if !is_showing(hwnd) {
            return None;
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == std::process::id() {
            return None; // our own window
        }
        let ex = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
        if ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 {
            return None;
        }
        if unsafe { GetWindowTextLengthW(hwnd) } == 0 {
            return None;
        }
        if SHELL_CLASSES.contains(&class_name(hwnd).as_str()) {
            return None;
        }
        rect_of(hwnd).filter(|r| r.w >= MIN_W && r.h >= MIN_H)
    }

    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let out = &mut *(lparam.0 as *mut Vec<WinRect>);
        if let Some(r) = is_candidate(hwnd) {
            out.push(r);
        }
        BOOL(1) // keep enumerating
    }

    pub fn list_windows() -> Vec<WinRect> {
        let mut out: Vec<WinRect> = Vec::new();
        // EnumWindows walks top-level windows in z-order, topmost first.
        let _ = unsafe { EnumWindows(Some(collect), LPARAM(&mut out as *mut _ as isize)) };
        out
    }

    unsafe extern "system" fn collect_hwnds(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let out = &mut *(lparam.0 as *mut Vec<HWND>);
        out.push(hwnd);
        BOOL(1)
    }

    /// "C:\...\Code.exe" -> "Code"
    fn exe_name(pid: u32) -> Option<String> {
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = unsafe {
            QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
        };
        let _ = unsafe { CloseHandle(process) };
        ok.ok()?;
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        std::path::Path::new(&path)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
    }

    pub fn open_app_names() -> Vec<String> {
        let mut hwnds: Vec<HWND> = Vec::new();
        let _ = unsafe { EnumWindows(Some(collect_hwnds), LPARAM(&mut hwnds as *mut _ as isize)) };
        let mut names: Vec<String> = Vec::new();
        for hwnd in hwnds {
            if is_candidate(hwnd).is_none() {
                continue;
            }
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            if let Some(name) = exe_name(pid) {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            if names.len() >= 8 {
                break;
            }
        }
        names
    }

    /// Exe name of the app that owns a window.
    pub fn app_of(id: i64) -> Option<String> {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd_of(id), Some(&mut pid)) };
        exe_name(pid)
    }

    pub fn window_rect(id: i64) -> Option<WinRect> {
        let hwnd = hwnd_of(id);
        if !is_showing(hwnd) {
            return None;
        }
        rect_of(hwnd)
    }

    pub fn title_of(id: i64) -> String {
        let mut buf = [0u16; 512];
        let n = unsafe { GetWindowTextW(hwnd_of(id), &mut buf) };
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }
}

#[cfg(not(windows))]
mod imp {
    use super::WinRect;
    pub fn list_windows() -> Vec<WinRect> {
        Vec::new()
    }
    pub fn open_app_names() -> Vec<String> {
        Vec::new()
    }
    pub fn window_rect(_id: i64) -> Option<WinRect> {
        None
    }
    pub fn app_of(_id: i64) -> Option<String> {
        None
    }
    pub fn title_of(_id: i64) -> String {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    /// Lists what the companion would see on this machine: `cargo test ledges -- --nocapture`
    #[test]
    fn ledges_lists_and_requeries_windows() {
        let all = super::imp::list_windows();
        for r in &all {
            println!("{r:?}");
            // Asking again about a window that's still there gives the same rect.
            if let Some(again) = super::window_rect(r.id) {
                assert_eq!(again.id, r.id);
            }
        }
        assert_eq!(super::window_rect(0), None);
        let apps = super::open_app_names();
        println!("apps: {apps:?}");
        assert!(apps.len() <= 8);
    }
}
