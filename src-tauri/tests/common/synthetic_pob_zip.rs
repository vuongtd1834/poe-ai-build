//! Tiny synthetic codeload zip + matching pin for installer tests (no network, no real PoB).

use std::io::Write;

use pob_ai::pob_source::pob_pinned_refs::PinnedRef;
use pob_ai::pob_source::pob_zip_safe_extract::hex;
use sha2::Digest as _;

pub struct SyntheticZip {
    pub bytes: Vec<u8>,
    pub pin: PinnedRef,
}

/// Files in the synthetic engine: (path under the PoB root, content).
pub const FILES: [(&str, &str); 3] = [
    ("src/Launch.lua", "-- launch"),
    ("src/Modules/Main.lua", "-- main"),
    ("runtime/lua/xml.lua", "-- xml"),
];

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn manifest_xml(version: &str, sha1_override: Option<(&str, &str)>) -> String {
    let mut xml = format!("<?xml version='1.0' encoding='UTF-8'?>\n<PoBVersion>\n\t<Version number=\"{version}\" />\n");
    for (path, content) in FILES {
        let (part, name) = match path.strip_prefix("src/") {
            Some(n) => ("program", n),
            None => ("runtime", path.strip_prefix("runtime/").unwrap()),
        };
        let mut sha =
            pob_ai::pob_source::pob_zip_safe_extract::pob_manifest_sha1(content.as_bytes());
        if let Some((p, s)) = sha1_override {
            if p == path {
                sha = s.to_string();
            }
        }
        xml.push_str(&format!(
            "\t<File name=\"{name}\" part=\"{part}\" sha1=\"{sha}\" />\n"
        ));
    }
    xml.push_str(
        "\t<File name=\"Assets/big.png\" part=\"program\" sha1=\"00\" />\n</PoBVersion>\n",
    );
    xml
}

/// Build a zip for commit `c0ffee...`; `extra` entries (name relative to the zip root, absolute
/// when starting with `!`, a symlink when starting with `@`) are appended to test hostile archives.
pub fn build(sha1_override: Option<(&str, &str)>, extra: &[(&str, &[u8])]) -> SyntheticZip {
    let commit = leak("c0ffee".repeat(7)[..40].to_string());
    let root = format!("PathOfBuilding-PoE2-{commit}");
    let manifest = manifest_xml("1.2.3", sha1_override);
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        zip.add_directory(format!("{root}/"), opts).unwrap();
        zip.start_file(format!("{root}/manifest.xml"), opts)
            .unwrap();
        zip.write_all(manifest.as_bytes()).unwrap();
        for (path, content) in FILES {
            zip.start_file(format!("{root}/{path}"), opts).unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        // Image assets are listed in the manifest but never extracted (no sha1 check either).
        zip.start_file(format!("{root}/src/Assets/big.png"), opts)
            .unwrap();
        zip.write_all(b"not really a png").unwrap();
        for (name, content) in extra {
            // `@name`: symlink entry whose target is `content`.
            if let Some(link) = name.strip_prefix('@') {
                let target = String::from_utf8_lossy(content).into_owned();
                zip.add_symlink(format!("{root}/{link}"), target, opts)
                    .unwrap();
                continue;
            }
            let full = match name.strip_prefix('!') {
                Some(abs) => abs.to_string(),
                None => format!("{root}/{name}"),
            };
            zip.start_file(full, opts).unwrap();
            zip.write_all(content).unwrap();
        }
        zip.finish().unwrap();
    }
    let manifest_sha256 = leak(hex(&sha2::Sha256::digest(manifest.as_bytes())));
    SyntheticZip {
        bytes: buf.into_inner(),
        pin: PinnedRef {
            commit,
            version: "1.2.3",
            manifest_sha256,
        },
    }
}
