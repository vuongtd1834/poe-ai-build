import { useTranslation } from "react-i18next";
import type { AnalysisResult, ComboOutcome, Rank } from "../../ui/analysis-contract-types";
import { BuildSummaryCard } from "./build-summary-card";
import { DegradedResultBanner } from "./degraded-result-banner";

const RANKS: Rank[] = ["S", "A", "B", "C"];

/** Ranked combos in S/A/B/C columns, plus the result's provenance line. */
export function RankingBoard({
  result,
  selected,
  onSelect,
}: {
  result: AnalysisResult;
  selected: string | null;
  onSelect: (c: ComboOutcome) => void;
}) {
  const { t } = useTranslation();
  const src = result.shortlistSource;
  const unranked = result.job.combos.filter((c) => c.rank === null);
  const age = Math.max(0, Math.round((Date.now() - result.createdAtMs) / 60000));
  return (
    <section className="panel" aria-label={t("ranking.title")}>
      <h2>
        {t("ranking.title")}: {result.class} · {t(`profile.${result.profile}`)}
      </h2>
      <p className="muted">
        {src.source === "llm"
          ? t("ranking.sourceLlm", { model: src.model })
          : src.llm_failure
            ? t("ranking.sourceFallback", { reason: src.llm_failure })
            : t("ranking.sourceHeuristic")}
        {" · "}
        {t("ranking.meta", { version: result.pobVersion, mins: age })}
      </p>
      <DegradedResultBanner job={result.job} />
      <div className="ranking-columns">
        {RANKS.map((r) => {
          const items = result.job.combos.filter((c) => c.rank === r);
          return (
            <div
              key={r}
              className="ranking-column"
              role="group"
              aria-label={t("ranking.column", { rank: r })}
            >
              <h3 className={`rank rank-${r}`}>{r}</h3>
              {items.length === 0 && <p className="muted">—</p>}
              {items.map((c) => (
                <BuildSummaryCard
                  key={c.combo.combo_id}
                  outcome={c}
                  active={selected === c.combo.combo_id}
                  onClick={() => onSelect(c)}
                />
              ))}
            </div>
          );
        })}
      </div>
      {unranked.length > 0 && (
        <p className="muted">
          {t("ranking.unranked")}:{" "}
          {unranked.map((c) => `${c.combo.combo_id} (${t(`comboStatus.${c.status}`)})`).join(", ")}
        </p>
      )}
    </section>
  );
}
