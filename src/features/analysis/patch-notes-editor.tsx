import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useBridge } from "../../ui/bridge-context";

const MAX_CHARS = 50_000;

/** Optional patch notes per league (prompt context only; stored sanitized by Rust). */
export function PatchNotesEditor({ league }: { league: string }) {
  const { t } = useTranslation();
  const bridge = useBridge();
  const [text, setText] = useState("");
  const [saved, setSaved] = useState(true);

  useEffect(() => {
    let alive = true;
    bridge.patchNotesGet(league).then(
      (v) => alive && (setText(v ?? ""), setSaved(true)),
      () => {},
    );
    return () => {
      alive = false;
    };
  }, [bridge, league]);

  const save = () =>
    bridge.patchNotesSave(league, text).then(
      () => setSaved(true),
      () => {},
    );

  return (
    <label className="patch-notes">
      {t("analysis.patchNotes")}
      <textarea
        rows={4}
        maxLength={MAX_CHARS}
        value={text}
        onChange={(e) => (setText(e.target.value), setSaved(false))}
        onBlur={() => !saved && void save()}
        placeholder={t("analysis.patchNotesHint")}
      />
    </label>
  );
}
