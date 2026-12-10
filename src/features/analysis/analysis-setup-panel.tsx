import { useState } from "react";
import { useTranslation } from "react-i18next";
import { CLASSES, PROFILES, type StartArgs } from "../../ui/analysis-contract-types";
import { PatchNotesEditor } from "./patch-notes-editor";

interface Props {
  league: string;
  running: boolean;
  llmReady: boolean;
  onStart: (args: StartArgs) => void;
  onCancel: () => void;
}

/** Class, profile and options for one analysis; Start is disabled while a job runs. */
export function AnalysisSetupPanel({ league, running, llmReady, onStart, onCancel }: Props) {
  const { t } = useTranslation();
  const [cls, setCls] = useState<string>(CLASSES[0]);
  const [profile, setProfile] = useState<string>(PROFILES[0]);
  const [explain, setExplain] = useState(false);

  return (
    <section className="panel" aria-label={t("analysis.title")}>
      <h2>{t("analysis.title")}</h2>
      <label>
        {t("analysis.class")}
        <select value={cls} onChange={(e) => setCls(e.target.value)} disabled={running}>
          {CLASSES.map((c) => (
            <option key={c} value={c}>
              {c}
            </option>
          ))}
        </select>
      </label>
      <label>
        {t("analysis.profile")}
        <select value={profile} onChange={(e) => setProfile(e.target.value)} disabled={running}>
          {PROFILES.map((p) => (
            <option key={p} value={p}>
              {t(`profile.${p}`)}
            </option>
          ))}
        </select>
      </label>
      <label>
        <input
          type="checkbox"
          checked={explain && llmReady}
          disabled={!llmReady || running}
          onChange={(e) => setExplain(e.target.checked)}
        />
        {t("analysis.explain")}
      </label>
      {league ? (
        <PatchNotesEditor league={league} />
      ) : (
        <p className="muted">{t("analysis.noLeague")}</p>
      )}
      <div className="row">
        <button
          type="button"
          disabled={running || !league}
          onClick={() => onStart({ class: cls, profile, explain: explain && llmReady })}
        >
          {t("analysis.start")}
        </button>
        {running && (
          <button type="button" onClick={onCancel}>
            {t("analysis.cancel")}
          </button>
        )}
      </div>
      {running && <p className="muted">{t("analysis.busyHint")}</p>}
    </section>
  );
}
