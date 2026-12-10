/** Test double for the TauriBridge adapter (app code uses the real one). */
import { vi } from "vitest";
import type { TauriBridge } from "../tauri-bridge";
import type { PobInstallProgress, PobStatus, Settings } from "../tauri-contract-types";
import type { AnalysisEvent, AnalysisResult } from "../analysis-contract-types";
import sample from "./fixtures/analysis-result-sample.json";

/** A real result written by the Rust orchestrator test (codes truncated). */
export const sampleResult = sample as unknown as AnalysisResult;

export const defaultSettings: Settings = {
  language: "en",
  league: "Standard",
  claudePath: null,
  llmEnabled: false,
};

export const installedStatus: PobStatus = {
  pinnedCommit: "473b801a0c64ab8d735f92077334e49134c4c8c5",
  pinnedVersion: "0.24.0",
  activeVersion: "0.24.0",
  needsInstall: false,
};

export function createFakeBridge(overrides: Partial<TauriBridge> = {}) {
  let progress: (p: PobInstallProgress) => void = () => {};
  let analysis: (e: AnalysisEvent) => void = () => {};
  const bridge: TauriBridge = {
    getSettings: vi.fn(async () => ({ settings: defaultSettings, recovered: false })),
    saveSettings: vi.fn(async (s: Settings) => s),
    leaguesList: vi.fn(async () => [{ id: "Standard", text: "Standard" }]),
    pobStatus: vi.fn(async () => installedStatus),
    pobInstall: vi.fn(async () => installedStatus),
    onPobInstallProgress: vi.fn(async (cb) => ((progress = cb), () => {})),
    analysisStart: vi.fn(async () => sampleResult),
    analysisCancel: vi.fn(async () => {}),
    analysisListCached: vi.fn(async () => []),
    onAnalysisEvent: vi.fn(async (cb) => ((analysis = cb), () => {})),
    patchNotesGet: vi.fn(async () => null),
    patchNotesSave: vi.fn(async () => {}),
    llmFindClaude: vi.fn(async () => "/usr/local/bin/claude"),
    llmConfirmClaudePath: vi.fn(async () => {}),
    llmPreflight: vi.fn(async () => ({
      installed: true,
      version: "2.1.341 (Claude Code)",
      path: "/usr/local/bin/claude",
      problem: null,
    })),
    ...overrides,
  };
  return {
    bridge,
    emitProgress: (p: PobInstallProgress) => progress(p),
    emitAnalysis: (e: AnalysisEvent) => analysis(e),
  };
}
