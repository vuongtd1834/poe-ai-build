//! The real pinned codeload zip installs (manifest SHA-256 + 1.5k sha1 checks, images skipped)
//! and the worker boots and calculates on the installed, read-only tree.
//! Gated on the spike's downloaded zip (`POB_ZIP` overrides); skipped when absent.

mod common;

use std::path::PathBuf;

use pob_ai::pob_source::pob_codeload_installer::install_from_zip;
use pob_ai::pob_source::pob_pinned_refs::PINNED_POB;
use pob_ai::pob_source::pob_zip_safe_extract::ExtractLimits;
use pob_ai::pob_worker::worker_process::{WorkerProcess, WorkerSpawnConfig};

fn pinned_zip() -> Option<PathBuf> {
    let p = std::env::var_os("POB_ZIP")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../spike/pob-headless-spike/pob-src/pob.zip")
        });
    p.is_file().then_some(p)
}

#[test]
fn pinned_zip_installs_and_worker_calculates_on_it() {
    let Some(zip) = pinned_zip() else {
        eprintln!("SKIP: no pinned PoB zip");
        return;
    };
    let d = tempfile::tempdir().unwrap();
    let root = install_from_zip(
        &zip,
        &PINNED_POB,
        d.path(),
        ExtractLimits::default(),
        |_| {},
    )
    .unwrap();
    assert!(!root
        .join("src/Assets")
        .read_dir()
        .map(|mut r| r.any(|e| e.unwrap().path().extension().is_some_and(|x| x == "png")))
        .unwrap_or(false));
    let cfg = WorkerSpawnConfig {
        exe: PathBuf::from(env!("CARGO_BIN_EXE_pob-ai")),
        pob_root: root.clone(),
        show_log: false,
    };
    let mut w = WorkerProcess::spawn(&cfg).expect("worker on installed tree");
    assert_eq!(w.ready.pob_version, PINNED_POB.version);
    let stats = w.new_build("Sorceress", "Stormweaver", 90).unwrap();
    assert!(stats.stat("Life") > 0.0);
    drop(w);
    pob_ai::pob_source::pob_install_fs_helpers::remove_dir_all_force(&root).unwrap();
}
