//! Build score (audit A6): Σ w·ln(1 + stat), no reference normalisation; candidates are
//! accepted by ABSOLUTE score gain. Weights are constants (Σw = 1 per profile, no settings
//! override); `WEIGHTS_VERSION` is part of the engine version. Validity problems are
//! log-scale penalties, so a build missing attributes, spirit or resists always scores below
//! the same build without the gap.

use serde::{Deserialize, Serialize};

use crate::pob_worker::build_ops::Attr;
use crate::pob_worker::rpc_protocol::StatsSummary;

pub const WEIGHTS_VERSION: u32 = 4;
pub const PROFILES: [&str; 4] = ["bossing", "mapping", "balanced", "hardcore"];
const MAX_HIT_KEYS: [&str; 5] = [
    "PhysicalMaximumHitTaken",
    "FireMaximumHitTaken",
    "ColdMaximumHitTaken",
    "LightningMaximumHitTaken",
    "ChaosMaximumHitTaken",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoringProfile {
    pub name: String,
    pub w_dps: f64,
    pub w_ehp: f64,
    /// Weakest maximum hit taken over the five damage types.
    pub w_max_hit: f64,
    pub w_move_speed: f64,
    /// Area-of-effect radius (mapping clear proxy).
    pub w_aoe: f64,
    /// Weight of each log-ratio shortfall (attributes, spirit, resists, max-hit floor).
    pub w_penalty: f64,
    /// Elemental resist expected (tier minimum; 75 = cap).
    pub min_elemental_res: f64,
    /// Hardcore: weakest max hit below this costs score.
    pub max_hit_floor: f64,
}

impl ScoringProfile {
    pub fn by_name(name: &str) -> Option<Self> {
        let (w_dps, w_ehp, w_max_hit, w_move_speed, w_aoe) = match name {
            "bossing" => (0.60, 0.25, 0.15, 0.0, 0.0),
            "mapping" => (0.45, 0.20, 0.10, 0.15, 0.10),
            "balanced" => (0.45, 0.30, 0.25, 0.0, 0.0),
            "hardcore" => (0.25, 0.35, 0.40, 0.0, 0.0),
            _ => return None,
        };
        Some(Self {
            name: name.into(),
            w_dps,
            w_ehp,
            w_max_hit,
            w_move_speed,
            w_aoe,
            w_penalty: 2.0,
            min_elemental_res: 75.0,
            max_hit_floor: if name == "hardcore" { 4000.0 } else { 0.0 },
        })
    }

    /// Same profile with a tier's resist expectation.
    pub fn with_min_res(mut self, min_elemental_res: f64) -> Self {
        self.min_elemental_res = min_elemental_res;
        self
    }

    /// Sum of positive weights (1.0); tier rules compare score gaps against it (phase 5).
    pub fn total_weight(&self) -> f64 {
        self.w_dps + self.w_ehp + self.w_max_hit + self.w_move_speed + self.w_aoe
    }

    pub fn score(&self, s: &StatsSummary) -> f64 {
        let ln1 = |v: f64| (v.max(0.0) + 1.0).ln();
        self.w_dps * ln1(s.dps)
            + self.w_ehp * ln1(s.stat("TotalEHP"))
            + self.w_max_hit * ln1(max_hit(s))
            // Small stats (move speed ~1.3, AoE metres): plain ln, so a % change counts fully
            // (review M1; ln(1 + x) would damp them).
            + self.w_move_speed * ln_present(s.stat("EffectiveMovementSpeedMod"))
            // Floor 1 m: skills without a reported radius (projectiles) are neutral, not
            // punished (review P5-M5).
            + self.w_aoe * s.stat("AreaOfEffectRadiusMetres").max(1.0).ln()
            - self.w_penalty * self.shortfall(s)
    }

    /// Σ ln(need / have) over unmet requirements (0 when everything is met).
    pub fn shortfall(&self, s: &StatsSummary) -> f64 {
        let mut total = 0.0;
        for a in Attr::ALL {
            total += gap(s.stat(a.stat_key()), s.stat(a.req_key()));
        }
        let spirit = s.stat("Spirit");
        total += gap(spirit, spirit - s.stat("SpiritUnreserved").min(0.0));
        let cap = self.min_elemental_res;
        for res in ["FireResist", "ColdResist", "LightningResist"] {
            // Below the expected resist: compare damage-taken multipliers (100 - res), half weight.
            total += gap(100.0 - cap, 100.0 - s.stat(res).min(cap)) * 0.5;
        }
        total + gap(max_hit(s), self.max_hit_floor)
    }
}

/// ln of a stat that PoB may omit: absent (0) is neutral.
fn ln_present(v: f64) -> f64 {
    if v > 0.0 {
        v.max(0.1).ln()
    } else {
        0.0
    }
}

fn gap(have: f64, need: f64) -> f64 {
    if need > have {
        ((need + 1.0) / (have.max(0.0) + 1.0)).ln()
    } else {
        0.0
    }
}

/// Weakest maximum hit taken (0 when PoB did not report any).
pub fn max_hit(s: &StatsSummary) -> f64 {
    MAX_HIT_KEYS
        .iter()
        .filter_map(|k| s.stats.get(*k).copied())
        .reduce(f64::min)
        .unwrap_or(0.0)
}

/// Hard validity: PoB shows no requirement / reservation / unsupported-gem warning.
pub fn is_valid(s: &StatsSummary) -> bool {
    !s.warnings.iter().any(|w| {
        w.starts_with("Req")
            || w.starts_with("SpiritUnreserved")
            || w.starts_with("ManaUnreserved")
            || w.starts_with("SupportNotApplied")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(pairs: &[(&str, f64)], dps: f64) -> StatsSummary {
        StatsSummary {
            dps,
            dps_source: "CombinedDPS".into(),
            stats: pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
            warnings: vec![],
        }
    }

    const CAPPED: [(&str, f64); 4] = [
        ("TotalEHP", 5000.0),
        ("FireResist", 75.0),
        ("ColdResist", 75.0),
        ("LightningResist", 75.0),
    ];

    #[test]
    fn weights_sum_to_one_and_score_is_log() {
        for name in PROFILES {
            let p = ScoringProfile::by_name(name).unwrap();
            assert!((p.total_weight() - 1.0).abs() < 1e-9, "{name}");
        }
        let p = ScoringProfile::by_name("bossing").unwrap();
        let a = summary(&CAPPED, 1000.0);
        let b = summary(&CAPPED, 2000.0);
        let want = p.w_dps * (2001f64 / 1001.0).ln();
        assert!((p.score(&b) - p.score(&a) - want).abs() < 1e-9);
    }

    #[test]
    fn shortfalls_cost_score_and_scores_can_be_negative() {
        let p = ScoringProfile::by_name("bossing").unwrap();
        let b = summary(&CAPPED, 2000.0);
        let mut c = CAPPED.to_vec();
        c.extend([("Int", 50.0), ("ReqInt", 100.0)]);
        assert!(p.score(&summary(&c, 2000.0)) < p.score(&b), "unmet Int");
        let no_res = summary(&[("FireResist", -60.0)], 0.0);
        assert!(p.score(&no_res) < 0.0, "nothing + no resists is negative");
        // A league-start tier expects less resist: same build, no penalty there.
        let res60 = [
            ("FireResist", 60.0),
            ("ColdResist", 60.0),
            ("LightningResist", 60.0),
        ];
        let mid_res = summary(&res60, 1.0);
        assert!(p.shortfall(&mid_res) > 0.0);
        assert_eq!(p.clone().with_min_res(60.0).shortfall(&mid_res), 0.0);
    }

    #[test]
    fn hardcore_values_max_hit_and_has_a_floor() {
        let hc = ScoringProfile::by_name("hardcore").unwrap();
        let boss = ScoringProfile::by_name("bossing").unwrap();
        let mut low = CAPPED.to_vec();
        low.extend(MAX_HIT_KEYS.map(|k| (k, 2000.0)));
        let mut high = CAPPED.to_vec();
        high.extend(MAX_HIT_KEYS.map(|k| (k, 8000.0)));
        let (low, high) = (summary(&low, 1000.0), summary(&high, 1000.0));
        assert_eq!(max_hit(&low), 2000.0);
        assert!(hc.shortfall(&low) > 0.0 && boss.shortfall(&low) == 0.0);
        let gain = |p: &ScoringProfile| p.score(&high) - p.score(&low);
        assert!(gain(&hc) > gain(&boss));
    }

    #[test]
    fn validity_reads_pob_warnings() {
        let mut s = summary(&[], 1.0);
        assert!(is_valid(&s));
        s.warnings
            .push("ReqInt: You do not meet the Intelligence requirement of Spark".into());
        assert!(!is_valid(&s));
        let mut s = summary(&[], 1.0);
        s.warnings.push("SupportNotApplied: Pierce I".into());
        assert!(!is_valid(&s));
    }
}
