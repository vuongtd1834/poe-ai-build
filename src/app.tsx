import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { AnalysisProgressPanel } from "./features/analysis/analysis-progress-panel";
import { AnalysisSetupPanel } from "./features/analysis/analysis-setup-panel";
import { CachedResultsList } from "./features/analysis/cached-results-list";
import { useAnalysisJob } from "./features/analysis/use-analysis-job";
import { BuildDetailView } from "./features/build-detail/build-detail-view";
import { RankingBoard } from "./features/ranking/ranking-board";
import { LlmStatusChip } from "./features/status/llm-status-chip";
import type { AnalysisResult } from "./ui/analysis-contract-types";
import { useBridge } from "./ui/bridge-context";
import { ErrorBanner } from "./ui/error-banner";
import { PobEnginePanel } from "./ui/pob-engine-panel";
import { SettingsPanel } from "./ui/settings-panel";
import type { Settings } from "./ui/tauri-contract-types";
import "./ui/app.css";

/** Single window: settings + engine, analysis setup/progress, ranking board, build detail. */
export function App() {
  const { t } = useTranslation();
  const bridge = useBridge();
  const [settings, setSettings] = useState<Settings | null>(null);
  const [llmReady, setLlmReady] = useState(false);
  const [cached, setCached] = useState<AnalysisResult[]>([]);
  // Selection is tied to the result it was made on, so a new result clears it without an
  // effect (an effect could run after a fast click and wipe the fresh selection).
  const [selection, setSelection] = useState<{ result: AnalysisResult; id: string } | null>(null);
  const { state, start, cancel, show } = useAnalysisJob();
  const result = state.result;
  const selected = result && selection?.result === result ? selection.id : null;

  useEffect(() => {
    bridge.analysisListCached().then(setCached, () => {});
  }, [bridge, result]);

  const outcome = result?.job.combos.find((c) => c.combo.combo_id === selected);
  return (
    <main className="app">
      <header className="row">
        <h1>{t("app.title")}</h1>
        {settings && (
          <LlmStatusChip
            key={`${settings.llmEnabled}-${settings.claudePath}`}
            enabled={settings.llmEnabled}
            confirmedPath={settings.claudePath}
            onReady={setLlmReady}
          />
        )}
      </header>
      <SettingsPanel onSettings={setSettings} />
      <PobEnginePanel jobRunning={state.running} />
      <AnalysisSetupPanel
        league={settings?.league ?? ""}
        running={state.running}
        llmReady={llmReady}
        onStart={start}
        onCancel={cancel}
      />
      <AnalysisProgressPanel job={state} />
      {state.error && state.error.kind !== "cancelled" && <ErrorBanner error={state.error} />}
      {state.error?.kind === "cancelled" && <p className="banner">{t("analysis.cancelled")}</p>}
      {!state.running && <CachedResultsList results={cached} onShow={show} />}
      {result && (
        <RankingBoard
          result={result}
          selected={selected}
          onSelect={(c) => setSelection({ result, id: c.combo.combo_id })}
        />
      )}
      {result && outcome && (
        <BuildDetailView
          outcome={outcome}
          explanation={result.explanations[outcome.combo.combo_id]}
          explainFailure={result.explainFailure}
        />
      )}
    </main>
  );
}
