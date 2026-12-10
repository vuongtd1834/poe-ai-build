//! User prompts for the two sessions. All app/PoB/patch-note text is passed as delimited,
//! sanitized data (audit A4); the system prompts are fixed files in `prompts/`.

use std::fmt::Write;

use super::untrusted_text::delimit;
use crate::build_engine::combo_types::ComboSpec;
use crate::optimizer::build_job_types::ComboOutcome;

pub const SHORTLIST_SYSTEM: &str = include_str!("prompts/shortlist-system.md");
pub const EXPLAIN_SYSTEM: &str = include_str!("prompts/explain-system.md");

const CANDIDATES_CHARS: usize = 12_000;
const DIFF_CHARS: usize = 6_000;
const NOTES_CHARS: usize = 12_000;
const RESULTS_CHARS: usize = 10_000;

pub fn shortlist_prompt(
    class: &str,
    profile: &str,
    candidates: &[ComboSpec],
    diff_summary: &str,
    patch_notes: Option<&str>,
) -> String {
    let mut list = String::new();
    for c in candidates {
        let _ = writeln!(
            list,
            "{} | skill: {} | tags: {} | gear: {} | pre-score {:.2}",
            c.combo_id,
            c.main_skill,
            c.damage_tags.join(","),
            c.item_template,
            c.pre_score
        );
    }
    let mut p = format!(
        "Class: {class}. Scoring profile: {profile}.\nChoose combos to analyze.\n\n{}\n\n{}\n",
        delimit("candidates", &list, CANDIDATES_CHARS),
        delimit("league-data-changes", diff_summary, DIFF_CHARS),
    );
    if let Some(notes) = patch_notes {
        p.push('\n');
        p.push_str(&delimit("patch-notes", notes, NOTES_CHARS));
        p.push('\n');
    }
    p
}

/// Ranked combos with their numbers (top `n`).
pub fn explain_prompt(profile: &str, ranked: &[&ComboOutcome]) -> String {
    let mut rows = String::new();
    for o in ranked {
        let rank = o.rank.map_or("-".to_string(), |r| format!("{r:?}"));
        let (dps, score, valid) = o
            .endgame
            .as_ref()
            .map_or((0.0, 0.0, false), |e| (e.dps, e.score, e.valid));
        let tiers: Vec<String> = o
            .tiers
            .iter()
            .map(|t| {
                format!(
                    "{:?} {:.2}{}",
                    t.tier,
                    t.score,
                    if t.valid { "" } else { " (invalid)" }
                )
            })
            .collect();
        let _ = writeln!(
            rows,
            "{} | rank {rank} | endgame dps {dps:.0} | score {score:.2}{} | tiers: {}",
            o.combo.combo_id,
            if valid { "" } else { " (invalid)" },
            tiers.join(", ")
        );
    }
    format!(
        "Scoring profile: {profile}. Explain each ranked combo.\n\n{}\n",
        delimit("results", &rows, RESULTS_CHARS)
    )
}
