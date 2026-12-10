//! Headless PoB worker: sandboxed LuaJIT state running PathOfBuilding-PoE2,
//! driven over JSON-lines RPC by a parent process (`worker_process`).

pub mod build_ops;
pub mod circuit_breaker;
pub mod job_env;
pub mod lua_host_functions;
pub mod lua_sandbox;
pub mod pool_sizing;
pub mod process_memory_usage;
pub mod process_tree_guard;
pub mod rpc_protocol;
pub mod worker_child_io;
pub mod worker_main;
pub mod worker_pool;
pub mod worker_pool_lease;
pub mod worker_process;
pub mod worker_process_config;
pub mod worker_process_typed_calls;
pub mod worker_rpc_line_handler;
pub mod worker_scratch_dir;

/// First CLI argument that turns the executable into a worker child.
pub const WORKER_FLAG: &str = "--pob-worker";
