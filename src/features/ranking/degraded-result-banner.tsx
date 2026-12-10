import { useTranslation } from "react-i18next";
import type { JobResult } from "../../ui/analysis-contract-types";

/** Lists failed combos when the job finished degraded (or failed). */
export function DegradedResultBanner({ job }: { job: JobResult }) {
  const { t } = useTranslation();
  if (job.status === "complete") return null;
  const failed = job.combos.filter((c) => c.status === "failed");
  return (
    <div className="banner warn" role="alert">
      <p>
        {t(job.status === "failed" ? "ranking.failedJob" : "ranking.degraded", {
          n: job.failed_combos,
        })}
      </p>
      <ul>
        {failed.map((c) => (
          <li key={c.combo.combo_id}>
            {c.combo.combo_id}: {c.status === "failed" ? c.error : ""}
          </li>
        ))}
      </ul>
    </div>
  );
}
