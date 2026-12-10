//! File-system helpers for verified PoB installs: make a tree read-only after verification
//! (nothing may patch PoB at runtime) and remove such trees again (Windows refuses to delete
//! read-only files, so flags are cleared first).
use std::path::Path;

fn walk(dir: &Path, f: &mut impl FnMut(&Path, bool) -> std::io::Result<()>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let ty = entry.file_type()?;
        if ty.is_dir() {
            walk(&path, f)?;
            f(&path, true)?;
        } else if ty.is_file() {
            f(&path, false)?;
        }
        // Symlinks are never created by the installer; leave them for remove_dir_all.
    }
    Ok(())
}

fn set_readonly(path: &Path, readonly: bool) -> std::io::Result<()> {
    let mut perms = std::fs::metadata(path)?.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = perms.mode();
        perms.set_mode(if readonly {
            mode & !0o222
        } else {
            mode | 0o200
        });
    }
    #[cfg(not(unix))]
    perms.set_readonly(readonly);
    std::fs::set_permissions(path, perms)
}

/// Files read-only; dirs too on Unix (no new files), but dirs stay writable on Windows where
/// the read-only attribute on a dir has no effect.
pub fn set_read_only_recursive(root: &Path) -> std::io::Result<()> {
    walk(root, &mut |p, is_dir| {
        if is_dir && !cfg!(unix) {
            Ok(())
        } else {
            set_readonly(p, true)
        }
    })
}

/// `remove_dir_all` that first restores write permission on the whole tree.
pub fn remove_dir_all_force(root: &Path) -> std::io::Result<()> {
    if !root.exists() {
        return Ok(());
    }
    let _ = set_readonly(root, false);
    walk(root, &mut |p, _| set_readonly(p, false))?;
    std::fs::remove_dir_all(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_only_tree_can_be_force_removed() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("v");
        std::fs::create_dir_all(root.join("src/sub")).unwrap();
        std::fs::write(root.join("src/sub/a.lua"), "x").unwrap();
        set_read_only_recursive(&root).unwrap();
        assert!(std::fs::metadata(root.join("src/sub/a.lua"))
            .unwrap()
            .permissions()
            .readonly());
        assert!(std::fs::write(root.join("src/sub/a.lua"), "y").is_err());
        remove_dir_all_force(&root).unwrap();
        assert!(!root.exists());
        remove_dir_all_force(&root).unwrap();
    }
}
