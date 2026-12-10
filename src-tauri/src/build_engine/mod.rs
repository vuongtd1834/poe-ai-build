//! Build engine: from a ComboSpec (class x ascendancy x main skill x defence) to a
//! valid skeleton build in the worker (tree + attribute choices + gems + rare templates).

pub mod attribute_solver;
pub mod budget_tiers;
pub mod class_profiles;
pub mod combo_types;
pub mod config_presets;
pub mod enumerate_combos;
pub mod gem_planner;
pub mod node_valuation;
pub mod rare_item_templates;
pub mod scoring_profiles;
pub mod skeleton_builder;
pub mod support_fallback;
pub mod tree_pathing;
pub mod unique_selector;

/// Version of everything that shapes results besides PoB itself (audit A9, A14): part of the
/// result cache key, so a tuning change invalidates cached analyses.
pub fn engine_version() -> String {
    format!(
        "tiers{}-presets{}-weights{}-templates{}-dump{}",
        budget_tiers::TIERS_VERSION,
        config_presets::CONFIG_PRESET_VERSION,
        scoring_profiles::WEIGHTS_VERSION,
        rare_item_templates::load_templates().version,
        crate::pob_data::data_dump_cache::DUMP_FORMAT,
    )
}
