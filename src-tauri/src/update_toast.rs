//! The small 「新版本已就绪」 toast at the bottom right of the primary monitor's work area, shown
//! once a background update is downloaded and verified ([`crate::autoupdate`]). Its 「重启更新」
//! calls `install_update`; 「稍后」 calls [`dismiss_update_toast`]. The tray entry stays either way.
use tauri::{
    AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

pub const LABEL: &str = "update-toast";
const WIDTH: f64 = 300.0;
const HEIGHT: f64 = 104.0;
const MARGIN: f64 = 16.0;

pub fn show(app: &AppHandle, version: &str) -> tauri::Result<()> {
    if let Some(old) = app.get_webview_window(LABEL) {
        let _ = old.destroy();
    }
    let version: String = version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
        .collect();
    let url = WebviewUrl::App(format!("update.html?v={version}").into());
    let builder = WebviewWindowBuilder::new(app, LABEL, url)
        .title("Quicktext 更新")
        .decorations(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .focused(false)
        .visible(false)
        .shadow(false)
        .inner_size(WIDTH, HEIGHT);
    #[cfg(windows)]
    let builder = builder.transparent(true);
    let window = builder.build()?;
    place(app, &window);
    window.show()
}

fn place(app: &AppHandle, window: &WebviewWindow) {
    let Some(monitor) = app.primary_monitor().ok().flatten() else {
        return;
    };
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let x = area.position.x + area.size.width as i32 - ((WIDTH + MARGIN) * scale) as i32;
    let y = area.position.y + area.size.height as i32 - ((HEIGHT + MARGIN) * scale) as i32;
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

/// 「稍后」 or the close button: hide the toast; the tray entry still offers the update.
#[tauri::command]
pub fn dismiss_update_toast(app: AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.destroy();
    }
}
