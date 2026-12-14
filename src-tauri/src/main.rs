#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app_state;
mod assets;
mod autostart;
mod autoupdate;
mod cloud;
mod commands;
mod config_package;
mod diagnostics;
mod error;
mod events;
mod excel;
mod faults;
mod hint;
mod lkg;
mod package_zip;
mod startup;
mod store;
mod tray;
mod update;
mod update_toast;

use app_state::{DataDir, Managed};
use std::{path::PathBuf, sync::Arc};
use tauri::Manager;

fn main() {
    // Keeps the frontend record (bottom of this file) in the binary: the
    // linker drops an unreferenced static, `#[used]` included.
    std::hint::black_box(FRONTEND_DIST_RECORD);
    diagnostics::panic::install();
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show_main(app);
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            // Release isolation is available only in the explicit input acceptance mode.
            let acceptance_dir =
                if cfg!(debug_assertions) || quicker_platform::acceptance_test_input_enabled() {
                    std::env::var_os("QUICKER_TEXT_DATA_DIR")
                        .filter(|value| !value.is_empty())
                        .map(PathBuf::from)
                } else {
                    None
                };
            let (dir, migration) = match acceptance_dir {
                Some(dir) => (dir, store::legacy::Migration::None),
                None => store::legacy::migrate_data_dir(app.path().app_data_dir()?),
            };
            // Logging comes first so the store and every command can log
            // (`CommandError::internal` trace ids must be findable).
            diagnostics::logging::init(&dir);
            diagnostics::panic::set_crash_dir(dir.clone());
            tracing::info!(
                event = "app.start",
                version = env!("CARGO_PKG_VERSION"),
                debug_build = cfg!(debug_assertions),
                "Quicktext starting"
            );
            store::legacy::log_migration(&migration);
            app.manage(DataDir(dir.clone()));
            app.manage(commands::diagnostics::BundledAssets::embedded(
                &app.asset_resolver(),
            ));
            app.manage(diagnostics::level::LogLevelControl::start(
                dir.clone(),
                Arc::new(quicker_platform::traits::SystemClock),
                Arc::new(diagnostics::logging::apply_level),
            ));
            let mut store = store::Store::load(dir);
            store::prefs::apply_clipboard_options(&store.app_prefs().clipboard);
            let hint_prefs = store.app_prefs().candidate_hint.clone();
            // Team phrases from the cache, before the engine starts
            // (docs/cloud-phrases.md §3): they work offline too.
            cloud::init(&mut store);
            let engine = store.engine.clone();
            let runtime = store.runtime.clone();
            let engine_for_hint = store.engine.clone();
            app.manage(Managed::new(store));
            // The tray and the EventBus come before anything that can
            // change the engine or find a problem, so the frontend and the
            // tray miss nothing after the state `load_state` reads.
            let (pause_item, tray_menu) = tray::build(app)?;
            autoupdate::init(app.handle(), tray_menu);
            let status = tray::TrayStatus::new(app.handle().clone(), pause_item, engine.clone());
            let bus = {
                let managed = app.state::<Managed>();
                let mut store = managed.lock();
                // B-04: marks the active revision last-known-good once it
                // has proven itself; runs on the bus thread.
                let lkg = lkg::LkgTracker::new(
                    &runtime,
                    store.store_state(),
                    lkg::mark_in(app.handle().clone()),
                )
                // Team phrase runs never prove a personal revision.
                .only_personal(store.personal_rule_ids());
                let bus = events::EventBus::start(
                    &runtime,
                    store.store_state(),
                    app.handle().clone(),
                    Box::new(events::Observers(vec![Box::new(status), Box::new(lkg)])),
                );
                store.set_problem_sink(bus.problem_sink());
                // Review A9: writes the revision and safe mode into the
                // bus's view as the baseline, here, under this store lock
                // (nothing sent, nothing waited for); every later change
                // is a `store-state` above it. Commands reach the bus only
                // after `manage` below.
                store.set_store_sink(bus.store_sink());
                store.set_cloud_sink(bus.cloud_sink());
                bus
            };
            app.manage(bus);
            app.manage(cloud::CloudSync::new());
            startup::after_load(app.handle());
            #[cfg(target_os = "macos")]
            startup::request_missing_permissions(&app.state::<DataDir>().0);
            startup::start_engine(engine, runtime);
            // The first team phrase download, then the timer, in the background.
            cloud::start(app.handle());
            // B-10: waits for Healthy, runs the self-test, then listens or
            // stays paused and says why.
            startup::spawn_self_test(app.handle().clone());
            // The window (`create: false` in tauri.conf.json) is built only
            // now, after the engine has started, so creating the webview
            // does not delay listening. It starts hidden: the app stays in
            // the tray until the user opens it.
            if let Some(config) = app.config().app.windows.first() {
                tauri::WebviewWindowBuilder::from_config(app.handle(), config)?.build()?;
            }
            // The beginner typing hint (settings 「新手提示」), off unless turned on.
            app.manage(hint::HintControl::start(
                app.handle(),
                engine_for_hint,
                hint_prefs,
            ));
            if !std::env::args().any(|x| x == "--background") {
                tray::notify(
                    app.handle(),
                    "Quicktext 已在托盘运行",
                    "单击托盘图标打开管理界面。",
                );
            }
            Ok(())
        })
        .on_window_event(|w, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = w.hide();
                // macOS: Cmd+W / the close button leaves only the menu-bar
                // tray; drop the Dock icon until the window is shown again.
                #[cfg(target_os = "macos")]
                let _ = w
                    .app_handle()
                    .set_activation_policy(tauri::ActivationPolicy::Accessory);
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::runtime::load_state,
            commands::legacy::save_config,
            commands::legacy::rollback,
            commands::runtime::set_paused,
            commands::rules::validate_config,
            commands::rules::test_rule,
            commands::rules::parse_source,
            commands::runtime::cancel_execution,
            commands::runtime::execute_action,
            commands::legacy::get_foreground,
            commands::import_export::choose_file,
            commands::legacy::export_config,
            commands::import_export::export_excel_template,
            commands::import_export::export_excel_config,
            commands::legacy::import_config,
            commands::runtime::start_recording,
            commands::runtime::stop_recording,
            commands::settings::set_autostart,
            commands::settings::set_auto_listen,
            commands::settings::set_candidate_hint,
            commands::settings::set_tutorial_seen_version,
            commands::settings::preview_candidate_hint,
            commands::settings::candidate_hint_measured,
            commands::rules::preview_file,
            commands::rules::preview_image,
            commands::rules::import_image_asset,
            commands::rules::preview_image_asset,
            commands::system::get_cursor,
            commands::system::capture_selection,
            commands::system::exit_app,
            commands::system::request_permissions,
            commands::system::list_running_apps,
            commands::diagnostics::set_log_level,
            commands::diagnostics::export_diagnostics,
            commands::diagnostics::open_log_dir,
            commands::diagnostics::open_data_dir,
            commands::diagnostics::open_project_page,
            commands::diagnostics::log_frontend_error,
            commands::diagnostics::report_metric,
            commands::runtime::startup_problems,
            commands::engine::get_runtime_snapshot,
            commands::engine::get_health,
            commands::engine::repair_engine,
            commands::engine::get_capabilities,
            commands::engine::list_history,
            commands::engine::clear_history,
            commands::engine::explain_last_miss,
            commands::engine::self_test,
            commands::cloud::get_cloud_state,
            commands::cloud::set_cloud_settings,
            commands::cloud::sync_cloud_now,
            commands::cloud::set_cloud_rules_disabled,
            commands::cloud::map_cloud_rules,
            commands::cloud::unmap_cloud_rules,
            commands::cloud::update_cloud_mapping,
            commands::cloud::batch_update_cloud_mappings,
            commands::update::app_version,
            commands::update::check_update,
            commands::update::download_update,
            commands::update::install_update,
            update_toast::dismiss_update_toast,
            #[cfg(feature = "fault-injection")]
            commands::engine::debug_inject_fault
        ])
        .build(tauri::generate_context!())
        .expect("Quicktext startup failed")
        .run(|app, event| {
            // macOS: clicking the Dock icon (or opening the app again) while the
            // window is hidden in the menu bar brings it back.
            #[cfg(target_os = "macos")]
            if matches!(event, tauri::RunEvent::Reopen { .. }) {
                tray::show_main(app);
            }
            let exiting = matches!(event, tauri::RunEvent::Exit);
            // Clears the run marker (safe mode, B-04) before the exit is logged,
            // so the final flush also covers anything it logs.
            startup::on_run_event(app, event);
            if exiting {
                tracing::info!(event = "app.exit", "Quicktext exiting");
                diagnostics::logging::flush();
                autoupdate::install_on_exit(app);
            }
        });
}

// B-52, Codex F3-1: the test-only features never reach an optimized build of
// the app. Nothing in the repository builds it that way (scripts,
// docs: fault injection and the mock run under `cargo test` and debug builds),
// so any such build is a mistake, caught here before it can be packaged.
// Tests and debug builds keep both (`debug_assertions` is on).
#[cfg(all(
    not(debug_assertions),
    any(feature = "fault-injection", feature = "mock")
))]
compile_error!(
    "the `fault-injection` and `mock` features are for tests and debug builds only (B-52); \
     build the release app without them, or use a profile with debug-assertions = true"
);

// FE-18 / B-52, Codex review 1: which frontend this binary embeds. build.rs
// hashes the directory `tauri::generate_context!` embeds; the packaging
// scripts (scripts/check-embedded-frontend.ps1) find this string in the exe
// and scan the frontend directory only if its digest is the same, so a dist/
// rebuilt after the exe (or never compiled into it) cannot stand in for the
// one that ships. `unavailable` when build.rs could not hash the directory,
// `dev-mode` in Tauri's development mode (no frontend embedded); the
// packaging check refuses both.
static FRONTEND_DIST_RECORD: &str = concat!(
    "quicker-text-frontend-dist-sha256:",
    env!("QUICKER_TEXT_FRONTEND_DIST_SHA256")
);
