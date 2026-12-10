import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { BackendStatus } from "../../ui/analysis-contract-types";
import { useBridge } from "../../ui/bridge-context";

export type LlmState = "off" | "ready" | "not_installed" | "problem" | "checking";

/** Shows whether Claude can be used; offers to confirm the CLI the Rust resolver found. */
export function LlmStatusChip({
  enabled,
  confirmedPath,
  onReady,
}: {
  enabled: boolean;
  confirmedPath: string | null;
  onReady: (ready: boolean) => void;
}) {
  const { t } = useTranslation();
  const bridge = useBridge();
  const [status, setStatus] = useState<BackendStatus | null>(null);
  const [found, setFound] = useState<string | null>(null);
  const [confirmed, setConfirmed] = useState(confirmedPath);

  useEffect(() => {
    let alive = true;
    if (!enabled) return void onReady(false);
    setStatus(null);
    if (!confirmed) {
      void bridge.llmFindClaude().then((p) => alive && setFound(p));
      onReady(false);
      return;
    }
    void bridge.llmPreflight().then(
      (s) => alive && (setStatus(s), onReady(s.installed && !s.problem)),
      () => alive && onReady(false),
    );
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [bridge, enabled, confirmed]);

  if (!enabled) return <span className="chip">{t("llm.off")}</span>;
  if (!confirmed) {
    if (!found) return <span className="chip warn">{t("llm.notInstalled")}</span>;
    return (
      <span className="chip warn">
        {t("llm.confirm", { path: found })}{" "}
        <button
          type="button"
          onClick={() =>
            bridge.llmConfirmClaudePath(found).then(
              () => setConfirmed(found),
              () => setFound(null),
            )
          }
        >
          {t("llm.useThis")}
        </button>
      </span>
    );
  }
  if (!status) return <span className="chip">{t("llm.checking")}</span>;
  if (!status.installed || status.problem)
    return <span className="chip warn">{status.problem ?? t("llm.notInstalled")}</span>;
  return <span className="chip ok">{t("llm.ready", { version: status.version ?? "" })}</span>;
}
