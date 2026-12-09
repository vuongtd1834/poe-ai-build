//! Build score (audit A6): Σ w·ln(stat), no reference normalisation; candidates are
//! accepted by ABSOLUTE score gain. Validity problems are log-scale penalties, so a
//! build missing attributes or spirit always scores below the same build without the gap.

use serde::{Deserialize, Serialize};

use crate::pob_worker::build_ops::Attr;
use crate::pob_worker::rpc_protocol::StatsSummary;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoringProfile {
    pub name: String,
    pub w_dps: f64,
    pub w_ehp: f64,
    /// Weight of each log-ratio shortfall (attributes, spirit, elemental resists below cap).
    pub w_penalty: f64,
}

impl ScoringProfile {
    pub fn by_name(name: &str) -> Option<Self> {
        let (w_dps, w_ehp) = match name {
            "bossing" => (1.0, 0.5),
            "balanced" => (0.8, 0.8),
            _ => return None,
        };
        Some(Self { name: name.into(), w_dps, w_ehp, w_penalty: 3.0 })
    }

    /// Sum of positive weights; tier rules compare score gaps against it (phase 5).
    pub fn total_weight(&self) -> f64 {
        self.w_dps + self.w_ehp
    }

    pub fn score(&self, s: &StatsSummary) -> f64 {
        let ln1 = |v: f64| (v.max(0.0) + 1.0).ln();
        self.w_dps * ln1(s.dps) + self.w_ehp * ln1(s.stat("TotalEHP")) - self.w_penalty * shortfall(s)
    }
}

/// Σ ln(need / have) over unmet requirements (0 when everything is met).
pub fn shortfall(s: &StatsSummary) -> f64 {
    let gap = |have: f64, need: f64| if need > have { ((need + 1.0) / (have.max(0.0) + 1.0)).ln() } else { 0.0 };
    let mut total = 0.0;
    for a in Attr::ALL {
        total += gap(s.stat(a.stat_key()), s.stat(a.req_key()));
    }
    let spirit = s.stat("Spirit");
    total += gap(spirit, spirit - s.stat("SpiritUnreserved").min(0.0));
    for res in ["FireResist", "ColdResist", "LightningResist"] {
        // Resist below the 75% cap: compare damage-taken multipliers (100 - res), half weight.
        total += gap(100.0 - 75.0, 100.0 - s.stat(res).min(75.0)) * 0.5;
    }
    total
}

/// Hard validity: PoB shows no requirement / reservation warning.
pub fn is_valid(s: &StatsSummary) -> bool {
    !s.warnings.iter().any(|w| w.starts_with("Req") || w.starts_with("SpiritUnreserved") || w.starts_with("ManaUnreserved"))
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

    #[test]
    fn score_is_log_and_penalises_shortfalls() {
        let p = ScoringProfile::by_name("bossing").unwrap();
        let capped = [("TotalEHP", 5000.0), ("FireResist", 75.0), ("ColdResist", 75.0), ("LightningResist", 75.0)];
        let a = summary(&capped, 1000.0);
        let b = summary(&capped, 2000.0);
        assert!((p.score(&b) - p.score(&a) - (2001f64 / 1001.0).ln()).abs() < 1e-9, "doubling dps adds ~ln 2");
        let mut c = capped.to_vec();
        c.extend([("Int", 50.0), ("ReqInt", 100.0)]);
        assert!(p.score(&summary(&c, 2000.0)) < p.score(&b), "unmet Int must cost score");
        assert!(shortfall(&summary(&[("FireResist", 0.0), ("ColdResist", 75.0), ("LightningResist", 75.0)], 1.0)) > 0.0);
    }

    #[test]
    fn validity_reads_pob_warnings() {
        let mut s = summary(&[], 1.0);
        assert!(is_valid(&s));
        s.warnings.push("ReqInt: You do not meet the Intelligence requirement of Spark".into());
        assert!(!is_valid(&s));
    }
}
