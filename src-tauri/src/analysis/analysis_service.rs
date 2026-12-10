//! App-side owner of analyses: builds the immutable job environment (leased PoB version, its
//! worker pool, cached data dumps, optional league baseline dump) and runs the orchestrator in
//! the single job slot. Tauri commands are thin wrappers around this.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use super::analysis_cache::AnalysisCache;
use super::analysis_orchestrator::{run_analysis, AnalysisInputs};
use super::analysis_types::{AnalysisEvent, AnalysisRequest, AnalysisResult};
use super::job_slot::JobSlot;
use crate::league::patch_notes_store::PatchNotesStore;
use crate::llm::claude_binary_resolver::ClaudeBinary;
use crate::llm::claude_code_bridge::ClaudeCodeBridge;
use crate::llm::llm_backend_trait::LlmBackend;
use crate::optimizer::build_session::{BuildSession, EngineError};
use crate::optimizer::pooled_build_session::PooledBuildSession;
use crate::pob_data::data_dump_cache::DataDumpCache;
use crate::pob_data::data_dump_types::DataDump;
use crate::pob_source::pob_version_store::{PobLease, PobVersionStore};
use crate::pob_worker::job_env::JobEnv;
use crate::pob_worker::worker_pool::{PoolConfig, WorkerPool};
use crate::AppError;

pub struct AnalysisService {
    store: Arc<PobVersionStore>,
    dumps: DataDumpCache,
    pub cache: AnalysisCache,
    pub notes: PatchNotesStore,
    slot: JobSlot,
    cancel: Mutex<Option<Arc<AtomicBool>>>,
}

fn engine(e: EngineError) -> AppError {
    match e {
        EngineError::Cancelled => AppError::Cancelled,
        other => AppError::pob(other.to_string()),
    }
}

fn worker_exe() -> Result<PathBuf, AppError> {
    std::env::current_exe().map_err(|e| AppError::io("current exe", e))
}

/// Dump of a leased version (cached on disk per version).
fn dump_for(
    dumps: &DataDumpCache,
    lease: PobLease,
    pool_size: usize,
) -> Result<(Arc<WorkerPool>, Arc<DataDump>, String), AppError> {
    let version = lease.pin.version.to_string();
    let env = JobEnv::from_lease(lease, worker_exe()?, false);
    let pool = WorkerPool::new(env, PoolConfig::with_size(pool_size));
    let dump = dumps
        .get_or_load(&format!("pob-{version}"), || {
            let mut s = PooledBuildSession::new(Arc::clone(&pool));
            s.new_build("Witch", "", 90)?;
            s.dump()
        })
        .map_err(engine)?;
    Ok((pool, dump, version))
}

impl AnalysisService {
    pub fn new(data_dir: &Path, store: Arc<PobVersionStore>) -> Self {
        Self {
            store,
            dumps: DataDumpCache::new(Some(data_dir.join("dumps"))),
            cache: AnalysisCache::new(data_dir),
            notes: PatchNotesStore::new(data_dir),
            slot: JobSlot::default(),
            cancel: Mutex::new(None),
        }
    }

    /// Ask the running analysis (if any) to stop.
    pub fn cancel(&self) {
        if let Some(c) = self
            .cancel
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
        {
            c.store(true, Ordering::SeqCst);
        }
    }

    pub fn run(
        &self,
        req: &AnalysisRequest,
        claude: Option<ClaudeBinary>,
        events: &(dyn Fn(AnalysisEvent) + Sync),
    ) -> Result<AnalysisResult, AppError> {
        let _guard = self
            .slot
            .try_acquire(&format!("{} {}", req.class, req.profile))?;
        let cancel = Arc::new(AtomicBool::new(false));
        *self.cancel.lock().unwrap_or_else(|p| p.into_inner()) = Some(Arc::clone(&cancel));

        events(AnalysisEvent::Stage { stage: "preparing" });
        let size = PoolConfig::for_this_machine().size;
        let (pool, dump, version) = dump_for(&self.dumps, self.store.lease_current()?, size)?;
        // Baseline is optional: without it the analysis runs without a league diff.
        let baseline = match self.store.lease_baseline(&req.league) {
            Ok(lease) => match dump_for(&self.dumps, lease, 1) {
                Ok((bpool, bdump, _)) => {
                    bpool.shutdown();
                    Some(bdump)
                }
                Err(e) => {
                    log::warn!("baseline dump failed: {e}");
                    None
                }
            },
            Err(_) => None,
        };
        let bridge = claude.map(|bin| ClaudeCodeBridge { bin });
        let inputs = AnalysisInputs {
            pool: &pool,
            dump: &dump,
            baseline: baseline.as_deref(),
            pob_version: &version,
            patch_notes: self.notes.load(&req.league),
            patch_notes_hash: self.notes.hash(&req.league),
            price_snapshot: "none".into(),
            backend: bridge.as_ref().map(|b| b as &dyn LlmBackend),
            cache: &self.cache,
        };
        let result = run_analysis(&inputs, req, &cancel, events);
        pool.shutdown();
        *self.cancel.lock().unwrap_or_else(|p| p.into_inner()) = None;
        result
    }
}
