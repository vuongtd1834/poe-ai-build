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
  const [selected, setSelected] = useState<string | null>(null);
  const { state, start, cancel, show } = useAnalysisJob();
  const result = state.result;

  useEffect(() => {
    bridge.analysisListCached().then(setCached, () => {});
  }, [bridge, result]);
  useEffect(() => setSelected(null), [result]);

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
          onSelect={(c) => setSelected(c.combo.combo_id)}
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
