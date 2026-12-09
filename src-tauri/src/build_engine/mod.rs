//! Build engine: from a ComboSpec (class x ascendancy x main skill x defence) to a
//! valid skeleton build in the worker (tree + attribute choices + gems + rare templates).

pub mod attribute_solver;
pub mod combo_types;
pub mod gem_planner;
pub mod node_valuation;
pub mod rare_item_templates;
pub mod scoring_profiles;
pub mod skeleton_builder;
pub mod tree_pathing;
