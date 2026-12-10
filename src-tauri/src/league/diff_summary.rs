//! Short text form of a `DataDiff` for the shortlist prompt and the UI (capped; names come from
//! PoB data, so the caller still wraps it as untrusted data).

use super::data_diff::{DataDiff, NameDiff};

/// Names listed per category before "+N more".
const MAX_NAMES: usize = 25;

fn list(label: &str, names: &[String], out: &mut String) {
    if names.is_empty() {
        return;
    }
    let shown: Vec<&str> = names.iter().take(MAX_NAMES).map(String::as_str).collect();
    out.push_str(&format!("{label} ({}): {}", names.len(), shown.join(", ")));
    if names.len() > MAX_NAMES {
        out.push_str(&format!(", +{} more", names.len() - MAX_NAMES));
    }
    out.push('\n');
}

fn section(title: &str, d: &NameDiff, out: &mut String) {
    if d.is_empty() {
        return;
    }
    out.push_str(&format!("## {title}\n"));
    list("added", &d.added, out);
    list("changed", &d.changed, out);
    list("removed", &d.removed, out);
}

pub fn summary_text(diff: &DataDiff) -> String {
    let mut out = String::new();
    section("Skill and support gems", &diff.gems, &mut out);
    section("Unique items", &diff.uniques, &mut out);
    section("Notable and keystone passives", &diff.passives, &mut out);
    if out.is_empty() {
        out.push_str("No data changes against the league baseline.\n");
    }
    out
}
