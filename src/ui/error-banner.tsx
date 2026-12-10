import { useTranslation } from "react-i18next";
import { errorKey, type UiError } from "./ui-error";

/** Friendly localized message; technical detail (English) shown muted. Cancelled is silent. */
export function ErrorBanner({ error, onRetry }: { error: UiError; onRetry?: () => void }) {
  const { t } = useTranslation();
  if (error.kind === "cancelled") return null;
  const params =
    error.kind === "rate_limited"
      ? { secs: error.retryAfterSecs }
      : error.kind === "upstream"
        ? { status: error.status }
        : {};
  const text = t(errorKey(error), { ...params, defaultValue: t("error.unknown") });
  const detail = "message" in error ? error.message : "";
  const retry = ["network", "unknown", "pob", "upstream"].includes(error.kind);
  return (
    <div className="banner banner-error" role="alert">
      <span>{text}</span>
      {detail && <small className="muted"> {detail}</small>}
      {retry && onRetry && (
        <button type="button" onClick={onRetry}>
          {t("error.retry")}
        </button>
      )}
    </div>
  );
}
