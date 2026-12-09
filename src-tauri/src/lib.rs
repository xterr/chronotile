mod api;
#[cfg(desktop)]
mod badge;
mod cache;
mod commands;
mod error;
mod hist;
mod service;
mod sessions;
mod signals;
mod snapshot;
mod sync;
#[cfg(desktop)]
mod tray;

use std::path::Path;
use std::sync::Arc;

use tauri::Manager;

use api::client::Http;
use commands::AppState;
use service::discovery::Roots;
use service::Registry;
use sync::Engine;

#[cfg(target_os = "macos")]
const CHECK_UPDATES_MENU_ID: &str = "check-for-updates";
#[cfg(target_os = "macos")]
const CHECK_UPDATES_EVENT: &str = "chronotile://check-for-updates";

/// Setting an application menu replaces the macOS default wholesale, so the
/// standard Edit and Window submenus have to be rebuilt here or the app loses
/// copy, paste and select-all in its text fields.
#[cfg(target_os = "macos")]
fn build_menu<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> tauri::Result<tauri::menu::Menu<R>> {
    use tauri::menu::{AboutMetadata, MenuBuilder, SubmenuBuilder};

    let app_menu = SubmenuBuilder::new(app, "Chronotile")
        .about(Some(AboutMetadata::default()))
        .separator()
        .text(CHECK_UPDATES_MENU_ID, "Check for Updates…")
        .separator()
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .quit()
        .build()?;

    let edit_menu = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;

    let window_menu = SubmenuBuilder::new(app, "Window")
        .minimize()
        .fullscreen()
        .separator()
        .close_window()
        .build()?;

    MenuBuilder::new(app)
        .items(&[&app_menu, &edit_menu, &window_menu])
        .build()
}

/// Removes what Chronotile 1.x left behind: its database cache, the pricing
/// catalog and the custom database list.
fn delete_v1_leftovers(data_dir: &Path, config_dir: &Path) {
    let files = ["cache.db", "cache.db-wal", "cache.db-shm", "pricing.json"]
        .iter()
        .map(|name| data_dir.join(name))
        .chain(std::iter::once(config_dir.join("sources.json")));
    for file in files {
        match std::fs::remove_file(&file) {
            Ok(()) => log::info!("removed v1 leftover {}", file.display()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => log::warn!("could not remove {}: {err}", file.display()),
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default().plugin(tauri_plugin_dialog::init());

    #[cfg(target_os = "macos")]
    let builder = builder.menu(build_menu).on_menu_event(|handle, event| {
        use tauri::Emitter;
        if event.id().0.as_str() == CHECK_UPDATES_MENU_ID {
            let _ = handle.emit(CHECK_UPDATES_EVENT, ());
        }
    });

    #[cfg(desktop)]
    let builder = builder.on_window_event(tray::on_window_event);

    builder
        .setup(|app| {
            #[cfg(desktop)]
            {
                app.handle()
                    .plugin(tauri_plugin_updater::Builder::new().build())?;
                app.handle().plugin(tauri_plugin_process::init())?;
                app.handle().plugin(tauri_plugin_positioner::init())?;
            }

            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            let config_dir = app.path().app_config_dir()?;
            let data_dir = app.path().app_data_dir()?;
            delete_v1_leftovers(&data_dir, &config_dir);
            let cache = Arc::new(cache::Cache::open(&data_dir).map_err(std::io::Error::other)?);
            let registry = Registry::new(Roots::from_env(), config_dir);
            let http = Http::new().map_err(std::io::Error::other)?;
            let signals = signals::TauriSignals::new(app.handle().clone());
            let engine = Engine::new(cache, registry, http, signals);
            engine.start();
            #[cfg(desktop)]
            tray::setup(app.handle(), engine.clone())?;
            app.manage(AppState { engine });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_services,
            commands::add_service,
            commands::remove_service,
            commands::refresh,
            commands::rebuild_service,
            commands::list_projects,
            commands::get_overview,
            commands::get_daily_series,
            commands::get_model_stats,
            commands::get_agent_stats,
            commands::get_group_daily,
            commands::get_project_stats,
            commands::get_hourly_activity,
            commands::get_tool_stats,
            commands::get_redundancy,
            commands::get_skill_stats,
            commands::get_reliability,
            commands::get_error_details,
            commands::get_context_health,
            commands::get_session_costs,
            commands::get_file_stats,
            commands::get_churn_totals,
            commands::get_attention_stats,
            commands::get_session_jobs,
            commands::list_sessions,
            commands::get_session_messages,
            commands::get_tray_snapshot,
            #[cfg(desktop)]
            tray::show_main_window
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app, _event| {
            // A Dock click while the main window is hidden brings it back.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                tray::show_main_logged(_app);
            }
        });
}
