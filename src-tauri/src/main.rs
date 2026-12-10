//! pob-ai entry point. The worker branch MUST stay the first statement (audit A15):
//! a worker child must not initialise app logging, plugins or windows.
// Prevents an extra console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if std::env::args().nth(1).as_deref() == Some(pob_ai::pob_worker::WORKER_FLAG) {
        std::process::exit(pob_ai::pob_worker::worker_main::run());
    }
    pob_ai::run()
}
