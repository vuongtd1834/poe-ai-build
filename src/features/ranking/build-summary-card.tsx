import { useTranslation } from "react-i18next";
import type { ComboOutcome } from "../../ui/analysis-contract-types";

const fmt = (n: number) => Math.round(n).toLocaleString();

/** One ranked combo: skill, ascendancy, defence, endgame DPS and validity. */
export function BuildSummaryCard({
  outcome,
  active,
  onClick,
}: {
  outcome: ComboOutcome;
  active: boolean;
  onClick: () => void;
}) {
  const { t } = useTranslation();
  const c = outcome.combo;
  const e = outcome.endgame;
  return (
    <button type="button" className={`card${active ? " active" : ""}`} onClick={onClick}>
      <strong>{c.main_skill}</strong>
      <span>
        {c.ascendancy} · {t(`defence.${c.defence}`)}
      </span>
      {e && (
        <span>
          {t("ranking.dps", { dps: fmt(e.dps) })}
          {!e.valid && <em className="warn"> {t("ranking.invalid")}</em>}
        </span>
      )}
      {c.source === "llm" && <span className="chip">{t("ranking.aiPick")}</span>}
    </button>
  );
}
