/**
 * Wire types of analysis results and events, mirroring Rust serde output exactly
 * (src-tauri/src/analysis/analysis_types.rs, optimizer/build_job_types.rs). Top-level result
 * fields are camelCase; nested engine structs keep Rust snake_case field names.
 */

export type Rank = "S" | "A" | "B" | "C";
export type TierName = "league_start" | "mid" | "endgame" | "mirror";
export type Defence = "energy_shield" | "life" | "evasion" | "hybrid";

export interface StatsSummary {
  dps: number;
  dps_source: string;
  stats: Record<string, number>;
  warnings: string[];
}

export interface ComboSpec {
  combo_id: string;
  class_name: string;
  ascendancy: string;
  main_skill: string;
  defence: Defence;
  damage_tags: string[];
  keystones: string[];
  target_notables: string[];
  item_template: string;
  source: "heuristic" | "llm";
  pre_score: number;
}

export interface EndgameBuild {
  score: number;
  valid: boolean;
  code: string;
  dps: number;
  evals: number;
  warnings: string[];
  stats: StatsSummary;
  gems: string[];
}

export interface TierBuild {
  tier: TierName;
  score: number;
  valid: boolean;
  code: string;
  stats: StatsSummary;
}

export type ComboStatus =
  | { status: "ok" }
  | { status: "invalid" }
  | { status: "pruned" }
  | { status: "failed"; error: string };

export type ComboOutcome = ComboStatus & {
  combo: ComboSpec;
  skeleton_score: number | null;
  endgame: EndgameBuild | null;
  tiers: TierBuild[];
  rank: Rank | null;
  notes: string[];
};

export type JobStatus =
  | { status: "complete" }
  | { status: "degraded"; failed_combos: number }
  | { status: "failed"; failed_combos: number };

export type JobResult = JobStatus & { combos: ComboOutcome[] };

export interface NameDiff {
  added: string[];
  removed: string[];
  changed: string[];
}

export type ShortlistSource =
  { source: "llm"; model: string } | { source: "heuristic"; llm_failure: string | null };

export interface AnalysisResult {
  key: string;
  league: string;
  class: string;
  profile: string;
  pobVersion: string;
  engineVersion: string;
  shortlistSource: ShortlistSource;
  diff: { gems: NameDiff; uniques: NameDiff; passives: NameDiff } | null;
  job: JobResult;
  explanations: Record<string, string>;
  explainFailure: string | null;
  createdAtMs: number;
}

export type AnalysisEvent =
  | { kind: "stage"; stage: string }
  | { kind: "job"; event: "stage"; stage: string; total: number }
  | { kind: "job"; event: "progress"; stage: string; done: number; total: number }
  | { kind: "llm"; type: "started" }
  | { kind: "llm"; type: "tool_called"; name: string }
  | { kind: "llm"; type: "turn"; n: number };

export interface StartArgs {
  class: string;
  profile: string;
  explain: boolean;
  model?: "sonnet" | "opus" | "haiku";
}

export interface BackendStatus {
  installed: boolean;
  version: string | null;
  path: string | null;
  problem: string | null;
}

export const CLASSES = [
  "Witch",
  "Sorceress",
  "Ranger",
  "Huntress",
  "Warrior",
  "Mercenary",
  "Monk",
  "Druid",
] as const;
export const PROFILES = ["bossing", "mapping", "balanced", "hardcore"] as const;
