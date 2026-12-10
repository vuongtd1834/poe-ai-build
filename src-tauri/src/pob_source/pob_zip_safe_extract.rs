//! Safe extraction of allow-listed files from the codeload zip (audit A3, A15).
//! Every entry name is validated (single expected root folder, no `..`, absolute, backslash,
//! NUL or symlink) even when it is not extracted: a hostile zip aborts the whole install.
//! Extracted files are hashed while written and must match the manifest sha1.
pub use super::pob_manifest_sha1::{hex, pob_manifest_sha1};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;

/// Zip-bomb guards.
#[derive(Debug, Clone, Copy)]
pub struct ExtractLimits {
    pub max_total_bytes: u64,
    pub max_entry_bytes: u64,
    pub max_entries: usize,
}

impl Default for ExtractLimits {
    fn default() -> Self {
        Self {
            max_total_bytes: 1 << 30,
            max_entry_bytes: 64 << 20,
            max_entries: 50_000,
        }
    }
}

/// Unix `S_IFLNK` in the high 16 bits of the external attributes.
const S_IFMT: u32 = 0o170000;
const S_IFLNK: u32 = 0o120000;

/// Path below the zip root (`<root>/<rel>`), or an error for any unsafe name.
pub fn relative_entry_name<'a>(name: &'a str, root: &str) -> Result<&'a str, String> {
    if name.contains('\\') || name.contains('\0') || name.starts_with('/') || name.contains(':') {
        return Err(format!("unsafe zip entry name '{}'", name.escape_debug()));
    }
    let rel = name
        .strip_prefix(root)
        .and_then(|r| r.strip_prefix('/'))
        .ok_or_else(|| format!("zip entry outside '{root}/': '{}'", name.escape_debug()))?;
    if rel.split('/').any(|c| c == ".." || c == ".") {
        return Err(format!(
            "zip entry with dot segment: '{}'",
            name.escape_debug()
        ));
    }
    Ok(rel)
}

/// Extract every `wanted` path (rel path -> expected sha1 hex) into `dest`. Returns bytes written.
/// Fails if any wanted file is missing, oversized or has the wrong sha1.
pub fn extract_verified(
    zip_path: &Path,
    root: &str,
    wanted: &HashMap<String, String>,
    dest: &Path,
    limits: ExtractLimits,
    mut on_file: impl FnMut(usize, usize),
) -> Result<u64, String> {
    let file = std::fs::File::open(zip_path).map_err(|e| format!("open zip: {e}"))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file))
        .map_err(|e| format!("read zip: {e}"))?;
    if zip.len() > limits.max_entries {
        return Err(format!(
            "zip has {} entries (cap {})",
            zip.len(),
            limits.max_entries
        ));
    }
    let mut total = 0u64;
    let mut done = 0usize;
    let mut seen = std::collections::HashSet::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| format!("zip entry {i}: {e}"))?;
        let name = entry.name().to_string();
        if name == format!("{root}/") {
            continue;
        }
        let rel = relative_entry_name(&name, root)?;
        if entry.unix_mode().is_some_and(|m| m & S_IFMT == S_IFLNK) {
            return Err(format!("symlink in zip: '{name}'"));
        }
        let Some(expected_sha1) = wanted.get(rel) else {
            continue;
        };
        if entry.is_dir() {
            return Err(format!("expected a file, zip has a dir: '{rel}'"));
        }
        if entry.size() > limits.max_entry_bytes {
            return Err(format!(
                "'{rel}' is {} bytes (cap {})",
                entry.size(),
                limits.max_entry_bytes
            ));
        }
        let out_path = dest.join(rel);
        if let Some(dir) = out_path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("mkdir for '{rel}': {e}"))?;
        }
        // Declared sizes can lie: cap the bytes actually read.
        let mut data = Vec::with_capacity(entry.size().min(limits.max_entry_bytes) as usize);
        (&mut entry)
            .take(limits.max_entry_bytes + 1)
            .read_to_end(&mut data)
            .map_err(|e| format!("extract '{rel}': {e}"))?;
        if data.len() as u64 > limits.max_entry_bytes {
            return Err(format!("'{rel}' exceeds {} bytes", limits.max_entry_bytes));
        }
        total += data.len() as u64;
        if total > limits.max_total_bytes {
            return Err(format!(
                "extracted size exceeds {} bytes",
                limits.max_total_bytes
            ));
        }
        let sha1 = pob_manifest_sha1(&data);
        if &sha1 != expected_sha1 {
            return Err(format!(
                "sha1 mismatch for '{rel}': {sha1} != manifest {expected_sha1}"
            ));
        }
        std::fs::File::create(&out_path)
            .and_then(|mut f| f.write_all(&data))
            .map_err(|e| format!("write '{rel}': {e}"))?;
        seen.insert(rel.to_string());
        done += 1;
        on_file(done, wanted.len());
    }
    if let Some(missing) = wanted.keys().find(|k| !seen.contains(*k)) {
        return Err(format!(
            "zip lacks manifest file '{missing}' ({} of {} found)",
            seen.len(),
            wanted.len()
        ));
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::relative_entry_name;

    #[test]
    fn entry_names_are_validated() {
        let root = "PathOfBuilding-PoE2-abc";
        assert_eq!(
            relative_entry_name("PathOfBuilding-PoE2-abc/src/Main.lua", root),
            Ok("src/Main.lua")
        );
        for bad in [
            "PathOfBuilding-PoE2-abc/../evil.lua",
            "PathOfBuilding-PoE2-abc/src/./x.lua",
            "/etc/passwd",
            "PathOfBuilding-PoE2-abc\\src\\x.lua",
            "C:/Windows/x",
            "Other-root/src/x.lua",
            "PathOfBuilding-PoE2-abcdef/src/x.lua",
            "PathOfBuilding-PoE2-abc/src/x\0.lua",
        ] {
            assert!(relative_entry_name(bad, root).is_err(), "{bad}");
        }
    }
}
