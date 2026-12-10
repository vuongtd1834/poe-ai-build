import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { initI18n } from "../i18n/i18n-init";
import { useBridge } from "./bridge-context";
import { ErrorBanner } from "./error-banner";
import type { League, Settings } from "./tauri-contract-types";
import { toUiError, type UiError } from "./ui-error";

/** Language, league and the LLM toggle (settings v1). Saves on change. */
export function SettingsPanel({ onSettings }: { onSettings?: (s: Settings) => void } = {}) {
  const { t } = useTranslation();
  const bridge = useBridge();
  const [settings, setSettings] = useState<Settings | null>(null);
  const [recovered, setRecovered] = useState(false);
  const [leagues, setLeagues] = useState<League[]>([]);
  const [error, setError] = useState<UiError | null>(null);

  const loadLeagues = (force: boolean) =>
    bridge.leaguesList(force).then(setLeagues, (e) => setError(toUiError(e)));

  useEffect(() => {
    bridge.getSettings().then(
      (l) => {
        setSettings(l.settings);
        onSettings?.(l.settings);
        setRecovered(l.recovered);
        initI18n(l.settings.language);
      },
      (e) => setError(toUiError(e)),
    );
    void loadLeagues(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [bridge]);

  const save = async (edit: Partial<Settings>) => {
    if (!settings) return;
    try {
      const saved = await bridge.saveSettings({ ...settings, ...edit });
      setSettings(saved);
      onSettings?.(saved);
      initI18n(saved.language);
    } catch (e) {
      setError(toUiError(e));
    }
  };

  if (!settings) return error ? <ErrorBanner error={error} /> : null;
  return (
    <section className="panel" aria-label={t("settings.title")}>
      <h2>{t("settings.title")}</h2>
      {recovered && <p className="banner">{t("settings.recovered")}</p>}
      <label>
        {t("settings.language")}
        <select
          value={settings.language}
          onChange={(e) => save({ language: e.target.value as Settings["language"] })}
        >
          <option value="en">English</option>
          <option value="vi">Tiếng Việt</option>
        </select>
      </label>
      <label>
        {t("settings.league")}
        <select value={settings.league} onChange={(e) => save({ league: e.target.value })}>
          <option value="">{t("settings.chooseLeague")}</option>
          {leagues.map((l) => (
            <option key={l.id} value={l.id}>
              {l.text}
            </option>
          ))}
        </select>
        <button type="button" onClick={() => loadLeagues(true)}>
          {t("settings.reloadLeagues")}
        </button>
      </label>
      <label>
        <input
          type="checkbox"
          checked={settings.llmEnabled}
          onChange={(e) => save({ llmEnabled: e.target.checked })}
        />
        {t("settings.llmEnabled")}
      </label>
      {error && <ErrorBanner error={error} />}
    </section>
  );
}
