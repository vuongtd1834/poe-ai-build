//! Endgame optimizer: candidate moves + greedy loop over a `BuildSession`.

pub mod attribute_deficit_moves;
pub mod build_job_runner;
pub mod build_job_types;
pub mod build_session;
pub mod combo_runner;
pub mod combo_stages;
pub mod greedy_optimizer;
pub mod job_outcome_ranking;
pub mod move_generator;
pub mod parallel_combo_runner;
pub mod pooled_build_session;
pub mod session_replay_log;
pub mod successive_halving;
pub mod tier_assignment;
pub mod tier_derivation;
pub mod worker_fingerprint;
