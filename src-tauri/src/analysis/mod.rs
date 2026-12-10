//! Analysis jobs as the app runs them (phase 7): one at a time, cached, resumable after the
//! shortlist, with an optional LLM shortlist/explanation around the deterministic PoB job.

pub mod analysis_cache;
pub mod analysis_llm_stages;
pub mod analysis_orchestrator;
pub mod analysis_service;
pub mod analysis_types;
pub mod job_slot;
pub mod llm_session_stage;
