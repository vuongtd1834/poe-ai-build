//! pob-ai core: headless PathOfBuilding-PoE2 worker, build engine, optimizer, and the Tauri app.
//!
//! The same executable runs as the app and, with `--pob-worker` as first
//! argument, as a sandboxed PoB worker child process (JSON-lines RPC on stdio).

pub mod analysis;
mod app_error;
pub mod app_paths;
pub mod build_engine;
mod commands;
pub mod fs_atomic;
pub mod http_client;
pub mod league;
pub mod llm;
pub mod log_redaction;
mod logging_setup;
pub mod mcp_server;
pub mod optimizer;
pub mod pob_data;
pub mod pob_source;
pub mod pob_worker;
pub mod price;
pub mod rate_limit;
pub mod settings;
pub mod trade;

pub use app_error::AppError;

/// Desktop app entry (never reached in worker mode: `main` branches first).
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            // Order: data dir -> settings -> logging -> leagues client -> PoB version store.
            use tauri::Manager;
            let data_dir = app_paths::app_data_dir(app.handle())?;
            let store = std::sync::Arc::new(settings::settings_store::SettingsStore::new(
                data_dir.clone(),
            ));
            store.load();
            logging_setup::init(&data_dir, cfg!(debug_assertions));
            app.manage(store);
            app.manage(commands::league_commands::build_trade_state(&data_dir)?);
            let pob = std::sync::Arc::new(pob_source::pob_version_store::PobVersionStore::new(
                &data_dir,
            ));
            log::info!("pob status at startup: {:?}", pob.status());
            llm::claude_code_bridge::set_session_root(data_dir.join("llm-sessions"));
            app.manage(std::sync::Arc::new(
                analysis::analysis_service::AnalysisService::new(&data_dir, pob.clone()),
            ));
            app.manage(pob);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::settings_commands::get_settings,
            commands::settings_commands::save_settings,
            commands::league_commands::leagues_list,
            commands::pob_source_commands::pob_status,
            commands::pob_source_commands::pob_install,
            commands::analysis_commands::analysis_start,
            commands::analysis_commands::analysis_cancel,
            commands::analysis_commands::analysis_list_cached,
            commands::analysis_commands::patch_notes_get,
            commands::analysis_commands::patch_notes_save,
            commands::llm_commands::llm_find_claude,
            commands::llm_commands::llm_confirm_claude_path,
            commands::llm_commands::llm_preflight,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
