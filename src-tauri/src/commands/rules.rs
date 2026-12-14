//! Rule editing helpers without side effects: validation, trial matching,
//! script parsing and content previews.
use crate::{
    app_state::Managed,
    error::{CommandError, IoOp},
};
use quicker_domain::*;
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
};
use tauri::{Manager, State};

#[derive(Serialize)]
pub struct Validation {
    valid: bool,
    errors: Vec<Diagnostic>,
}
#[tauri::command]
pub fn validate_config(config: Config) -> Validation {
    let errors = compile_config(&config).err().unwrap_or_default();
    Validation {
        valid: errors.is_empty(),
        errors,
    }
}
#[tauri::command]
pub fn test_rule(
    rule: Rule,
    input: String,
    store: State<Managed>,
) -> Result<serde_json::Value, CommandError> {
    let globals = store.lock().active.globals.clone();
    let terminator = rule
        .terminator
        .as_ref()
        .map(|t| &t.keys)
        .unwrap_or(&globals.terminators)
        .first()
        .cloned();
    let config = Config {
        rules: vec![rule.clone()],
        globals,
        ..Default::default()
    };
    let compiled = compile_config(&config).map_err(CommandError::validation)?;
    let ctx = ForegroundContext::default();
    let matched = compiled.match_input(
        &input,
        if rule.trigger_mode == TriggerMode::Immediate {
            None
        } else {
            terminator.as_deref()
        },
        &ctx,
    );
    serde_json::to_value(matched).map_err(CommandError::internal)
}
#[tauri::command]
pub fn parse_source(dialect: Dialect, source: String) -> serde_json::Value {
    match parse_dialect(dialect, &source) {
        Ok(plan) => serde_json::json!({"plan":plan,"diagnostics":[]}),
        Err(errors) => serde_json::json!({"plan":null,"diagnostics":errors}),
    }
}
#[tauri::command]
pub async fn preview_file(source: ContentSource) -> Result<String, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        read_content_source(&source).map_err(CommandError::validation)
    })
    .await
    .map_err(CommandError::task_failed)?
}
#[tauri::command]
pub async fn preview_image(path: String) -> Result<String, CommandError> {
    tauri::async_runtime::spawn_blocking(move || thumbnail_data_url(Path::new(&path)))
        .await
        .map_err(CommandError::task_failed)?
}
/// `import_image_asset` (docs/image-and-zip-package.md §7): checks the image and copies it into
/// the asset library; the rule no longer depends on the original file.
#[tauri::command]
pub async fn import_image_asset(
    path: String,
    app: tauri::AppHandle,
) -> Result<crate::assets::ImportedAsset, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = app.state::<Managed>().lock().dir().to_path_buf();
        crate::assets::import_file(&dir, Path::new(&path))
    })
    .await
    .map_err(CommandError::task_failed)?
}
/// `preview_image_asset` (§7): a library image as `preview_image` shows a file. Only an asset name
/// is accepted, so this cannot be pointed at any other file.
#[tauri::command]
pub async fn preview_image_asset(
    asset: String,
    app: tauri::AppHandle,
) -> Result<String, CommandError> {
    if !is_asset_name(&asset) {
        return Err(CommandError::validation(vec![Diagnostic::error(
            IMAGE_ASSET,
            AssetError::InvalidName.message(),
            SourceSpan::default(),
        )
        .at("asset")]));
    }
    tauri::async_runtime::spawn_blocking(move || {
        let dir = app.state::<Managed>().lock().dir().to_path_buf();
        let file: PathBuf = crate::assets::dir(&dir).join(asset);
        thumbnail_data_url(&file)
    })
    .await
    .map_err(CommandError::task_failed)?
}
fn thumbnail_data_url(file: &Path) -> Result<String, CommandError> {
    use base64::Engine;
    let metadata = fs::metadata(file).map_err(|e| CommandError::io(IoOp::Read, Some(file), &e))?;
    if metadata.len() > 32_000_000 {
        return Err(CommandError::invalid_file(
            "image_too_large",
            "Image exceeds 32 MB",
            file,
        ));
    }
    let image = image::open(file).map_err(|e| match e {
        image::ImageError::IoError(e) => CommandError::io(IoOp::Read, Some(file), &e),
        e => CommandError::invalid_file("image_decode", e.to_string(), file),
    })?;
    let image = image.thumbnail(640, 480);
    let mut bytes = std::io::Cursor::new(vec![]);
    image
        .write_to(&mut bytes, image::ImageFormat::Png)
        .map_err(CommandError::internal)?;
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes.into_inner())
    ))
}
