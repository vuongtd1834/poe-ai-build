//! Pinned PoB install end to end against a wiremock codeload host (phase 2 step 10):
//! happy path, manifest/sha1 tampering, zip-slip, size caps, Busy, prune, self-heal.

mod common;

use std::sync::Arc;

use common::synthetic_pob_zip::{build, SyntheticZip, FILES};
use pob_ai::pob_source::pob_install_service::{install_pin, ProgressFn};
use pob_ai::pob_source::pob_pinned_refs::PinnedRef;
use pob_ai::pob_source::pob_version_store::PobVersionStore;
use pob_ai::pob_source::pob_zip_safe_extract::ExtractLimits;
use pob_ai::AppError;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn serve(z: &SyntheticZip) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(format!("/zip/{}", z.pin.commit)))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(z.bytes.clone()))
        .mount(&server)
        .await;
    server
}

fn no_progress() -> ProgressFn {
    Arc::new(|_| {})
}

async fn install(
    store: &PobVersionStore,
    server: &MockServer,
    pin: PinnedRef,
    limits: ExtractLimits,
) -> Result<std::path::PathBuf, AppError> {
    let http = reqwest::Client::new();
    install_pin(
        store,
        &http,
        &format!("{}/zip/", server.uri()),
        pin,
        None,
        limits,
        no_progress(),
    )
    .await
}

fn store_for(dir: &std::path::Path, pin: PinnedRef) -> PobVersionStore {
    PobVersionStore::with_refs(dir, pin, vec![pin])
}

/// Only version dirs / state remain: no staging dir, no downloaded zip.
fn leftovers(store: &PobVersionStore) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(store.versions_dir())
        .map(|r| {
            r.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

#[tokio::test]
async fn verified_install_is_read_only_leasable_and_skips_images() {
    let z = build(None, &[]);
    let server = serve(&z).await;
    let d = tempfile::tempdir().unwrap();
    let store = store_for(d.path(), z.pin);
    assert!(store.status().needs_install);
    let root = install(&store, &server, z.pin, ExtractLimits::default())
        .await
        .unwrap();
    for (p, content) in FILES {
        assert_eq!(std::fs::read_to_string(root.join(p)).unwrap(), content);
        assert!(
            std::fs::metadata(root.join(p))
                .unwrap()
                .permissions()
                .readonly(),
            "{p} read-only"
        );
    }
    assert!(
        !root.join("src/Assets/big.png").exists(),
        "images are never extracted"
    );
    let st = store.status();
    assert!(!st.needs_install);
    assert_eq!(st.active_version.as_deref(), Some("1.2.3"));
    assert_eq!(store.lease_current().unwrap().root, root);
    assert_eq!(
        leftovers(&store),
        vec![z.pin.short().to_string(), "state.json".into()]
    );
}

#[tokio::test]
async fn tampered_manifest_or_file_aborts_and_activates_nothing() {
    let d = tempfile::tempdir().unwrap();
    // Pin expects a different manifest hash.
    let z = build(None, &[]);
    let server = serve(&z).await;
    let bad_pin = PinnedRef {
        manifest_sha256: "0".repeat(64).leak(),
        ..z.pin
    };
    let store = store_for(d.path(), bad_pin);
    let e = install(&store, &server, bad_pin, ExtractLimits::default())
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("SHA-256"), "{e}");
    assert!(
        store.status().needs_install && leftovers(&store).is_empty(),
        "{:?}",
        leftovers(&store)
    );

    // Manifest sha1 for one file does not match the zip content.
    let z = build(
        Some((
            "src/Modules/Main.lua",
            "0000000000000000000000000000000000000000",
        )),
        &[],
    );
    let server = serve(&z).await;
    let store = store_for(d.path(), z.pin);
    let e = install(&store, &server, z.pin, ExtractLimits::default())
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("sha1 mismatch"), "{e}");
    assert!(
        store.status().needs_install && leftovers(&store).is_empty(),
        "{:?}",
        leftovers(&store)
    );
}

#[tokio::test]
async fn hostile_entries_and_size_caps_are_rejected() {
    let d = tempfile::tempdir().unwrap();
    for (extra, want) in [
        (("src/../../evil.lua", &b"x"[..]), "dot segment"),
        (("!/abs/evil.lua", &b"x"[..]), "unsafe zip entry"),
        (("!Other-root/x.lua", &b"x"[..]), "outside"),
        (("@src/link.lua", &b"/etc/passwd"[..]), "symlink"),
    ] {
        let z = build(None, &[extra]);
        let server = serve(&z).await;
        let store = store_for(d.path(), z.pin);
        let e = install(&store, &server, z.pin, ExtractLimits::default())
            .await
            .unwrap_err()
            .to_string();
        assert!(e.contains(want), "{extra:?}: {e}");
        assert!(leftovers(&store).is_empty());
    }
    let z = build(None, &[]);
    let server = serve(&z).await;
    let store = store_for(d.path(), z.pin);
    let tiny = ExtractLimits {
        max_entry_bytes: 4,
        ..ExtractLimits::default()
    };
    let e = install(&store, &server, z.pin, tiny)
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("cap") || e.contains("exceeds"), "{e}");
    // Total cap: every file fits the entry cap, the sum does not.
    let small_total = ExtractLimits {
        max_total_bytes: 12,
        ..ExtractLimits::default()
    };
    let e = install(&store, &server, z.pin, small_total)
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("extracted size exceeds"), "{e}");
    assert!(leftovers(&store).is_empty());
    let few = ExtractLimits {
        max_entries: 2,
        ..ExtractLimits::default()
    };
    let e = install(&store, &server, z.pin, few)
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("entries"), "{e}");
}

#[tokio::test]
async fn busy_while_leased_or_installing_and_prune_spares_leased_dirs() {
    let z = build(None, &[]);
    let server = serve(&z).await;
    let d = tempfile::tempdir().unwrap();
    let store = store_for(d.path(), z.pin);
    install(&store, &server, z.pin, ExtractLimits::default())
        .await
        .unwrap();

    // A job cannot lease while an install runs (review H1) ...
    {
        let _slot = store.begin_install().unwrap();
        assert!(matches!(store.lease_current(), Err(AppError::Busy { .. })));
    }
    // ... and an install cannot start while a job holds a lease.
    let lease = store.lease_current().unwrap();
    assert!(matches!(
        install(&store, &server, z.pin, ExtractLimits::default()).await,
        Err(AppError::Busy { .. })
    ));
    // Unreferenced, unleased stray dir: pruned by the next install (the leased case is covered
    // by pob_version_store_cleanup's unit test).
    let stray = store.versions_dir().join("abcdefabcdef");
    std::fs::create_dir_all(&stray).unwrap();
    drop(lease);
    {
        let _slot = store.begin_install().unwrap();
        assert!(matches!(store.begin_install(), Err(AppError::Busy { .. })));
    }
    // Re-installing an intact engine records it without a download, and still prunes.
    let downloads_before = server.received_requests().await.unwrap().len();
    install(&store, &server, z.pin, ExtractLimits::default())
        .await
        .unwrap();
    assert!(!stray.exists(), "unreferenced, unleased dir pruned");
    assert_eq!(
        server.received_requests().await.unwrap().len(),
        downloads_before
    );
}

#[tokio::test]
async fn startup_sweeps_temp_leftovers_of_dead_runs_only() {
    let z = build(None, &[]);
    let server = serve(&z).await;
    let d = tempfile::tempdir().unwrap();
    let store = store_for(d.path(), z.pin);
    install(&store, &server, z.pin, ExtractLimits::default())
        .await
        .unwrap();
    let root = store.versions_dir().to_path_buf();
    std::fs::create_dir_all(root.join(".staging-c0ffeec0ffee-999999999")).unwrap();
    std::fs::write(
        root.join(".download-c0ffeec0ffee-999999999.zip"),
        b"partial",
    )
    .unwrap();
    std::fs::create_dir_all(root.join("abcdefabcdef")).unwrap(); // unreferenced version dir
    let fresh = store_for(d.path(), z.pin); // app restart
    let mut names: Vec<String> = std::fs::read_dir(&root)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        ["abcdefabcdef", "c0ffeec0ffee", "state.json"],
        "temps swept, version dirs kept"
    );
    assert!(!fresh.status().needs_install);
}

#[tokio::test]
async fn self_heal_reports_reinstall_when_install_is_corrupt() {
    let z = build(None, &[]);
    let server = serve(&z).await;
    let d = tempfile::tempdir().unwrap();
    let store = store_for(d.path(), z.pin);
    let root = install(&store, &server, z.pin, ExtractLimits::default())
        .await
        .unwrap();
    pob_ai::pob_source::pob_install_fs_helpers::remove_dir_all_force(&root.join("src")).unwrap();
    let fresh = store_for(d.path(), z.pin); // app restart
    let st = fresh.status();
    assert!(st.needs_install && st.active_version.is_none(), "{st:?}");
    assert!(fresh.lease_current().is_err());
    install(&fresh, &server, z.pin, ExtractLimits::default())
        .await
        .unwrap();
    assert!(!fresh.status().needs_install);
}
