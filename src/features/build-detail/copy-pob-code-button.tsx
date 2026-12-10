import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

/** Copies a PoB build code; if the clipboard is blocked, shows it selected in a read-only box. */
export function CopyPobCodeButton({ code }: { code: string }) {
  const { t } = useTranslation();
  const [copied, setCopied] = useState(false);
  const [fallback, setFallback] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  useEffect(() => setFallback(false), [code]);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(code);
      setCopied(true);
      clearTimeout(timer.current);
      timer.current = setTimeout(() => setCopied(false), 2000);
    } catch {
      setFallback(true);
    }
  };
  return (
    <div>
      <button type="button" onClick={copy} disabled={!code}>
        {copied ? t("detail.copied") : t("detail.copyCode")}
      </button>
      {fallback && (
        <label>
          {t("detail.copyManually")}
          <textarea readOnly value={code} rows={3} onFocus={(e) => e.target.select()} autoFocus />
        </label>
      )}
    </div>
  );
}
