import { useTranslation } from "react-i18next";
import type { StatsSummary } from "../../ui/analysis-contract-types";

/** PoB output keys shown in the detail view (labels via i18n `stat.<key>`). */
const ROWS = [
  "TotalEHP",
  "Life",
  "EnergyShield",
  "Spirit",
  "FireResist",
  "ColdResist",
  "LightningResist",
  "ChaosResist",
  "PhysicalMaximumHitTaken",
  "EffectiveMovementSpeedMod",
] as const;

const fmt = (key: string, v: number) =>
  key === "EffectiveMovementSpeedMod" ? `${Math.round(v * 100)}%` : Math.round(v).toLocaleString();

export function BuildStatsTable({ stats }: { stats: StatsSummary }) {
  const { t } = useTranslation();
  return (
    <table className="stats">
      <tbody>
        <tr>
          <th>{t("stat.dps")}</th>
          <td>
            {Math.round(stats.dps).toLocaleString()}{" "}
            <span className="muted">({stats.dps_source})</span>
          </td>
        </tr>
        {ROWS.filter((k) => stats.stats[k] !== undefined).map((k) => (
          <tr key={k}>
            <th>{t(`stat.${k}`)}</th>
            <td>{fmt(k, stats.stats[k])}</td>
          </tr>
        ))}
        {stats.warnings.length > 0 && (
          <tr>
            <th>{t("stat.warnings")}</th>
            <td className="warn">{stats.warnings.join("; ")}</td>
          </tr>
        )}
      </tbody>
    </table>
  );
}
