//! Headless PoB worker: sandboxed LuaJIT state running PathOfBuilding-PoE2,
//! driven over JSON-lines RPC by a parent process (`worker_process`).

pub mod build_ops;
pub mod lua_host_functions;
pub mod lua_sandbox;
pub mod process_memory_usage;
pub mod rpc_protocol;
pub mod worker_main;
pub mod worker_process;
pub mod worker_scratch_dir;

/// First CLI argument that turns the executable into a worker child.
pub const WORKER_FLAG: &str = "--pob-worker";
