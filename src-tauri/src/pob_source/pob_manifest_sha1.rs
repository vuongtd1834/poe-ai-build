//! PoB manifest hashing: the per-file sha1 rule of PoB's `update_manifest.py` and hex encoding.
use sha1::{Digest, Sha1};

/// sha1 as PoB's `update_manifest.py` computes it: text files (no NUL byte) are hashed with
/// every line ending normalised to CRLF, binary files as-is.
pub fn pob_manifest_sha1(data: &[u8]) -> String {
    let mut hasher = Sha1::new();
    if data.contains(&0) {
        hasher.update(data);
    } else {
        let mut i = 0;
        while i < data.len() {
            match data[i] {
                b'\r' => {
                    hasher.update(b"\r\n");
                    if data.get(i + 1) == Some(&b'\n') {
                        i += 1;
                    }
                }
                b'\n' => hasher.update(b"\r\n"),
                _ => {
                    let run = data[i..]
                        .iter()
                        .position(|&c| c == b'\r' || c == b'\n')
                        .unwrap_or(data.len() - i);
                    hasher.update(&data[i..i + run]);
                    i += run;
                    continue;
                }
            }
            i += 1;
        }
    }
    hex(&hasher.finalize())
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn manifest_sha1_normalises_text_line_endings_only() {
        let crlf = super::pob_manifest_sha1(b"a\r\nb\r\n");
        assert_eq!(super::pob_manifest_sha1(b"a\nb\n"), crlf);
        assert_eq!(super::pob_manifest_sha1(b"a\rb\r"), crlf);
        assert_eq!(super::pob_manifest_sha1(b"a\r\nb\n"), crlf);
        assert_ne!(
            super::pob_manifest_sha1(b"a\0\nb"),
            super::pob_manifest_sha1(b"a\0\r\nb")
        );
    }
}
