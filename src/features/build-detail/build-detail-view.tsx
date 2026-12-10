import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { ComboOutcome, TierName } from "../../ui/analysis-contract-types";
import { BuildStatsTable } from "./build-stats-table";
import { CopyPobCodeButton } from "./copy-pob-code-button";

const TIERS: TierName[] = ["league_start", "mid", "endgame", "mirror"];

/** One combo: tier tabs with PoB stats, gems, gear note, AI rationale and PoB codes. */
export function BuildDetailView({
  outcome,
  explanation,
  explainFailure,
}: {
  outcome: ComboOutcome;
  explanation: string | undefined;
  explainFailure?: string | null;
}) {
  const { t } = useTranslation();
  const [tier, setTier] = useState<TierName>("endgame");
  const e = outcome.endgame;
  const shown =
    tier === "endgame"
      ? e && { valid: e.valid, code: e.code, stats: e.stats }
      : outcome.tiers.find((x) => x.tier === tier);
  return (
    <section className="panel" aria-label={t("detail.title")}>
      <h2>{outcome.combo.combo_id}</h2>
      <div role="tablist" className="row">
        {TIERS.map((x) => (
          <button
            key={x}
            role="tab"
            type="button"
            aria-selected={tier === x}
            onClick={() => setTier(x)}
          >
            {t(`tier.${x}`)}
          </button>
        ))}
      </div>
      {!shown ? (
        <p className="muted">{t("detail.noTier")}</p>
      ) : (
        <>
          {!shown.valid && <p className="banner warn">{t("detail.invalid")}</p>}
          <BuildStatsTable stats={shown.stats} />
          <CopyPobCodeButton code={shown.code} />
        </>
      )}
      {e && e.gems.length > 0 && (
        <p>
          <strong>{t("detail.gems")}:</strong> {e.gems.join(" · ")}
        </p>
      )}
      <p className="muted">
        {t("detail.gearNote", { template: outcome.combo.item_template })} {t("detail.configNote")}
      </p>
      {!explanation && explainFailure && (
        <p className="muted">{t("detail.explainFailed", { reason: explainFailure })}</p>
      )}
      {explanation && (
        <div className="rationale">
          <h3>{t("detail.rationale")}</h3>
          <p className="muted">{t("detail.aiWarning")}</p>
          <p>{explanation}</p>
        </div>
      )}
    </section>
  );
}
