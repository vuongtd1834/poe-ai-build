/** Wire types mirroring Rust serde output (camelCase); see src-tauri/src/commands/*.rs. */

export type AppError =
  | { kind: "rate_limited"; retryAfterSecs: number }
  | { kind: "network"; message: string }
  | { kind: "upstream"; status: number; message: string }
  | { kind: "io"; message: string }
  | { kind: "parse"; message: string }
  | { kind: "pob"; message: string }
  | { kind: "llm"; reason: string; message: string }
  | { kind: "cancelled" }
  | { kind: "busy"; message: string };

export type AppLanguage = "en" | "vi";

/** Settings v1: four fields only. `claudePath` is Rust-owned (set via native dialog). */
export interface Settings {
  language: AppLanguage;
  league: string;
  claudePath: string | null;
  llmEnabled: boolean;
}

export interface LoadedSettings {
  settings: Settings;
  recovered: boolean;
}

export interface League {
  id: string;
  text: string;
}

export interface PobStatus {
  pinnedCommit: string;
  pinnedVersion: string;
  activeVersion: string | null;
  needsInstall: boolean;
}

export type PobInstallKind = { kind: "current" } | { kind: "baseline"; league: string };

export type PobInstallProgress =
  | { stage: "downloading"; bytes: number; total: number | null }
  | { stage: "verifying" }
  | { stage: "extracting"; done: number; total: number }
  | { stage: "done"; commit: string; version: string };
