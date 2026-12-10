import { useEffect, useState } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { useBridge } from "./bridge-context";
import type { PobInstallProgress, PobStatus } from "./tauri-contract-types";
import { ErrorBanner } from "./error-banner";
import { toUiError, type UiError } from "./ui-error";

function progressText(p: PobInstallProgress, t: TFunction): string {
  switch (p.stage) {
    case "downloading":
      return t("pob.downloading", { mb: Math.round(p.bytes / 1_048_576) });
    case "verifying":
      return t("pob.verifying");
    case "extracting":
      return t("pob.extracting", { done: p.done, total: p.total });
    case "done":
      return t("pob.installed", { version: p.version });
  }
}

/** PoB engine status + one-click install of the pinned commit. */
/** `jobRunning`: an analysis holds the engine, so install waits (audit A7). */
export function PobEnginePanel({
  onReady,
  jobRunning = false,
}: {
  onReady?: (s: PobStatus) => void;
  jobRunning?: boolean;
}) {
  const { t } = useTranslation();
  const bridge = useBridge();
  const [status, setStatus] = useState<PobStatus | null>(null);
  const [progress, setProgress] = useState<PobInstallProgress | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<UiError | null>(null);

  useEffect(() => {
    // Unmount can happen before the listener promise resolves: unlisten as soon as it does.
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void bridge.onPobInstallProgress(setProgress).then((u) => {
      if (disposed) u();
      else unlisten = u;
    });
    bridge.pobStatus().then(
      (s) => !disposed && setStatus(s),
      (e) => !disposed && setError(toUiError(e)),
    );
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [bridge]);

  useEffect(() => {
    if (status && !status.needsInstall) onReady?.(status);
  }, [status, onReady]);

  const install = async () => {
    setBusy(true);
    setError(null);
    try {
      setStatus(await bridge.pobInstall({ kind: "current" }));
    } catch (e) {
      setError(toUiError(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="panel" aria-label={t("pob.title")}>
      <h2>{t("pob.title")}</h2>
      {status && (
        <p>
          {status.needsInstall
            ? t("pob.needsInstall", { version: status.pinnedVersion })
            : t("pob.ready", { version: status.activeVersion })}
        </p>
      )}
      {status?.needsInstall && (
        <button type="button" onClick={install} disabled={busy || jobRunning}>
          {busy ? t("pob.installing") : t("pob.install")}
        </button>
      )}
      {busy && progress && <p className="muted">{progressText(progress, t)}</p>}
      {error && <ErrorBanner error={error} onRetry={install} />}
    </section>
  );
}
