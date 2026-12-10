import { useCallback, useEffect, useReducer } from "react";
import type { AnalysisEvent, AnalysisResult, StartArgs } from "../../ui/analysis-contract-types";
import { useBridge } from "../../ui/bridge-context";
import { toUiError, type UiError } from "../../ui/ui-error";

/** Live state of the one analysis job the app runs at a time. */
export interface JobState {
  running: boolean;
  stage: string | null;
  done: number;
  total: number;
  llmTurns: number;
  startedAt: number | null;
  result: AnalysisResult | null;
  error: UiError | null;
}

type Action =
  | { type: "start"; at: number }
  | { type: "event"; event: AnalysisEvent }
  | { type: "finished"; result: AnalysisResult }
  | { type: "failed"; error: UiError }
  | { type: "show"; result: AnalysisResult };

export const initialJob: JobState = {
  running: false,
  stage: null,
  done: 0,
  total: 0,
  llmTurns: 0,
  startedAt: null,
  result: null,
  error: null,
};

export function jobReducer(s: JobState, a: Action): JobState {
  switch (a.type) {
    case "start":
      // Keep the shown result: a busy rejection or cancel must not wipe it (review M1).
      return { ...initialJob, running: true, startedAt: a.at, result: s.result };
    case "event": {
      const e = a.event;
      if (!s.running) return s;
      if (e.kind === "stage") return { ...s, stage: e.stage, done: 0, total: 0 };
      if (e.kind === "job" && e.event === "stage")
        return { ...s, stage: e.stage, done: 0, total: e.total };
      if (e.kind === "job") return { ...s, done: e.done, total: e.total };
      if (e.type === "turn") return { ...s, llmTurns: e.n };
      return s;
    }
    case "finished":
      return { ...s, running: false, result: a.result, stage: "done" };
    case "failed":
      return { ...s, running: false, error: a.error };
    case "show":
      return { ...initialJob, result: a.result };
  }
}

export function useAnalysisJob() {
  const bridge = useBridge();
  const [state, dispatch] = useReducer(jobReducer, initialJob);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let alive = true;
    void bridge
      .onAnalysisEvent((event) => dispatch({ type: "event", event }))
      .then((u) => {
        if (alive) unlisten = u;
        else u();
      });
    return () => {
      alive = false;
      unlisten?.();
    };
  }, [bridge]);

  const start = useCallback(
    async (args: StartArgs) => {
      dispatch({ type: "start", at: Date.now() });
      try {
        dispatch({ type: "finished", result: await bridge.analysisStart(args) });
      } catch (e) {
        dispatch({ type: "failed", error: toUiError(e) });
      }
    },
    [bridge],
  );

  const cancel = useCallback(() => void bridge.analysisCancel(), [bridge]);
  const show = useCallback((result: AnalysisResult) => dispatch({ type: "show", result }), []);

  return { state, start, cancel, show };
}
