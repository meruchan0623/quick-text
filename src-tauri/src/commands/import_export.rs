//! File pickers. 0.5 adds `export` and 0.5.x `import_preview` / `import_commit`
//! here; the legacy `export_config` / `import_config` live in `legacy.rs`.
use crate::{app_state::Managed, error::CommandError};
use tauri::Manager;

/// A file dialog filter: display name and extensions without the dot.
pub type Filter = (&'static str, &'static [&'static str]);

/// Configuration packages (`export_config`, `import_config`, `choose_file("import")`).
pub const CONFIG_FILTERS: &[Filter] = &[("Quicktext 配置包", &["zip"])];
pub const IMPORT_FILTERS: &[Filter] = &[("配置包或 Excel 指令表", &["json", "xlsx", "zip"])];
/// Formats `preview_image` can decode: the `image` crate features in Cargo.toml.
const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "bmp", "ico", "tif", "tiff", "webp",
];
const TEXT_EXTENSIONS: &[&str] = &[
    "txt", "md", "csv", "tsv", "log", "html", "htm", "xml", "json",
];

/// Extension filters per `choose_file` kind (B-42). Text sources may use any
/// extension, so that kind keeps an "all files" choice; `files` (attachments
/// pasted as files) and unknown kinds are not filtered.
fn filters(kind: &str) -> &'static [Filter] {
    match kind {
        "import" => IMPORT_FILTERS,
        "image" => &[("图片", IMAGE_EXTENSIONS)],
        "text" => &[("文本文件", TEXT_EXTENSIONS), ("所有文件", &["*"])],
        _ => &[],
    }
}

pub fn async_dialog(filters: &[Filter]) -> rfd::AsyncFileDialog {
    filters.iter().fold(
        rfd::AsyncFileDialog::new(),
        |dialog, &(name, extensions)| dialog.add_filter(name, extensions),
    )
}

/// Returns `Ok(None)` when the user cancels the dialog.
#[tauri::command]
pub fn choose_file(kind: String) -> Result<Option<Vec<String>>, CommandError> {
    let dialog = filters(&kind)
        .iter()
        .fold(rfd::FileDialog::new(), |d, &(name, extensions)| {
            d.add_filter(name, extensions)
        });
    Ok(if kind == "files" {
        dialog.pick_files().map(|p| {
            p.into_iter()
                .map(|x| x.to_string_lossy().into_owned())
                .collect()
        })
    } else {
        dialog
            .pick_file()
            .map(|p| vec![p.to_string_lossy().into_owned()])
    })
}

/// Generate outside the store lock; only the protected atomic write holds it.
#[tauri::command]
pub async fn export_excel_template(
    path: Option<String>,
    app: tauri::AppHandle,
) -> Result<Option<String>, CommandError> {
    let target = match path {
        Some(path) => std::path::PathBuf::from(path),
        None => match async_dialog(&[("Excel 填写模板", &["xlsx"])])
            .set_file_name("quicktext-template.xlsx")
            .save_file()
            .await
        {
            Some(handle) => handle.path().to_path_buf(),
            None => return Ok(None),
        },
    };
    tauri::async_runtime::spawn_blocking(move || {
        let store = app.state::<Managed>();
        let bytes = crate::excel::template().map_err(CommandError::validation)?;
        store.lock().export_bytes(&target, &bytes)?;
        Ok(Some(target.to_string_lossy().into_owned()))
    })
    .await
    .map_err(CommandError::task_failed)?
}

/// Export the active configuration; generation uses a coherent JSON-equivalent snapshot.
#[tauri::command]
pub async fn export_excel_config(
    path: Option<String>,
    app: tauri::AppHandle,
) -> Result<Option<String>, CommandError> {
    let target = match path {
        Some(path) => std::path::PathBuf::from(path),
        None => match async_dialog(&[("Excel 配置", &["xlsx"])])
            .set_file_name("quicktext-config.xlsx")
            .save_file()
            .await
        {
            Some(handle) => handle.path().to_path_buf(),
            None => return Ok(None),
        },
    };
    tauri::async_runtime::spawn_blocking(move || {
        let store = app.state::<Managed>();
        let snapshot = store.lock().export_snapshot()?;
        let bytes = crate::excel::export_config(&snapshot).map_err(CommandError::validation)?;
        store.lock().export_bytes(&target, &bytes)?;
        Ok(Some(target.to_string_lossy().into_owned()))
    })
    .await
    .map_err(CommandError::task_failed)?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_follow_the_file_kind() {
        assert_eq!(filters("import"), IMPORT_FILTERS);
        assert_eq!(IMPORT_FILTERS[0].1, ["json", "xlsx", "zip"]);
        assert_eq!(CONFIG_FILTERS[0].1, ["zip"]);
        assert_eq!(filters("image")[0].1, IMAGE_EXTENSIONS);
        assert!(filters("text").iter().any(|(_, x)| x == &["*"]));
        assert!(filters("files").is_empty());
        assert!(filters("unknown").is_empty());
    }

    #[test]
    fn image_filter_lists_only_decodable_formats() {
        for extension in IMAGE_EXTENSIONS {
            let format = image::ImageFormat::from_extension(extension)
                .unwrap_or_else(|| panic!("{extension} is not an image extension"));
            assert!(format.reading_enabled(), "{extension} decoder is disabled");
        }
    }
}
