//! Keyboard focus: clicking Allow focuses Black Cat's own window, so before
//! typing we hand focus back to the window the user was working in.

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow};

    /// The active window, unless it belongs to this app.
    pub fn foreign_foreground() -> Option<isize> {
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        (pid != std::process::id()).then_some(hwnd.0 as isize)
    }

    pub fn restore(handle: isize) {
        let hwnd = HWND(handle as *mut core::ffi::c_void);
        unsafe {
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn foreign_foreground() -> Option<isize> {
        None
    }
    pub fn restore(_: isize) {}
}

pub use imp::{foreign_foreground, restore};
