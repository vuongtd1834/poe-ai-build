//! What the model may see and submit in one session (audit A4/A14). Handlers hold it behind an
//! `Arc`; the job reads the submitted values only after the session token is revoked. The first
//! valid submit wins; later submits are refused.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

/// Hard caps (schema-level limits, also enforced in code).
pub const MAX_SHORTLIST: usize = 20;
pub const MAX_EXPLANATIONS: usize = 15;
pub const MAX_STRING: usize = 2048;
pub const MAX_TOOL_CALLS: u32 = 12;
pub const MAX_DETAIL_CALLS: u32 = 1;

#[derive(Debug, Clone, PartialEq)]
pub struct Explanation {
    pub combo_id: String,
    pub text: String,
}

#[derive(Default)]
pub struct McpJobContext {
    /// Combo ids the model may pick or explain (the enumerated candidates).
    pub allowed_ids: BTreeSet<String>,
    /// Extra detail text per combo for `get_details` (already sanitized, delimited data).
    pub details: BTreeMap<String, String>,
    pub shortlist: Mutex<Option<Vec<String>>>,
    pub explanations: Mutex<Option<Vec<Explanation>>>,
    pub tool_calls: AtomicU32,
    pub detail_calls: AtomicU32,
}

impl McpJobContext {
    pub fn new(allowed_ids: BTreeSet<String>, details: BTreeMap<String, String>) -> Self {
        Self {
            allowed_ids,
            details,
            ..Default::default()
        }
    }

    /// Count a call; `false` once the per-session cap is reached.
    pub fn take_call(&self) -> bool {
        self.tool_calls.fetch_add(1, Ordering::SeqCst) < MAX_TOOL_CALLS
    }

    pub fn take_detail_call(&self) -> bool {
        self.detail_calls.fetch_add(1, Ordering::SeqCst) < MAX_DETAIL_CALLS
    }

    pub fn submit_shortlist(&self, ids: Vec<String>) -> Result<usize, String> {
        if ids.is_empty() || ids.len() > MAX_SHORTLIST {
            return Err(format!("submit 1 to {MAX_SHORTLIST} combo ids"));
        }
        let mut seen = BTreeSet::new();
        for id in &ids {
            if !self.allowed_ids.contains(id) {
                return Err(format!("unknown combo id: {}", short(id)));
            }
            if !seen.insert(id) {
                return Err(format!("duplicate combo id: {}", short(id)));
            }
        }
        let mut slot = self.shortlist.lock().unwrap_or_else(|p| p.into_inner());
        if slot.is_some() {
            return Err("shortlist already submitted".into());
        }
        let n = ids.len();
        *slot = Some(ids);
        Ok(n)
    }

    pub fn submit_explanations(&self, items: Vec<Explanation>) -> Result<usize, String> {
        if items.is_empty() || items.len() > MAX_EXPLANATIONS {
            return Err(format!("submit 1 to {MAX_EXPLANATIONS} explanations"));
        }
        if let Some(e) = items
            .iter()
            .find(|e| !self.allowed_ids.contains(&e.combo_id))
        {
            return Err(format!("unknown combo id: {}", short(&e.combo_id)));
        }
        if items.iter().any(|e| e.text.chars().count() > MAX_STRING) {
            return Err(format!(
                "explanations are limited to {MAX_STRING} characters"
            ));
        }
        let mut slot = self.explanations.lock().unwrap_or_else(|p| p.into_inner());
        if slot.is_some() {
            return Err("explanations already submitted".into());
        }
        let n = items.len();
        *slot = Some(items);
        Ok(n)
    }

    pub fn take_shortlist(&self) -> Option<Vec<String>> {
        self.shortlist
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
    }

    pub fn take_explanations(&self) -> Option<Vec<Explanation>> {
        self.explanations
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
    }
}

/// Echo at most 80 chars of model-supplied text in errors.
fn short(s: &str) -> String {
    s.chars().take(80).collect()
}
