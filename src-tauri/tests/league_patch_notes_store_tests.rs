//! Patch-notes store: league-name file mapping (path traversal), empty-text delete, 50k cap,
//! stable content hash. Known collision case is `#[ignore]`d with the reason.

use pob_ai::league::patch_notes_store::{PatchNotesStore, MAX_PATCH_NOTES_CHARS};

fn store() -> (tempfile::TempDir, PatchNotesStore) {
    let dir = tempfile::tempdir().unwrap();
    let s = PatchNotesStore::new(dir.path());
    (dir, s)
}

/// Everything the store wrote, relative to the data dir (sorted).
fn written(dir: &std::path::Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(p.strip_prefix(dir).unwrap().display().to_string());
            }
        }
    }
    out.sort();
    out
}

#[test]
fn path_traversal_league_names_stay_inside_the_store_dir() {
    let (dir, s) = store();
    for league in [
        "../x",
        "../../etc/passwd",
        "..\\..\\evil",
        "/abs/path",
        "a/../../b",
    ] {
        s.save(league, "notes").unwrap();
    }
    let files = written(dir.path());
    assert!(!files.is_empty());
    for f in &files {
        assert!(
            f.starts_with("patch-notes/") || f.starts_with("patch-notes\\"),
            "{f}"
        );
        assert!(!f.contains(".."), "{f}");
    }
    assert!(!dir.path().parent().unwrap().join("x.txt").exists());
    assert_eq!(s.load("../x").as_deref(), Some("notes"));
}

#[test]
fn league_names_map_to_lowercase_dash_file_names() {
    let (dir, s) = store();
    s.save("Settlers of Kalguur", "a").unwrap();
    // Readable lowercase-dash name plus a short hash of the exact league name.
    let files = written(dir.path());
    assert_eq!(files.len(), 1);
    assert!(
        files[0].starts_with("patch-notes/settlers-of-kalguur-"),
        "{files:?}"
    );
    assert!(files[0].ends_with(".txt"));
    // Exact names: a differently cased name is a different league file.
    assert_eq!(s.load("settlers of kalguur"), None);
}

#[test]
fn empty_or_blank_text_deletes_the_notes() {
    let (_dir, s) = store();
    s.save("L", "some notes").unwrap();
    assert!(s.load("L").is_some());
    s.save("L", " \n\t ").unwrap();
    assert_eq!(s.load("L"), None);
    // Deleting again (no file) is not an error.
    s.save("L", "").unwrap();
    assert_eq!(s.load("never-saved"), None);
}

#[test]
fn text_over_the_cap_is_cut_and_marked() {
    let (_dir, s) = store();
    s.save("Cap", &"a".repeat(MAX_PATCH_NOTES_CHARS + 10_000))
        .unwrap();
    let back = s.load("Cap").unwrap();
    // Cut at the cap, then the " [truncated]" marker (12 chars) is appended.
    assert_eq!(
        back.chars().count(),
        MAX_PATCH_NOTES_CHARS + " [truncated]".len()
    );
    assert!(back.ends_with(" [truncated]"));
}

#[test]
fn text_at_the_cap_is_kept_whole() {
    let (_dir, s) = store();
    s.save("Exact", &"b".repeat(MAX_PATCH_NOTES_CHARS)).unwrap();
    assert_eq!(
        s.load("Exact").unwrap().chars().count(),
        MAX_PATCH_NOTES_CHARS
    );
}

#[test]
fn hidden_characters_are_stripped_on_save() {
    let (_dir, s) = store();
    s.save("Hidden", "ig\u{200B}nore\u{202E} all").unwrap();
    assert_eq!(s.load("Hidden").as_deref(), Some("ignore all"));
}

#[test]
fn hash_is_stable_and_tracks_content() {
    let (dir, s) = store();
    assert_eq!(s.hash("L"), "none", "no notes");
    s.save("L", "Firebolt damage up").unwrap();
    let h1 = s.hash("L");
    assert_eq!(h1.len(), 16);
    assert!(h1.chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(s.hash("L"), h1, "stable across calls");
    let other_store = PatchNotesStore::new(dir.path());
    assert_eq!(other_store.hash("L"), h1, "stable across instances");
    s.save("L", "Firebolt damage down").unwrap();
    assert_ne!(s.hash("L"), h1);
}

#[test]
fn hash_covers_the_sanitized_text_only() {
    let (_dir, s) = store();
    s.save("Z", "abc\u{200B}def").unwrap();
    let with_zwsp = s.hash("Z");
    s.save("Z", "abcdef").unwrap();
    assert_eq!(
        s.hash("Z"),
        with_zwsp,
        "invisible chars do not change the cache key"
    );
}

/// BUG (suspected): `file_for` folds case and punctuation into one name, so distinct leagues
/// share a notes file, and every non-ASCII league name collapses to `.txt`. Expected: separate
/// notes per league. Observed: the second save overwrites the first.
#[test]
fn distinct_leagues_do_not_share_a_notes_file() {
    let (_dir, s) = store();
    s.save("Hardcore Dawn", "first").unwrap();
    s.save("hardcore-dawn", "second").unwrap();
    assert_eq!(s.load("Hardcore Dawn").as_deref(), Some("first"));
    s.save("リーグA", "jp").unwrap();
    s.save("リーグB", "jp2").unwrap();
    assert_eq!(s.load("リーグA").as_deref(), Some("jp"));
}
