//! Disk cleanup for `<data>/pob/`: unreferenced version dirs and temp entries (staging dirs,
//! partial downloads). Temp names carry the owning process id so a running install's own files
//! are spared while leftovers of crashed or killed runs are swept (review M1).
use super::pob_install_fs_helpers::remove_dir_all_force;
use std::path::Path;

pub fn staging_dir_name(short: &str) -> String {
    format!(".staging-{short}-{}", std::process::id())
}

pub fn download_file_name(short: &str) -> String {
    format!(".download-{short}-{}.zip", std::process::id())
}

fn is_own_temp(name: &str) -> bool {
    let pid = std::process::id();
    name.ends_with(&format!("-{pid}")) || name.ends_with(&format!("-{pid}.zip"))
}

/// What may be removed from the versions dir.
pub struct CleanupRules<'a> {
    /// Version dirs (12-hex names) to keep; `None` = leave every version dir alone.
    pub keep_versions: Option<&'a [String]>,
    /// Version dirs a job is using right now.
    pub leased: &'a [String],
    /// An install of this process is running: spare its own temp entries.
    pub install_running: bool,
}

pub fn clean_versions_dir(root: &Path, rules: &CleanupRules<'_>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let is_version = name.len() == 12 && name.bytes().all(|b| b.is_ascii_hexdigit());
        let is_temp = name.starts_with(".staging-") || name.starts_with(".download-");
        let remove = if is_version {
            rules
                .keep_versions
                .is_some_and(|keep| !keep.contains(&name))
                && !rules.leased.contains(&name)
        } else {
            is_temp && !(rules.install_running && is_own_temp(&name))
        };
        if !remove {
            continue;
        }
        let path = entry.path();
        let result = if path.is_dir() {
            remove_dir_all_force(&path)
        } else {
            std::fs::remove_file(&path)
        };
        if let Err(e) = result {
            log::warn!("pob cleanup {name}: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spares_kept_leased_and_own_running_temps() {
        let d = tempfile::tempdir().unwrap();
        let own = staging_dir_name("aaaaaaaaaaaa");
        for name in [
            "aaaaaaaaaaaa",
            "bbbbbbbbbbbb",
            "cccccccccccc",
            own.as_str(),
            ".staging-x-1",
            "notes",
        ] {
            std::fs::create_dir_all(d.path().join(name)).unwrap();
        }
        let keep = vec!["aaaaaaaaaaaa".to_string()];
        let leased = vec!["bbbbbbbbbbbb".to_string()];
        clean_versions_dir(
            d.path(),
            &CleanupRules {
                keep_versions: Some(&keep),
                leased: &leased,
                install_running: true,
            },
        );
        let mut left: Vec<String> = std::fs::read_dir(d.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        let mut want = vec![
            own.clone(),
            "aaaaaaaaaaaa".into(),
            "bbbbbbbbbbbb".into(),
            "notes".into(),
        ];
        want.sort();
        assert_eq!(left, want);
        // Once the install is over its own staging dir is stale too.
        clean_versions_dir(
            d.path(),
            &CleanupRules {
                keep_versions: Some(&keep),
                leased: &[],
                install_running: false,
            },
        );
        assert!(!d.path().join(&own).exists() && !d.path().join("bbbbbbbbbbbb").exists());
    }
}
