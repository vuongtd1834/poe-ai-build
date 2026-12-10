//! Lenient serde types for poe.ninja PoE2 `economy/exchange/current/overview` (verified live).
//! Shape: `{core:{rates:{cur:perPrimary},primary}, lines:[{id,primaryValue,volumePrimaryValue}], items:[{id,name}]}`.
use super::price_entry::PriceEntry;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Overview {
    pub core: Core,
    pub lines: Vec<Line>,
    pub items: Vec<Item>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Core {
    /// Units of each currency equal to 1 primary (e.g. exalted: 488.4 per divine).
    pub rates: HashMap<String, f64>,
    pub primary: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Line {
    pub id: String,
    pub primary_value: f64,
    pub volume_primary_value: Option<f64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Item {
    pub id: String,
    pub name: String,
}

impl Core {
    /// Convert a value expressed in the primary currency into `currency` units.
    fn value_in(&self, currency: &str, primary_value: f64) -> Option<f64> {
        if self.primary == currency {
            Some(primary_value)
        } else {
            self.rates.get(currency).map(|r| r * primary_value)
        }
    }
}

impl Overview {
    /// Join lines with item names and derive exalted/divine values. Lines lacking a name
    /// or a conversion rate are skipped.
    pub fn into_entries(self, fetched_at_ms: u64) -> Vec<PriceEntry> {
        let names: HashMap<&str, &str> = self
            .items
            .iter()
            .map(|i| (i.id.as_str(), i.name.as_str()))
            .collect();
        self.lines
            .iter()
            .filter_map(|l| {
                let name = names.get(l.id.as_str()).filter(|n| !n.is_empty())?;
                Some(PriceEntry {
                    name: (*name).to_string(),
                    exalted: self.core.value_in("exalted", l.primary_value)?,
                    divine: self.core.value_in("divine", l.primary_value)?,
                    listing_count: None,
                    updated_at: fetched_at_ms,
                    stale: false,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../tests/fixtures/ninja/currency-overview.json");

    #[test]
    fn parses_fixture_and_converts() {
        let ov: Overview = serde_json::from_str(FIXTURE).unwrap();
        let entries = ov.into_entries(42);
        let ex = entries.iter().find(|e| e.name == "Exalted Orb").unwrap();
        assert!((ex.divine - 0.002047).abs() < 1e-9);
        assert!((ex.exalted - 0.002047 * 488.4).abs() < 1e-6);
        assert_eq!(ex.updated_at, 42);
    }

    #[test]
    fn lenient_on_missing_fields() {
        let ov: Overview = serde_json::from_str("{}").unwrap();
        assert!(ov.into_entries(0).is_empty());
    }

    #[test]
    fn skips_lines_without_rate() {
        let ov: Overview = serde_json::from_str(
            r#"{"core":{"primary":"divine","rates":{}},"lines":[{"id":"a","primaryValue":2}],"items":[{"id":"a","name":"A"}]}"#,
        )
        .unwrap();
        assert!(ov.into_entries(0).is_empty());
    }
}
