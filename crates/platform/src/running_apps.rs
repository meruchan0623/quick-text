#![allow(dead_code)]

use crate::RunningApp;
use std::collections::HashMap;

pub(crate) const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
pub(crate) const WS_EX_APPWINDOW: u32 = 0x0004_0000;
pub(crate) const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

const WINDOWS_SHELL_WINDOW_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Windows.UI.Core.CoreWindow",
];

const WINDOWS_EXCLUDED_SHELL_PROCESSES: &[&str] = &[
    "TextInputHost.exe",
    "SearchHost.exe",
    "SearchApp.exe",
    "ShellExperienceHost.exe",
    "StartMenuExperienceHost.exe",
    "LockApp.exe",
    "SystemSettingsBroker.exe",
    "WidgetService.exe",
    "Widgets.exe",
];

pub(crate) fn normalize_running_apps(apps: Vec<RunningApp>) -> Vec<RunningApp> {
    let mut deduped: HashMap<String, (RunningApp, bool)> = HashMap::new();

    for mut app in apps {
        app.id = app.id.trim().to_string();
        if app.id.is_empty() {
            continue;
        }
        app.name = app.name.trim().to_string();
        let has_distinct_name = !app.name.is_empty() && app.name != app.id;
        if app.name.is_empty() {
            app.name = app.id.clone();
        }

        let key = app.id.to_ascii_lowercase();
        match deduped.get_mut(&key) {
            Some((existing, existing_distinct)) => {
                if !*existing_distinct && has_distinct_name {
                    *existing = app;
                    *existing_distinct = true;
                }
            }
            None => {
                deduped.insert(key, (app, has_distinct_name));
            }
        }
    }

    let mut result: Vec<RunningApp> = deduped.into_values().map(|(app, _)| app).collect();
    result.sort_by(|a, b| {
        (a.name.to_ascii_lowercase(), a.id.to_ascii_lowercase())
            .cmp(&(b.name.to_ascii_lowercase(), b.id.to_ascii_lowercase()))
    });
    result
}

pub(crate) fn should_include_macos_app(
    activation_policy: isize,
    terminated: bool,
    pid: i32,
    self_pid: i32,
    bundle_id: &str,
) -> bool {
    activation_policy == 0
        && !terminated
        && pid > 0
        && pid != self_pid
        && !bundle_id.trim().is_empty()
}

pub(crate) fn is_windows_shell_window_class(class_name: &str) -> bool {
    let trimmed = class_name.trim();
    WINDOWS_SHELL_WINDOW_CLASSES
        .iter()
        .any(|c| trimmed.eq_ignore_ascii_case(c))
}

pub(crate) fn is_windows_excluded_shell_process(process_name: &str) -> bool {
    let trimmed = process_name.trim();
    WINDOWS_EXCLUDED_SHELL_PROCESSES
        .iter()
        .any(|p| trimmed.eq_ignore_ascii_case(p))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn should_include_windows_window(
    visible: bool,
    has_owner: bool,
    ex_style: u32,
    cloaked: u32,
    class_name: &str,
    pid: u32,
    self_pid: u32,
    process_name: &str,
) -> bool {
    if !visible || pid == 0 || pid == self_pid || cloaked != 0 {
        return false;
    }
    if (ex_style & WS_EX_TOOLWINDOW) != 0 {
        return false;
    }
    let is_app = (ex_style & WS_EX_APPWINDOW) != 0;
    if has_owner && !is_app {
        return false;
    }
    if (ex_style & WS_EX_NOACTIVATE) != 0 && !is_app {
        return false;
    }
    if is_windows_shell_window_class(class_name)
        || process_name.trim().is_empty()
        || is_windows_excluded_shell_process(process_name)
    {
        return false;
    }
    true
}

pub(crate) fn windows_display_name(version_name: Option<&str>, process_name: &str) -> String {
    if let Some(name) = version_name.map(str::trim).filter(|s| !s.is_empty()) {
        return name.to_string();
    }
    let process = process_name.trim();
    if process.len() > 4 && process.as_bytes()[process.len() - 4..].eq_ignore_ascii_case(b".exe") {
        let stem = process[..process.len() - 4].trim();
        if !stem.is_empty() {
            return stem.to_string();
        }
    }
    process.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, name: &str, platform: &str) -> RunningApp {
        RunningApp {
            id: id.to_string(),
            name: name.to_string(),
            platform: platform.to_string(),
        }
    }

    #[test]
    fn normalize_trims_drops_empty_dedups_and_sorts() {
        let input = vec![
            app("   ", "Blank", "macos"),
            app("com.example.Zeta", "com.example.Zeta", "macos"),
            app("COM.EXAMPLE.ZETA", "  Zeta App  ", "macos"),
            app("com.example.Alpha", "   ", "macos"),
            app("com.example.Beta", "beta", "macos"),
            app("com.example.Beta", "Beta Better", "macos"),
        ];

        let out = normalize_running_apps(input);
        assert_eq!(
            out,
            vec![
                app("com.example.Beta", "beta", "macos"),
                app("com.example.Alpha", "com.example.Alpha", "macos"),
                app("COM.EXAMPLE.ZETA", "Zeta App", "macos"),
            ]
        );
    }

    #[test]
    fn normalize_prefers_distinct_name_over_empty_or_id_fallback() {
        let input = vec![
            app("com.foo.Bar", "", "macos"),
            app("COM.FOO.BAR", "Foo Bar", "macos"),
        ];
        assert_eq!(
            normalize_running_apps(input),
            vec![app("COM.FOO.BAR", "Foo Bar", "macos")]
        );
    }

    #[test]
    fn normalize_sorts_by_name_then_id_case_insensitively() {
        let input = vec![
            app("com.b", "Same", "windows"),
            app("com.A", "same", "windows"),
            app("com.c", "Alpha", "windows"),
        ];
        let out = normalize_running_apps(input);
        assert_eq!(
            out,
            vec![
                app("com.c", "Alpha", "windows"),
                app("com.A", "same", "windows"),
                app("com.b", "Same", "windows"),
            ]
        );
    }

    #[test]
    fn macos_app_inclusion_rules() {
        assert!(should_include_macos_app(
            0,
            false,
            100,
            50,
            "com.apple.Safari"
        ));
        assert!(!should_include_macos_app(
            1,
            false,
            100,
            50,
            "com.apple.Safari"
        ));
        assert!(!should_include_macos_app(
            2,
            false,
            100,
            50,
            "com.apple.Safari"
        ));
        assert!(!should_include_macos_app(
            0,
            true,
            100,
            50,
            "com.apple.Safari"
        ));
        assert!(!should_include_macos_app(
            0,
            false,
            0,
            50,
            "com.apple.Safari"
        ));
        assert!(!should_include_macos_app(
            0,
            false,
            -1,
            50,
            "com.apple.Safari"
        ));
        assert!(!should_include_macos_app(
            0,
            false,
            50,
            50,
            "com.apple.Safari"
        ));
        assert!(!should_include_macos_app(0, false, 100, 50, "   "));
    }

    #[test]
    fn windows_shell_classes_and_processes_match_case_insensitively() {
        for cls in [
            "Progman",
            "progman",
            "WorkerW",
            "Shell_TrayWnd",
            "Shell_SecondaryTrayWnd",
            "Windows.UI.Core.CoreWindow",
        ] {
            assert!(is_windows_shell_window_class(cls));
        }
        assert!(!is_windows_shell_window_class("CabinetWClass"));

        for proc_name in [
            "TextInputHost.exe",
            "textinputhost.EXE",
            "SearchHost.exe",
            "SearchApp.exe",
            "ShellExperienceHost.exe",
            "StartMenuExperienceHost.exe",
            "LockApp.exe",
            "SystemSettingsBroker.exe",
            "WidgetService.exe",
            "Widgets.exe",
        ] {
            assert!(is_windows_excluded_shell_process(proc_name));
        }
        assert!(!is_windows_excluded_shell_process("explorer.exe"));
    }

    #[test]
    fn windows_window_inclusion_rules_and_explorer_cabinet() {
        // Normal window
        assert!(should_include_windows_window(
            true,
            false,
            0,
            0,
            "Notepad",
            100,
            50,
            "notepad.exe"
        ));
        // Explorer file browser (CabinetWClass + explorer.exe) should be included
        assert!(should_include_windows_window(
            true,
            false,
            0,
            0,
            "CabinetWClass",
            101,
            50,
            "explorer.exe"
        ));
        // Hidden, pid 0, self_pid, cloaked
        assert!(!should_include_windows_window(
            false,
            false,
            0,
            0,
            "Notepad",
            100,
            50,
            "notepad.exe"
        ));
        assert!(!should_include_windows_window(
            true,
            false,
            0,
            0,
            "Notepad",
            0,
            50,
            "notepad.exe"
        ));
        assert!(!should_include_windows_window(
            true,
            false,
            0,
            0,
            "Notepad",
            50,
            50,
            "notepad.exe"
        ));
        assert!(!should_include_windows_window(
            true,
            false,
            0,
            1,
            "Notepad",
            100,
            50,
            "notepad.exe"
        ));
        // Toolwindow rejected even with WS_EX_APPWINDOW
        assert!(!should_include_windows_window(
            true,
            false,
            WS_EX_TOOLWINDOW | WS_EX_APPWINDOW,
            0,
            "Notepad",
            100,
            50,
            "notepad.exe"
        ));
        // Owned window rejected unless WS_EX_APPWINDOW
        assert!(!should_include_windows_window(
            true,
            true,
            0,
            0,
            "Notepad",
            100,
            50,
            "notepad.exe"
        ));
        assert!(should_include_windows_window(
            true,
            true,
            WS_EX_APPWINDOW,
            0,
            "Notepad",
            100,
            50,
            "notepad.exe"
        ));
        // Noactivate rejected unless WS_EX_APPWINDOW
        assert!(!should_include_windows_window(
            true,
            false,
            WS_EX_NOACTIVATE,
            0,
            "Notepad",
            100,
            50,
            "notepad.exe"
        ));
        assert!(should_include_windows_window(
            true,
            false,
            WS_EX_NOACTIVATE | WS_EX_APPWINDOW,
            0,
            "Notepad",
            100,
            50,
            "notepad.exe"
        ));
        // Shell window class / empty process / excluded shell process rejected
        assert!(!should_include_windows_window(
            true,
            false,
            0,
            0,
            "Shell_TrayWnd",
            100,
            50,
            "explorer.exe"
        ));
        assert!(!should_include_windows_window(
            true, false, 0, 0, "Notepad", 100, 50, "   "
        ));
        assert!(!should_include_windows_window(
            true,
            false,
            0,
            0,
            "ApplicationFrameWindow",
            100,
            50,
            "SearchHost.exe"
        ));
    }

    #[test]
    fn windows_display_name_fallbacks() {
        assert_eq!(
            windows_display_name(Some("  Google Chrome  "), "chrome.exe"),
            "Google Chrome"
        );
        assert_eq!(windows_display_name(Some("   "), "notepad.EXE"), "notepad");
        assert_eq!(windows_display_name(None, "Code.Exe"), "Code");
        assert_eq!(windows_display_name(None, ".exe"), ".exe");
        assert_eq!(windows_display_name(None, "custom-bin"), "custom-bin");
    }
}
