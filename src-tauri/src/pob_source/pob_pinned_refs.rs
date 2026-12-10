//! Pinned PoB-PoE2 sources (audit A3). A new PoB = an app update with a new pin: the commit,
//! its version and the SHA-256 of its `manifest.xml` are compiled in, and the download host is
//! hard-coded (the manifest's own `<Source url>` is ignored).

/// One installable PoB commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinnedRef {
    /// Full 40-char commit SHA (codeload zip key).
    pub commit: &'static str,
    /// Expected `<Version number>` of the manifest.
    pub version: &'static str,
    /// SHA-256 (hex) of the commit's `manifest.xml`; the per-file sha1 list is trusted only after it matches.
    pub manifest_sha256: &'static str,
}

impl PinnedRef {
    /// Directory name under `<data>/pob/` (12 hex chars are unique enough for a handful of pins).
    pub fn short(&self) -> &'static str {
        &self.commit[..12]
    }
}

/// Codeload zip URL prefix; the commit SHA is appended.
pub const CODELOAD_BASE_URL: &str =
    "https://codeload.github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/zip/";
/// Top-level folder inside the codeload zip (`<repo>-<commit>/`).
pub const ZIP_ROOT_PREFIX: &str = "PathOfBuilding-PoE2-";

/// The engine the app calculates with (release v0.24.0).
pub const PINNED_POB: PinnedRef = PinnedRef {
    commit: "473b801a0c64ab8d735f92077334e49134c4c8c5",
    version: "0.24.0",
    manifest_sha256: "26b90935bb28779ff61df755e928e1798aeebe5f48e57c7c7c84ee5047f6f48c",
};

/// League-diff baselines (phase 7): (league id or "*" for any league, pinned ref). Downloaded on
/// demand, so a fresh install still gets a non-empty diff.
pub const BASELINES: &[(&str, PinnedRef)] = &[(
    "*",
    PinnedRef {
        commit: "7d6f530cbdab20389ff8bc6ba97a37ac27f74e41",
        version: "0.23.1",
        manifest_sha256: "81fc7b0f38a755f05a1c01057be6ab9d4f7ef42f3bf04686498293d041843e98",
    },
)];

/// Baseline for `league`: exact league entry first, then the "*" default.
pub fn baseline_for(league: &str) -> Option<PinnedRef> {
    BASELINES
        .iter()
        .find(|(l, _)| *l == league)
        .or_else(|| BASELINES.iter().find(|(l, _)| *l == "*"))
        .map(|(_, r)| *r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_are_well_formed() {
        for r in std::iter::once(PINNED_POB).chain(BASELINES.iter().map(|(_, r)| *r)) {
            assert_eq!(r.commit.len(), 40);
            assert!(r
                .commit
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
            assert_eq!(r.manifest_sha256.len(), 64);
            assert_eq!(r.short().len(), 12);
        }
        assert_ne!(PINNED_POB.commit, baseline_for("Standard").unwrap().commit);
    }
}
