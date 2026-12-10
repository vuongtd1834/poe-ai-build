/**
 * Thin adapter over `@tauri-apps/api`. Components/hooks only talk to this
 * interface, so tests can inject a test double while app code uses the real
 * Tauri `invoke` / `listen`.
 */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  League,
  LoadedSettings,
  PobInstallKind,
  PobInstallProgress,
  PobStatus,
  Settings,
} from "./tauri-contract-types";
import type {
  AnalysisEvent,
  AnalysisResult,
  BackendStatus,
  StartArgs,
} from "./analysis-contract-types";

export type Unlisten = () => void;

export interface TauriBridge {
  getSettings(): Promise<LoadedSettings>;
  /** Rust merges UI edits onto the stored file and returns what was really persisted. */
  saveSettings(settings: Settings): Promise<Settings>;
  /** `force` bypasses the 24h league cache (still rate limited in Rust). */
  leaguesList(force?: boolean): Promise<League[]>;
  pobStatus(): Promise<PobStatus>;
  /** Downloads + verifies a pinned PoB commit; rejects with `busy` while a job runs. */
  pobInstall(kind: PobInstallKind): Promise<PobStatus>;
  onPobInstallProgress(cb: (p: PobInstallProgress) => void): Promise<Unlisten>;
  /** Long-running; progress arrives through `onAnalysisEvent`. Rejects `busy` / `cancelled`. */
  analysisStart(args: StartArgs): Promise<AnalysisResult>;
  analysisCancel(): Promise<void>;
  analysisListCached(): Promise<AnalysisResult[]>;
  onAnalysisEvent(cb: (e: AnalysisEvent) => void): Promise<Unlisten>;
  patchNotesGet(league: string): Promise<string | null>;
  patchNotesSave(league: string, text: string): Promise<void>;
  /** Path the Rust resolver found (never typed by the user). */
  llmFindClaude(): Promise<string | null>;
  llmConfirmClaudePath(path: string): Promise<void>;
  llmPreflight(): Promise<BackendStatus>;
}

export const realBridge: TauriBridge = {
  getSettings: () => invoke("get_settings"),
  saveSettings: (settings) => invoke("save_settings", { settings }),
  leaguesList: (force = false) => invoke("leagues_list", { force }),
  pobStatus: () => invoke("pob_status"),
  pobInstall: (kind) => invoke("pob_install", { kind }),
  onPobInstallProgress: (cb) =>
    listen<PobInstallProgress>("pob-install-progress", (e) => cb(e.payload)),
  analysisStart: (args) => invoke("analysis_start", { args }),
  analysisCancel: () => invoke("analysis_cancel"),
  analysisListCached: () => invoke("analysis_list_cached"),
  onAnalysisEvent: (cb) => listen<AnalysisEvent>("analysis-event", (e) => cb(e.payload)),
  patchNotesGet: (league) => invoke("patch_notes_get", { league }),
  patchNotesSave: (league, text) => invoke("patch_notes_save", { league, text }),
  llmFindClaude: () => invoke("llm_find_claude"),
  llmConfirmClaudePath: (path) => invoke("llm_confirm_claude_path", { path }),
  llmPreflight: () => invoke("llm_preflight"),
};
