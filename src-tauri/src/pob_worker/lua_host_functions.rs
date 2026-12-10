//! Host functions exposed to PoB as the `__host` table.
//!
//! These replace the SimpleGraphic runtime natives that PoB normally gets from
//! its C++ host: zlib Inflate/Deflate, a monotonic clock, logging to stderr
//! (stdout is reserved for the protocol), and a path-policy check used by the
//! sandboxed `io.open` / `MakeDir` shims.

use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::Instant;

use flate2::read::{GzDecoder, ZlibDecoder};
use flate2::write::{GzEncoder, ZlibEncoder};
use flate2::Compression;
use mlua::{Lua, LuaString, Result as LuaResult, Table, Value};

/// Hard cap on inflated output, guards against decompression bombs in pasted codes.
const MAX_INFLATE_BYTES: u64 = 8 * 1024 * 1024;

/// Directories the sandbox may read from / write to (absolute, canonical).
#[derive(Clone, Debug)]
pub struct PathPolicy {
    pub read_roots: Vec<PathBuf>,
    pub write_roots: Vec<PathBuf>,
}

impl PathPolicy {
    /// True when `path` (absolute or relative to cwd) resolves inside an allowed root.
    pub fn allows(&self, path: &str, write: bool) -> bool {
        // C `fopen` stops at NUL: "USER/..\0x" would open "USER/.." (review L1).
        if path.contains('\0') {
            return false;
        }
        let Some(resolved) = resolve_path(Path::new(path)) else {
            return false;
        };
        let roots = if write {
            &self.write_roots
        } else {
            &self.read_roots
        };
        // Write roots are always readable too.
        let extra = if write {
            &[][..]
        } else {
            &self.write_roots[..]
        };
        roots
            .iter()
            .chain(extra.iter())
            .any(|root| resolved.starts_with(root))
    }
}

/// Resolve to a canonical absolute path. Non-existent leaf files are resolved via
/// their canonical parent so creating new files works; `..` in the leaf is rejected.
fn resolve_path(path: &Path) -> Option<PathBuf> {
    if let Ok(p) = path.canonicalize() {
        return Some(p);
    }
    let file_name = path.file_name()?;
    if matches!(
        Path::new(file_name).components().next(),
        Some(Component::ParentDir)
    ) {
        return None;
    }
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => std::env::current_dir().ok()?,
    };
    Some(parent.canonicalize().ok()?.join(file_name))
}

/// Zlib or gzip (auto-detected by magic bytes). Raw deflate is not supported, matching SimpleGraphic.
pub fn inflate_bytes(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let res = if data.starts_with(&[0x1f, 0x8b]) {
        GzDecoder::new(data)
            .take(MAX_INFLATE_BYTES + 1)
            .read_to_end(&mut out)
    } else {
        ZlibDecoder::new(data)
            .take(MAX_INFLATE_BYTES + 1)
            .read_to_end(&mut out)
    };
    res.map_err(|e| format!("inflate failed: {e}"))?;
    if out.len() as u64 > MAX_INFLATE_BYTES {
        return Err("inflate failed: output exceeds size limit".into());
    }
    Ok(out)
}

/// Zlib (level 9) by default, gzip when `gzip` is true.
pub fn deflate_bytes(data: &[u8], gzip: bool) -> Result<Vec<u8>, String> {
    let level = Compression::best();
    let res = if gzip {
        let mut enc = GzEncoder::new(Vec::new(), level);
        enc.write_all(data).and_then(|_| enc.finish())
    } else {
        let mut enc = ZlibEncoder::new(Vec::new(), level);
        enc.write_all(data).and_then(|_| enc.finish())
    };
    res.map_err(|e| format!("deflate failed: {e}"))
}

/// Strings only: numbers are not silently coerced, other types are an argument error.
fn as_lua_bytes(v: &Value) -> Option<&LuaString> {
    match v {
        Value::String(s) => Some(s),
        _ => None,
    }
}

/// Register the `__host` table. Failures surface to Lua as `nil, err`, never as "".
pub fn register_host_functions(lua: &Lua, policy: PathPolicy) -> LuaResult<()> {
    let host: Table = lua.create_table()?;
    let started = Instant::now();

    host.set(
        "inflate",
        lua.create_function(|lua, data: Value| {
            let Some(data) = as_lua_bytes(&data) else {
                return Ok((None, Some("inflate failed: expected string".to_string())));
            };
            match inflate_bytes(&data.as_bytes()) {
                Ok(out) => Ok((Some(lua.create_string(out)?), None)),
                Err(e) => Ok((None, Some(e))),
            }
        })?,
    )?;
    host.set(
        "deflate",
        lua.create_function(|lua, (data, gzip): (Value, Value)| {
            let Some(data) = as_lua_bytes(&data) else {
                return Ok((None, Some("deflate failed: expected string".to_string())));
            };
            match deflate_bytes(&data.as_bytes(), gzip.as_boolean().unwrap_or(false)) {
                Ok(out) => Ok((Some(lua.create_string(out)?), None)),
                Err(e) => Ok((None, Some(e))),
            }
        })?,
    )?;
    host.set(
        "now_ms",
        lua.create_function(move |_, ()| Ok(started.elapsed().as_millis() as f64))?,
    )?;
    host.set(
        "log",
        lua.create_function(|_, msg: LuaString| {
            let mut err = std::io::stderr().lock();
            let _ = err.write_all(&msg.as_bytes());
            let _ = err.write_all(b"\n");
            Ok(())
        })?,
    )?;
    let p = policy.clone();
    host.set(
        "path_allowed",
        lua.create_function(move |_, (path, write): (String, bool)| Ok(p.allows(&path, write)))?,
    )?;
    let p = policy;
    host.set(
        "make_dir",
        lua.create_function(move |_, path: String| {
            if !p.allows(&path, true) {
                return Ok((None, Some(format!("MakeDir denied: {path}"))));
            }
            match std::fs::create_dir_all(&path) {
                Ok(()) => Ok((Some(true), None)),
                Err(e) => Ok((None, Some(format!("MakeDir failed: {e}")))),
            }
        })?,
    )?;

    lua.globals().set("__host", host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zlib_round_trip() {
        let src = b"<PathOfBuilding2>hello</PathOfBuilding2>".repeat(50);
        let packed = deflate_bytes(&src, false).unwrap();
        assert_eq!(packed[0], 0x78, "zlib header expected");
        assert_eq!(inflate_bytes(&packed).unwrap(), src);
    }

    #[test]
    fn gzip_round_trip_auto_detected() {
        let src = b"gzip payload".to_vec();
        let packed = deflate_bytes(&src, true).unwrap();
        assert_eq!(&packed[..2], &[0x1f, 0x8b]);
        assert_eq!(inflate_bytes(&packed).unwrap(), src);
    }

    #[test]
    fn garbage_is_error_not_empty() {
        assert!(inflate_bytes(b"not compressed at all").is_err());
        assert!(inflate_bytes(b"").is_err());
    }

    #[test]
    fn path_policy_blocks_escape() {
        let tmp = std::env::temp_dir().canonicalize().unwrap();
        let root = tmp.join(format!("pob-policy-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let policy = PathPolicy {
            read_roots: vec![],
            write_roots: vec![root.clone()],
        };
        assert!(policy.allows(root.join("new.xml").to_str().unwrap(), true));
        assert!(!policy.allows(root.join("../evil.txt").to_str().unwrap(), true));
        let nul = format!("{}/..\0x", root.display());
        assert!(!policy.allows(&nul, true) && !policy.allows(&nul, false));
        assert!(!policy.allows("/etc/passwd", false));
        let _ = std::fs::remove_dir_all(&root);
    }
}
