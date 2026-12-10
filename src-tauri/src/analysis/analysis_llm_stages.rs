//! Shortlist and explanation stages. Both work without an LLM: the shortlist falls back to the
//! heuristic order, explanations are simply absent.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use super::analysis_types::{AnalysisEvent, AnalysisRequest, ShortlistSource, CANDIDATE_COUNT};
use super::llm_session_stage::{run_session, SessionSpec};
use crate::build_engine::combo_types::{ComboSource, ComboSpec};
use crate::build_engine::enumerate_combos::enumerate_combos;
use crate::llm::explanation_validator::clean_explanation;
use crate::llm::llm_backend_trait::{LlmBackend, SessionKind};
use crate::llm::prompt_builder::{
    explain_prompt, shortlist_prompt, EXPLAIN_SYSTEM, SHORTLIST_SYSTEM,
};
use crate::llm::untrusted_text::delimit;
use crate::mcp_server::mcp_job_context::{McpJobContext, MAX_EXPLANATIONS};
use crate::optimizer::build_job_types::ComboOutcome;
use crate::pob_data::data_dump_types::DataDump;

pub struct LlmDeps<'a> {
    pub backend: Option<&'a dyn LlmBackend>,
    pub events: &'a (dyn Fn(AnalysisEvent) + Sync),
    pub cancel: &'a Arc<AtomicBool>,
}

fn details(c: &ComboSpec) -> String {
    let text = format!(
        "{}: skill {}, ascendancy {}, defence {:?}, gear {}, keystones [{}], notables [{}]",
        c.combo_id,
        c.main_skill,
        c.ascendancy,
        c.defence,
        c.item_template,
        c.keystones.join(", "),
        c.target_notables.join(", ")
    );
    delimit("combo-details", &text, 2000)
}

/// LLM picks first (marked `Llm`), then heuristic order, up to `req.combo_count`.
pub fn choose_combos(
    dump: &DataDump,
    req: &AnalysisRequest,
    diff_summary: &str,
    patch_notes: Option<&str>,
    deps: &LlmDeps,
) -> (Vec<ComboSpec>, ShortlistSource) {
    let candidates = enumerate_combos(dump, &req.class, CANDIDATE_COUNT);
    let heuristic = |failure: Option<String>| {
        let combos = candidates.iter().take(req.combo_count).cloned().collect();
        (
            combos,
            ShortlistSource::Heuristic {
                llm_failure: failure,
            },
        )
    };
    let Some(backend) = deps.backend.filter(|_| req.use_llm) else {
        return heuristic(None);
    };
    let ids: BTreeSet<String> = candidates.iter().map(|c| c.combo_id.clone()).collect();
    let info: BTreeMap<String, String> = candidates
        .iter()
        .map(|c| (c.combo_id.clone(), details(c)))
        .collect();
    let ctx = Arc::new(McpJobContext::new(ids, info));
    let spec = SessionSpec {
        kind: SessionKind::Shortlist,
        model: req.model,
        system: SHORTLIST_SYSTEM,
        user: shortlist_prompt(
            &req.class,
            &req.profile,
            &candidates,
            diff_summary,
            patch_notes,
        ),
    };
    let status = run_session(backend, spec, ctx.clone(), deps.events, deps.cancel);
    let Some(picked) = ctx.take_shortlist() else {
        return heuristic(Some(status.err().unwrap_or_else(|| "no_submission".into())));
    };
    let mut combos: Vec<ComboSpec> = picked
        .iter()
        .filter_map(|id| candidates.iter().find(|c| &c.combo_id == id))
        .map(|c| ComboSpec {
            source: ComboSource::Llm,
            ..c.clone()
        })
        .take(req.combo_count)
        .collect();
    for c in &candidates {
        if combos.len() >= req.combo_count {
            break;
        }
        if !picked.contains(&c.combo_id) {
            combos.push(c.clone());
        }
    }
    let source = ShortlistSource::Llm {
        model: req.model.cli_name().into(),
    };
    (combos, source)
}

/// Explanations for the top ranked combos; `Err(code)` when none could be obtained.
pub fn explain(
    req: &AnalysisRequest,
    outcomes: &[ComboOutcome],
    deps: &LlmDeps,
) -> Result<BTreeMap<String, String>, String> {
    let backend = deps.backend.ok_or("not_installed")?;
    let ranked: Vec<&ComboOutcome> = outcomes
        .iter()
        .filter(|o| o.rank.is_some())
        .take(MAX_EXPLANATIONS)
        .collect();
    if ranked.is_empty() {
        return Ok(BTreeMap::new());
    }
    let ids = ranked.iter().map(|o| o.combo.combo_id.clone()).collect();
    let ctx = Arc::new(McpJobContext::new(ids, BTreeMap::new()));
    let spec = SessionSpec {
        kind: SessionKind::Explain,
        model: req.model,
        system: EXPLAIN_SYSTEM,
        user: explain_prompt(&req.profile, &ranked),
    };
    let status = run_session(backend, spec, ctx.clone(), deps.events, deps.cancel);
    let items = ctx
        .take_explanations()
        .ok_or_else(|| status.err().unwrap_or_else(|| "no_submission".into()))?;
    Ok(items
        .into_iter()
        .filter_map(|e| clean_explanation(&e.text).map(|t| (e.combo_id, t)))
        .collect())
}
