//! pob-ai entry point. The worker branch MUST stay the first statement (audit A15):
//! a worker child must not initialise app logging, plugins or windows.

fn main() {
    if std::env::args().nth(1).as_deref() == Some(pob_ai::pob_worker::WORKER_FLAG) {
        std::process::exit(pob_ai::pob_worker::worker_main::run());
    }
    eprintln!("pob-ai: the desktop app arrives in phase 2; run `cargo run --example vertical_slice_cli -- --help`");
    std::process::exit(2);
}
