//! Analysis commands: start (long-running, progress as `analysis-event` events), cancel,
//! cached results, patch notes. The LLM is used only when enabled in settings and a confirmed
//! Claude path resolves.

use std::path::Path;
use std::sync::Arc;

use serde::Deserialize;
use tauri::{AppHandle, Emitter, State};

use crate::analysis::analysis_service::AnalysisService;
use crate::analysis::analysis_types::{AnalysisRequest, AnalysisResult};
use crate::build_engine::scoring_profiles::PROFILES;
use crate::llm::claude_binary_resolver::resolve;
use crate::llm::llm_backend_trait::AllowedModel;
use crate::settings::settings_store::SettingsStore;
use crate::AppError;

pub const ANALYSIS_EVENT: &str = "analysis-event";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartArgs {
    pub class: String,
    pub profile: String,
    #[serde(default)]
    pub explain: bool,
    #[serde(default)]
    pub model: Option<String>,
}

fn bad(msg: &str) -> AppError {
    AppError::Parse {
        message: msg.into(),
    }
}

#[tauri::command]
pub async fn analysis_start(
    app: AppHandle,
    service: State<'_, Arc<AnalysisService>>,
    settings: State<'_, Arc<SettingsStore>>,
    args: StartArgs,
) -> Result<AnalysisResult, AppError> {
    if !PROFILES.contains(&args.profile.as_str()) {
        return Err(bad("unknown profile"));
    }
    if args.class.is_empty() || args.class.len() > 40 {
        return Err(bad("invalid class"));
    }
    let s = settings.load().settings;
    let claude = if s.llm_enabled {
        s.claude_path
            .as_deref()
            .and_then(|p| resolve(Some(Path::new(p))))
    } else {
        None
    };
    let mut req = AnalysisRequest::new(&s.league, &args.class, &args.profile);
    req.use_llm = claude.is_some();
    req.explain = args.explain && req.use_llm;
    if let Some(m) = args.model.as_deref() {
        req.model = AllowedModel::parse(m).ok_or_else(|| bad("model not allowed"))?;
    }
    let service = Arc::clone(&service);
    tokio::task::spawn_blocking(move || {
        let emit = |e| {
            let _ = app.emit(ANALYSIS_EVENT, e);
        };
        service.run(&req, claude, &emit)
    })
    .await
    .map_err(|e| AppError::pob(format!("analysis task: {e}")))?
}

#[tauri::command]
pub fn analysis_cancel(service: State<'_, Arc<AnalysisService>>) {
    service.cancel();
}

#[tauri::command]
pub async fn analysis_list_cached(
    service: State<'_, Arc<AnalysisService>>,
) -> Result<Vec<AnalysisResult>, AppError> {
    let service = Arc::clone(&service);
    tokio::task::spawn_blocking(move || service.cache.list())
        .await
        .map_err(|e| AppError::io("list task", e))
}

#[tauri::command]
pub fn patch_notes_get(service: State<'_, Arc<AnalysisService>>, league: String) -> Option<String> {
    service.notes.load(&league)
}

#[tauri::command]
pub fn patch_notes_save(
    service: State<'_, Arc<AnalysisService>>,
    league: String,
    text: String,
) -> Result<(), AppError> {
    service
        .notes
        .save(&league, &text)
        .map_err(|e| AppError::io("patch notes", e))
}
