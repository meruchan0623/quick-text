//! The beginner hint overlay (crate::hint): where the caret is, and showing a window without
//! taking the focus from the target.
use super::*;
use crate::hint::win_overlay::{place_and_show_overlay, prepare_hidden_on_monitor, OverlayRect};
use windows_sys::Win32::Graphics::Gdi::{
    ClientToScreen, MonitorFromPoint, MonitorFromWindow, MONITOR_DEFAULTTONEAREST,
};

/// The caret of the foreground window in screen pixels, else the centre of that window.
pub fn hint_anchor() -> Option<(i32, i32)> {
    unsafe {
        let window = GetForegroundWindow();
        if window.is_null() {
            return None;
        }
        let tid = GetWindowThreadProcessId(window, std::ptr::null_mut());
        let mut info: GUITHREADINFO = zeroed();
        info.cbSize = size_of::<GUITHREADINFO>() as u32;
        if GetGUIThreadInfo(tid, &mut info) != 0 && !info.hwndCaret.is_null() {
            let mut point = POINT {
                x: info.rcCaret.left,
                y: info.rcCaret.bottom,
            };
            if ClientToScreen(info.hwndCaret, &mut point) != 0 {
                return Some((point.x, point.y));
            }
        }
        let mut rect: RECT = zeroed();
        if GetWindowRect(window, &mut rect) != 0 {
            Some(((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2))
        } else {
            None
        }
    }
}

unsafe fn on_same_monitor(hwnd: HWND, x: i32, y: i32) -> bool {
    MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)
        == MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST)
}

unsafe fn window_rect(hwnd: HWND) -> Option<OverlayRect> {
    let mut rect: RECT = zeroed();
    (GetWindowRect(hwnd, &mut rect) != 0).then_some(OverlayRect {
        x: rect.left,
        y: rect.top,
        width: rect.right - rect.left,
        height: rect.bottom - rect.top,
    })
}

/// Moves a hidden overlay window onto the target monitor before layout/measurement so Windows can
/// deliver `WM_DPICHANGED` and update tao/WebView2 DPI while the window is still invisible.
pub fn prepare_hidden_overlay(hwnd: isize, x: i32, y: i32) -> bool {
    let hwnd = hwnd as HWND;
    unsafe {
        prepare_hidden_on_monitor(
            || IsWindowVisible(hwnd) != 0,
            || on_same_monitor(hwnd, x, y),
            || {
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    x,
                    y,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
                ) != 0
            },
        )
    }
}

/// Places `hwnd` topmost at the given screen pixels and shows it, never activating it: the
/// target keeps the focus and the keys.
pub fn show_without_activation(hwnd: isize, x: i32, y: i32, width: i32, height: i32) -> bool {
    let hwnd = hwnd as HWND;
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let wanted = style | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST) as isize;
        if wanted != style {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, wanted);
        }
        place_and_show_overlay(
            OverlayRect {
                x,
                y,
                width,
                height,
            },
            || IsWindowVisible(hwnd) != 0,
            || on_same_monitor(hwnd, x, y),
            || {
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    x,
                    y,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
                ) != 0
            },
            |rect| {
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    rect.x,
                    rect.y,
                    rect.width,
                    rect.height,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                ) != 0
            },
            || window_rect(hwnd),
        )
    }
}
