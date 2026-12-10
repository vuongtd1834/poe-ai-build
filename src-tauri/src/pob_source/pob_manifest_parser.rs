//! `manifest.xml` -> version + file list. Only `<Version number>` and `<File name part sha1
//! runtime?>` are read; `<Source url>` is ignored on purpose (hard-coded host, audit A3).
use quick_xml::events::Event;
use quick_xml::Reader;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestFile {
    pub name: String,
    pub part: String,
    pub sha1: String,
}

impl ManifestFile {
    /// Path relative to the PoB root, or None for files the worker never needs
    /// (non-Lua runtime binaries, top-level docs). `program`/`tree` live under `src/`.
    pub fn install_path(&self) -> Option<String> {
        match self.part.as_str() {
            "program" | "tree" => Some(format!("src/{}", self.name)),
            "runtime" if self.name.starts_with("lua/") => Some(format!("runtime/{}", self.name)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub version: String,
    pub files: Vec<ManifestFile>,
}

/// Version strings PoB uses: 2–4 dotted numbers.
pub fn is_valid_version(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    (2..=4).contains(&parts.len())
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 6 && p.bytes().all(|b| b.is_ascii_digit()))
}

pub fn parse_manifest(xml: &str) -> Result<Manifest, String> {
    let mut reader = Reader::from_str(xml);
    let mut version = None;
    let mut files = Vec::new();
    loop {
        match reader
            .read_event()
            .map_err(|e| format!("manifest xml: {e}"))?
        {
            Event::Empty(e) | Event::Start(e) => {
                let attr = |key: &[u8]| -> Result<Option<String>, String> {
                    for a in e.attributes() {
                        let a = a.map_err(|e| format!("manifest attr: {e}"))?;
                        if a.key.as_ref() == key {
                            return Ok(Some(
                                a.unescape_value()
                                    .map_err(|e| format!("manifest attr: {e}"))?
                                    .into_owned(),
                            ));
                        }
                    }
                    Ok(None)
                };
                match e.name().as_ref() {
                    b"Version" => version = attr(b"number")?,
                    b"File" => {
                        let (Some(name), Some(part), Some(sha1)) =
                            (attr(b"name")?, attr(b"part")?, attr(b"sha1")?)
                        else {
                            return Err("manifest <File> without name/part/sha1".into());
                        };
                        files.push(ManifestFile {
                            name,
                            part,
                            sha1: sha1.to_ascii_lowercase(),
                        });
                    }
                    _ => {}
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let version = version.ok_or("manifest has no <Version number>")?;
    if !is_valid_version(&version) {
        return Err(format!("manifest version '{version}' is malformed"));
    }
    Ok(Manifest { version, files })
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<?xml version='1.0' encoding='UTF-8'?>
<PoBVersion>
	<Version number="0.24.0" />
	<Source part="program" url="https://evil.example/{branch}/src/" />
	<File name="LICENSE.md" part="default" sha1="E81BD01E" />
	<File name="Modules/Main.lua" part="program" sha1="aa" />
	<File name="TreeData/0_1/tree.lua" part="tree" sha1="bb" />
	<File name="lua/xml.lua" part="runtime" sha1="cc" />
	<File name="lua51.dll" part="runtime" runtime="win32" sha1="dd" />
</PoBVersion>"#;

    #[test]
    fn parses_version_and_maps_install_paths() {
        let m = parse_manifest(XML).unwrap();
        assert_eq!(m.version, "0.24.0");
        let paths: Vec<_> = m
            .files
            .iter()
            .filter_map(ManifestFile::install_path)
            .collect();
        assert_eq!(
            paths,
            [
                "src/Modules/Main.lua",
                "src/TreeData/0_1/tree.lua",
                "runtime/lua/xml.lua"
            ]
        );
        assert_eq!(m.files[0].sha1, "e81bd01e");
    }

    #[test]
    fn rejects_bad_versions_and_incomplete_files() {
        for v in ["1", "0.x.1", "1.2.3.4.5", "", "0..1"] {
            assert!(!is_valid_version(v), "{v}");
        }
        assert!(is_valid_version("0.24.0") && is_valid_version("3.25"));
        assert!(parse_manifest(&XML.replace("0.24.0", "0.24.0-evil")).is_err());
        assert!(parse_manifest(
            r#"<PoBVersion><Version number="1.0"/><File name="a" part="program"/></PoBVersion>"#
        )
        .is_err());
        assert!(parse_manifest("<PoBVersion></PoBVersion>").is_err());
    }
}
