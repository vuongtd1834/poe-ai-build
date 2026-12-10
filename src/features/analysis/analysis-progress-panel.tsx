import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { JobState } from "./use-analysis-job";

const STAGES = [
  "preparing",
  "league_diff",
  "shortlist",
  "build",
  "skeleton",
  "optimize",
  "explain",
];

/** Stage stepper, done/total, elapsed time and LLM turns of the running job. */
export function AnalysisProgressPanel({ job }: { job: JobState }) {
  const { t } = useTranslation();
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!job.running) return;
    const id = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(id);
  }, [job.running]);
  if (!job.running) return null;
  const elapsed = job.startedAt ? Math.max(0, Math.round((now - job.startedAt) / 1000)) : 0;
  const current = STAGES.indexOf(job.stage ?? "");
  return (
    <section className="panel" aria-label={t("progress.title")} aria-live="polite">
      <ol className="stepper">
        {STAGES.map((s, i) => (
          <li key={s} className={i < current ? "done" : i === current ? "current" : ""}>
            {t(`progress.stage.${s}`)}
          </li>
        ))}
      </ol>
      <p>
        {job.total > 0 && t("progress.count", { done: job.done, total: job.total })}{" "}
        {t("progress.elapsed", { secs: elapsed })}
        {job.llmTurns > 0 && ` · ${t("progress.llmTurns", { n: job.llmTurns })}`}
      </p>
    </section>
  );
}
