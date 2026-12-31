//! The Windows side: one instance, rounded dark windows, and a widget that stays on the desktop.
use std::ffi::c_void;
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

// ---------- one instance ----------

/// What a second start ("tasks.exe --open") can ask the running one to do.
pub const SIGNALS: [&str; 3] = ["open", "widget", "quit"];

fn event(name: &str) -> HANDLE {
    // SAFETY: the name is a NUL-terminated string that outlives the call
    unsafe { CreateEventW(std::ptr::null(), 0, 0, wide(&format!("Local\\WinRustTasks.{name}")).as_ptr()) }
}

/// True for the first instance. The mutex lives as long as the process.
pub fn first_instance() -> bool {
    // SAFETY: as above; GetLastError directly follows the call it belongs to
    unsafe {
        let m = CreateMutexW(std::ptr::null(), 0, wide("Local\\WinRustTasks").as_ptr());
        !m.is_null() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

pub fn signal(name: &str) {
    // SAFETY: a valid or null event handle
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
        SetEvent(event(name));
    }
}

/// Calls `f` with the index into `SIGNALS` whenever another start asks for something.
pub fn listen(f: impl Fn(usize) + Send + 'static) {
    std::thread::spawn(move || {
        let handles = SIGNALS.map(event);
        loop {
            // SAFETY: three event handles owned by this thread
            let r = unsafe { WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, INFINITE) };
            match r.wrapping_sub(WAIT_OBJECT_0) as usize {
                i if i < handles.len() => f(i),
                _ => return,
            }
        }
    });
}

// ---------- looks ----------

/// Windows 11 rounded corners, a thin border in the line colour, no Alt+Tab entry.
pub fn dress(hwnd: isize, border: u32) {
    let h = hwnd as HWND;
    let set = |attr: u32, v: u32| {
        // SAFETY: a 4-byte attribute value
        unsafe { DwmSetWindowAttribute(h, attr, (&raw const v).cast::<c_void>(), 4) };
    };
    set(20, 1); // DWMWA_USE_IMMERSIVE_DARK_MODE
    set(33, 2); // DWMWA_WINDOW_CORNER_PREFERENCE = round
    set(34, border); // DWMWA_BORDER_COLOR
    // SAFETY: our own window
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        SetWindowLongPtrW(h, GWL_EXSTYLE, (ex | WS_EX_TOOLWINDOW as isize) & !(WS_EX_APPWINDOW as isize));
    }
}

/// In front of every other window, even when Windows does not let us take the focus.
pub fn raise(hwnd: isize) {
    // SAFETY: our own window
    unsafe { SetWindowPos(hwnd as HWND, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
}

/// The free area of the primary monitor in pixels (left, top, right, bottom), without WinRust's bar.
pub fn work_area() -> (i32, i32, i32, i32) {
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: SPI_GETWORKAREA fills a RECT
    unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut r).cast(), 0) };
    (r.left, r.top, r.right, r.bottom)
}

/// Whether the rectangle's top strip can still be reached on some monitor.
pub fn on_screen(x: i32, y: i32, w: i32) -> bool {
    let r = RECT { left: x + 40, top: y + 4, right: x + w - 40, bottom: y + 40 };
    // SAFETY: plain query
    unsafe { !MonitorFromRect(&r, MONITOR_DEFAULTTONULL).is_null() }
}

// ---------- foreground changes ----------

type OnForeground = Box<dyn Fn() + Send + Sync>;
static ON_FOREGROUND: OnceLock<OnForeground> = OnceLock::new();

unsafe extern "system" fn foreground(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    if let Some(f) = ON_FOREGROUND.get() {
        f();
    }
}

/// `f` is called when another window comes to the front. Needs the message loop of the calling thread.
pub fn watch_foreground(f: impl Fn() + Send + Sync + 'static) {
    let _ = ON_FOREGROUND.set(Box::new(f));
    // SAFETY: the callback is a plain function
    unsafe { SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, std::ptr::null_mut(), Some(foreground), 0, 0, WINEVENT_OUTOFCONTEXT) };
}

// ---------- the widget lives on the desktop ----------

/// The window to sit behind so that `me` is directly in front of the desktop: WinRust's own desktop or Explorer's,
/// whichever is further up.
fn just_above_desktop(me: HWND) -> HWND {
    // SAFETY: walks the top-level windows; a stale handle only ends the walk
    unsafe {
        let mut prev: HWND = HWND_TOP;
        let mut h = GetTopWindow(std::ptr::null_mut());
        while !h.is_null() {
            if h != me && IsWindowVisible(h) != 0 {
                let mut buf = [0u16; 32];
                let n = GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
                let class = String::from_utf16_lossy(&buf[..n]);
                if class == "Progman" || class == "WorkerW" {
                    return prev;
                }
            }
            if h != me {
                let top = GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_TOPMOST as isize != 0;
                prev = if top { HWND_TOP } else { h };
            }
            h = GetWindow(h, GW_HWNDNEXT);
        }
        HWND_BOTTOM
    }
}

unsafe extern "system" fn widget_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    // SAFETY: lParam of WM_WINDOWPOSCHANGING points to a WINDOWPOS we may change
    unsafe {
        if msg == WM_WINDOWPOSCHANGING {
            let p = &mut *(l as *mut WINDOWPOS);
            if p.flags & SWP_NOZORDER == 0 {
                p.hwndInsertAfter = just_above_desktop(h);
            }
        }
        // "Show desktop" must not take the widget away with the other windows
        if msg == WM_SYSCOMMAND && matches!((w & 0xFFF0) as u32, SC_MINIMIZE | SC_MAXIMIZE) {
            return 0;
        }
        DefSubclassProc(h, msg, w, l)
    }
}

pub fn pin_to_desktop(hwnd: isize) {
    // SAFETY: our own window, on its own thread
    unsafe { SetWindowSubclass(hwnd as HWND, Some(widget_proc), 1, 0) };
}

/// Shows the widget in front of the desktop and behind everything else, without taking the focus.
pub fn sink(hwnd: isize) {
    let h = hwnd as HWND;
    // SAFETY: our own window
    unsafe {
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_SHOWNOACTIVATE);
        }
        SetWindowPos(h, just_above_desktop(h), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
}
