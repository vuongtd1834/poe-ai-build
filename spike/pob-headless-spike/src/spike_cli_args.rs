//! Spike command-line arguments and synthetic build profiles.

use std::path::PathBuf;

pub struct Args {
    pub pob: PathBuf,
    pub fixture: Option<PathBuf>,
    pub iters: usize,
    pub ci: Option<String>,
    pub user_dir: Option<PathBuf>,
    pub profile: String,
    pub gc_pause: Option<u32>,
}

/// Synthetic build profiles: (passive nodes, socket groups separated by blank lines).
pub fn synthetic_profile(name: &str) -> Result<(u32, &'static str), String> {
    match name {
        "light" => Ok((25, "Spark 20/0  1")),
        "heavy" => Ok((
            110,
            "Spark 20/20  1\nLightning Penetration 1/0  1\nControlled Destruction 1/0  1\n\
             Overcharge 1/0  1\nElemental Focus 1/0  1\nFork 1/0  1\n\n\
             Arc 20/0  1\nLightning Exposure 1/0  1\n\n\
             Herald of Thunder 20/0  1\n\nArchmage 20/0  1\n\nMana Flare 20/0  1\n\nArcane Surge 1/0  1",
        )),
        other => Err(format!("unknown --profile {other} (light|heavy)")),
    }
}

pub fn parse_args() -> Result<Args, String> {
    let mut a = Args {
        pob: "pob-src/pob".into(),
        fixture: None,
        iters: 100,
        ci: None,
        user_dir: None,
        profile: "light".into(),
        gc_pause: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut val = || it.next().ok_or(format!("missing value for {flag}"));
        match flag.as_str() {
            "--pob" => a.pob = val()?.into(),
            "--fixture" => a.fixture = Some(val()?.into()),
            "--iters" => a.iters = val()?.parse().map_err(|e| format!("--iters: {e}"))?,
            "--ci" => a.ci = Some(val()?),
            "--no-ci" => a.ci = None,
            "--user-dir" => a.user_dir = Some(val()?.into()),
            "--profile" => a.profile = val()?,
            "--gc-pause" => a.gc_pause = Some(val()?.parse().map_err(|e| format!("--gc-pause: {e}"))?),
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    if a.iters == 0 {
        return Err("--iters must be >= 1".into());
    }
    synthetic_profile(&a.profile)?; // reject unknown profiles as an argument error (exit 2)
    Ok(a)
}

#[cfg(test)]
mod tests {
    use super::synthetic_profile;

    #[test]
    fn light_and_heavy_profiles_have_expected_shape() {
        let (nodes, skills) = synthetic_profile("light").unwrap();
        assert_eq!(nodes, 25);
        assert!(!skills.contains('\n'), "light is a single socket group");

        let (nodes, skills) = synthetic_profile("heavy").unwrap();
        assert_eq!(nodes, 110);
        // Heavy has 6 socket groups separated by blank lines.
        assert_eq!(skills.split("\n\n").count(), 6);
    }

    #[test]
    fn unknown_profile_is_rejected_with_hint() {
        let err = synthetic_profile("medium").unwrap_err();
        assert!(err.contains("medium") && err.contains("light|heavy"), "{err}");
    }
}
