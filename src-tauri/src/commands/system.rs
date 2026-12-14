//! Process lifetime and OS-level probes (cursor, selection).
use crate::{app_state::Managed, error::CommandError};
use quicker_platform::health::PauseReasons;
use std::sync::atomic::Ordering;
use tauri::Manager;

#[tauri::command]
pub fn get_cursor() -> serde_json::Value {
    quicker_platform::cursor()
}
#[tauri::command]
pub async fn list_running_apps() -> Result<Vec<quicker_platform::RunningApp>, CommandError> {
    tauri::async_runtime::spawn_blocking(quicker_platform::running_apps)
        .await
        .map_err(CommandError::task_failed)
}
#[tauri::command]
pub async fn capture_selection(app: tauri::AppHandle) -> Result<serde_json::Value, CommandError> {
    let w = app.get_webview_window("main");
    if let Some(w) = &w {
        w.hide().map_err(CommandError::internal)?
    }
    let result = tauri::async_runtime::spawn_blocking(|| {
        std::thread::sleep(std::time::Duration::from_secs(3));
        quicker_platform::capture_selection()
    })
    .await;
    if let Some(w) = w {
        let _ = w.show();
    }
    let text = result
        .map_err(CommandError::task_failed)?
        .map_err(CommandError::internal)?;
    Ok(
        serde_json::json!({"text":text,"status":"success","message":"Selection read through accessibility; clipboard unchanged"}),
    )
}
/// 「去授权」 (docs/ipc-contract-0.4.md §5): asks macOS again for the missing
/// permissions and, when something stays ungranted, opens the privacy pane
/// for it. The engine thread polls the permissions and installs its tap on
/// its own once they are granted. Other platforms have nothing to grant.
#[tauri::command]
pub fn request_permissions() -> Result<serde_json::Value, CommandError> {
    #[cfg(target_os = "macos")]
    {
        let granted = quicker_platform::request_permissions();
        tracing::info!(event = "permissions.requested", granted, source = "ui");
        if !granted {
            quicker_platform::open_permission_settings().map_err(CommandError::internal)?;
        }
        Ok(serde_json::json!({"granted": granted, "supported": true}))
    }
    #[cfg(not(target_os = "macos"))]
    Ok(serde_json::json!({"granted": true, "supported": false}))
}
#[tauri::command]
pub fn exit_app(app: tauri::AppHandle) {
    let state = app.state::<Managed>();
    let s = state.lock();
    s.engine.cancel.store(true, Ordering::SeqCst);
    s.runtime.set_pause(PauseReasons::MANUAL, true);
    crate::store::clear_run_marker_on_session_end();
    app.exit(0)
}
