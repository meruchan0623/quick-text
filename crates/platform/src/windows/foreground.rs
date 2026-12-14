//! Foreground window identity, running application enumeration, and cursor geometry.
use super::protection::{native_input_protection, protection_block};
use super::*;
use crate::traits::{ForegroundProbe, InputContext};
use std::collections::{HashMap, HashSet};
use windows_sys::Win32::{
    Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
    Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
};
pub fn cursor() -> serde_json::Value {
    unsafe {
        let mut p: POINT = zeroed();
        GetCursorPos(&mut p);
        serde_json::json!({"x":p.x,"y":p.y,"width":GetSystemMetrics(SM_CXVIRTUALSCREEN),"height":GetSystemMetrics(SM_CYVIRTUALSCREEN),"left":GetSystemMetrics(SM_XVIRTUALSCREEN),"top":GetSystemMetrics(SM_YVIRTUALSCREEN)})
    }
}
pub fn foreground() -> Foreground {
    unsafe {
        let h = GetForegroundWindow();
        let mut title = [0u16; 512];
        GetWindowTextW(h, title.as_mut_ptr(), 512);
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        let mut path = [0u16; 32768];
        let mut count = path.len() as u32;
        let process = if !p.is_null()
            && QueryFullProcessImageNameW(p, 0, path.as_mut_ptr(), &mut count) != 0
        {
            std::path::Path::new(&String::from_utf16_lossy(&path[..count as usize]))
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else {
            String::new()
        };
        if !p.is_null() {
            CloseHandle(p);
        }
        Foreground {
            id: focus_handle(h) as u64,
            platform: "windows".into(),
            bundle_id: String::new(),
            process,
            title: String::from_utf16_lossy(
                &title[..title.iter().position(|x| *x == 0).unwrap_or(512)],
            ),
        }
    }
}

struct EnumRunningAppsState {
    self_pid: u32,
    pid_cache: HashMap<u32, Option<(String, String)>>,
    seen_processes: HashSet<String>,
    candidates: Vec<(String, String)>,
}

fn query_process_image(pid: u32) -> Option<(String, String)> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut path_buf = vec![0u16; 32768];
        let mut count = path_buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, path_buf.as_mut_ptr(), &mut count) != 0;
        CloseHandle(handle);
        if !ok || count == 0 {
            return None;
        }
        let full_path = String::from_utf16_lossy(&path_buf[..count as usize]);
        let process_name = std::path::Path::new(&full_path)
            .file_name()?
            .to_string_lossy()
            .into_owned();
        if process_name.trim().is_empty() {
            return None;
        }
        Some((process_name, full_path))
    }
}

unsafe extern "system" fn enum_running_apps_window(
    hwnd: HWND,
    lparam: LPARAM,
) -> windows_sys::core::BOOL {
    if IsWindowVisible(hwnd) == 0 {
        return 1;
    }
    let state = &mut *(lparam as *mut EnumRunningAppsState);
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 || pid == state.self_pid {
        return 1;
    }
    let has_owner = !GetWindow(hwnd, GW_OWNER).is_null();
    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    let mut cloaked: u32 = 0;
    let hr = DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED as u32,
        (&mut cloaked as *mut u32).cast(),
        size_of::<u32>() as u32,
    );
    if hr != 0 {
        cloaked = 0;
    }
    let mut class_buf = [0u16; 256];
    let class_len = GetClassNameW(hwnd, class_buf.as_mut_ptr(), class_buf.len() as i32);
    let class_name = if class_len > 0 {
        String::from_utf16_lossy(&class_buf[..class_len as usize])
    } else {
        String::new()
    };

    let Some((process_name, full_path)) = state
        .pid_cache
        .entry(pid)
        .or_insert_with(|| query_process_image(pid))
        .as_ref()
    else {
        return 1;
    };

    if !crate::running_apps::should_include_windows_window(
        true,
        has_owner,
        ex_style,
        cloaked,
        &class_name,
        pid,
        state.self_pid,
        process_name,
    ) {
        return 1;
    }

    let key = process_name.to_ascii_lowercase();
    if state.seen_processes.insert(key) {
        state
            .candidates
            .push((process_name.clone(), full_path.clone()));
    }
    1
}

fn query_version_string(buf: &[u8], lang: u16, code_page: u16, field: &str) -> Option<String> {
    let sub_block = wide(&format!(
        "\\StringFileInfo\\{lang:04x}{code_page:04x}\\{field}"
    ));
    let mut val_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
    let mut val_len: u32 = 0;
    let ok = unsafe {
        VerQueryValueW(
            buf.as_ptr().cast(),
            sub_block.as_ptr(),
            &mut val_ptr,
            &mut val_len,
        )
    };
    if ok == 0 || val_ptr.is_null() || val_len == 0 {
        return None;
    }
    let slice = unsafe { std::slice::from_raw_parts(val_ptr.cast::<u16>(), val_len as usize) };
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    let text = String::from_utf16_lossy(&slice[..end]).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn read_pe_display_name(full_path: &str) -> Option<String> {
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct LangAndCodePage {
        language: u16,
        code_page: u16,
    }

    let wide_path = wide(full_path);
    let mut handle: u32 = 0;
    let size = unsafe { GetFileVersionInfoSizeW(wide_path.as_ptr(), &mut handle) };
    if size == 0 {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    let ok = unsafe { GetFileVersionInfoW(wide_path.as_ptr(), 0, size, buf.as_mut_ptr().cast()) };
    if ok == 0 {
        return None;
    }

    let mut translations: Vec<(u16, u16)> = Vec::new();
    let trans_block = wide("\\VarFileInfo\\Translation");
    let mut trans_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
    let mut trans_len: u32 = 0;
    if unsafe {
        VerQueryValueW(
            buf.as_ptr().cast(),
            trans_block.as_ptr(),
            &mut trans_ptr,
            &mut trans_len,
        )
    } != 0
        && !trans_ptr.is_null()
        && trans_len as usize >= size_of::<LangAndCodePage>()
    {
        let count = trans_len as usize / size_of::<LangAndCodePage>();
        let entries =
            unsafe { std::slice::from_raw_parts(trans_ptr.cast::<LangAndCodePage>(), count) };
        for entry in entries {
            let pair = (entry.language, entry.code_page);
            if !translations.contains(&pair) {
                translations.push(pair);
            }
        }
    }
    for fallback in [(0x0409, 0x04B0), (0x0804, 0x04B0)] {
        if !translations.contains(&fallback) {
            translations.push(fallback);
        }
    }

    for (lang, cp) in translations {
        if let Some(name) = query_version_string(&buf, lang, cp, "FileDescription")
            .or_else(|| query_version_string(&buf, lang, cp, "ProductName"))
        {
            return Some(name);
        }
    }
    None
}

/// Enumerates visible top-level Windows applications without reading window titles (B-09).
pub fn running_apps() -> Vec<RunningApp> {
    let mut state = EnumRunningAppsState {
        self_pid: unsafe { GetCurrentProcessId() },
        pid_cache: HashMap::new(),
        seen_processes: HashSet::new(),
        candidates: Vec::new(),
    };
    unsafe {
        EnumWindows(
            Some(enum_running_apps_window),
            (&mut state as *mut EnumRunningAppsState) as LPARAM,
        );
    }
    let apps = state
        .candidates
        .into_iter()
        .map(|(process_name, full_path)| {
            let pe_name = read_pe_display_name(&full_path);
            let name = crate::running_apps::windows_display_name(pe_name.as_deref(), &process_name);
            RunningApp {
                id: process_name,
                name,
                platform: "windows".into(),
            }
        })
        .collect();
    crate::running_apps::normalize_running_apps(apps)
}
pub(super) fn focus_handle(window: HWND) -> HWND {
    unsafe {
        let tid = GetWindowThreadProcessId(window, std::ptr::null_mut());
        let mut info: GUITHREADINFO = zeroed();
        info.cbSize = size_of::<GUITHREADINFO>() as u32;
        if GetGUIThreadInfo(tid, &mut info) != 0 && !info.hwndFocus.is_null() {
            info.hwndFocus
        } else {
            window
        }
    }
}
/// Production [`ForegroundProbe`]: the focused window, the native-edit and
/// cached UIA protection verdicts, and the hook-maintained focus epochs.
pub(super) struct WinForeground;
impl ForegroundProbe for WinForeground {
    fn foreground(&self) -> Foreground {
        foreground()
    }
    fn protection(&self) -> Option<String> {
        native_input_protection().or_else(protection_block)
    }
    fn input_context(&self) -> Option<InputContext> {
        unsafe {
            let top = GetForegroundWindow();
            Some(InputContext {
                focus: focus_handle(top) as u64,
                focus_epoch: observer::FOCUS_EPOCH.load(Ordering::SeqCst),
                caret_epoch: observer::CARET_EPOCH.load(Ordering::SeqCst),
                layout: GetKeyboardLayout(GetWindowThreadProcessId(top, std::ptr::null_mut()))
                    as usize as u64,
            })
        }
    }
}
