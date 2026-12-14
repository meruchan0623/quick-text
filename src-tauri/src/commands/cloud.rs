//! Team phrase commands (docs/cloud-phrases.md §5). Every command returns the
//! `CloudState` after it; changes are also sent as `cloud-state`. Arguments are
//! snake_case like the other 0.4 commands.
use crate::{
    app_state::Managed,
    cloud::{self, CloudMappingBatchPatch, CloudSettingsInput, CloudState, CloudSync, Trigger},
    error::CommandError,
};
use quicker_domain::CloudMapping;
use tauri::{AppHandle, Manager, State};

#[tauri::command(rename_all = "snake_case")]
pub fn get_cloud_state(store: State<Managed>) -> CloudState {
    store.lock().cloud_state()
}

/// Saves the settings (`key`: absent or null keeps the stored key, `""`
/// clears it); `validation` for an address that is not https (or http to
/// localhost), a key with characters a header cannot carry, or an interval
/// outside 0/15/30/60/120/240. With the subscription on, a sync starts right
/// after; this returns without waiting for it (its start and end are
/// `cloud-state` events).
#[tauri::command(rename_all = "snake_case")]
pub fn set_cloud_settings(
    settings: CloudSettingsInput,
    app: AppHandle,
    store: State<Managed>,
    hub: State<CloudSync>,
) -> Result<CloudState, CommandError> {
    let state = cloud::apply_settings(&store, &hub, settings)?;
    if state.settings.enabled {
        tauri::async_runtime::spawn(async move {
            let store = app.state::<Managed>();
            let hub = app.state::<CloudSync>();
            cloud::sync(&store, &hub, Trigger::Settings).await;
        });
    }
    Ok(state)
}

/// Waits for the sync to end. A failed sync is not an error: see
/// `status.last_error`.
#[tauri::command(rename_all = "snake_case")]
pub async fn sync_cloud_now(
    store: State<'_, Managed>,
    hub: State<'_, CloudSync>,
) -> Result<CloudState, CommandError> {
    Ok(cloud::sync(&store, &hub, Trigger::Manual).await)
}

/// `ids` without the `cloud:` prefix.
#[tauri::command(rename_all = "snake_case")]
pub fn set_cloud_rules_disabled(
    ids: Vec<String>,
    disabled: bool,
    store: State<Managed>,
    hub: State<CloudSync>,
) -> Result<CloudState, CommandError> {
    cloud::set_rules_disabled(&store, &hub, ids, disabled)
}

#[tauri::command(rename_all = "snake_case")]
pub fn map_cloud_rules(
    ids: Vec<String>,
    store: State<Managed>,
    hub: State<CloudSync>,
) -> Result<CloudState, CommandError> {
    cloud::map_rules(&store, &hub, ids)
}

#[tauri::command(rename_all = "snake_case")]
pub fn unmap_cloud_rules(
    ids: Vec<String>,
    store: State<Managed>,
    hub: State<CloudSync>,
) -> Result<CloudState, CommandError> {
    cloud::unmap_rules(&store, &hub, ids)
}

#[tauri::command(rename_all = "snake_case")]
pub fn update_cloud_mapping(
    mapping: CloudMapping,
    store: State<Managed>,
    hub: State<CloudSync>,
) -> Result<CloudState, CommandError> {
    cloud::update_mapping(&store, &hub, mapping)
}

#[tauri::command(rename_all = "snake_case")]
pub fn batch_update_cloud_mappings(
    ids: Vec<String>,
    patch: CloudMappingBatchPatch,
    store: State<Managed>,
    hub: State<CloudSync>,
) -> Result<CloudState, CommandError> {
    cloud::batch_update_mappings(&store, &hub, ids, patch)
}
