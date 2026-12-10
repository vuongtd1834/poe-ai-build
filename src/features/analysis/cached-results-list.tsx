import { useTranslation } from "react-i18next";
import type { AnalysisResult } from "../../ui/analysis-contract-types";

/** Earlier complete analyses (cache), newest first; click to show without re-running. */
export function CachedResultsList({
  results,
  onShow,
}: {
  results: AnalysisResult[];
  onShow: (r: AnalysisResult) => void;
}) {
  const { t } = useTranslation();
  if (results.length === 0) return null;
  return (
    <section className="panel" aria-label={t("cached.title")}>
      <h2>{t("cached.title")}</h2>
      <ul className="plain">
        {results.slice(0, 20).map((r) => (
          <li key={r.key}>
            <button type="button" onClick={() => onShow(r)}>
              {r.class} · {t(`profile.${r.profile}`)} · {r.league} ·{" "}
              {new Date(r.createdAtMs).toLocaleString()}
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}
