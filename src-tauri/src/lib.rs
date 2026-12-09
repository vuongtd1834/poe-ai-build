//! pob-ai core: headless PathOfBuilding-PoE2 worker, build engine, optimizer.
//!
//! The same executable runs as the app and, with `--pob-worker` as first
//! argument, as a sandboxed PoB worker child process (JSON-lines RPC on stdio).

pub mod build_engine;
pub mod llm;
pub mod optimizer;
pub mod pob_data;
pub mod pob_worker;
