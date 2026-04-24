import type { ParseData } from "../lib/types";
import { abbr, colorForKey, colorForPct } from "../lib/colors";

export function CharacterView({ data }: { data: ParseData }) {
  const intOr = (v: unknown, fallback: number) => {
    if (typeof v === "number") return v;
    if (typeof v === "string") {
      const n = parseInt(v.replace(/[^\d-]/g, ""), 10);
      return Number.isFinite(n) ? n : fallback;
    }
    return fallback;
  };
  const parsed = data.rows.filter((r) => r.best_percent != null);
  const keyed  = data.rows.filter((r) => r.highest_key  != null);

  const bestRun = keyed.length
    ? keyed.reduce((a, b) => (intOr(a.highest_key, -1) > intOr(b.highest_key, -1) ? a : b))
    : null;
  const bestParse = parsed.length
    ? parsed.reduce((a, b) => (intOr(a.best_percent, -1) > intOr(b.best_percent, -1) ? a : b))
    : null;

  const totalRuns =
    data.total_runs ??
    (data.rows.reduce((acc, r) => acc + (r.runs ?? 0), 0) || null);

  const rowsSorted = [...data.rows].sort(
    (a, b) =>
      intOr(b.highest_key, -1) - intOr(a.highest_key, -1) ||
      intOr(b.best_percent, -1) - intOr(a.best_percent, -1),
  );

  return (
    <div className="font-ui text-[13px] px-2 py-1">
      <div className="flex items-center justify-between mt-2 mb-1">
        <div className="text-q-gold font-bold">Warcraft Logs M+ Score</div>
        {data.mplus_score && (
          <div className="text-q-purple font-mono font-bold">
            {data.mplus_score}
          </div>
        )}
      </div>
      <SummaryRow label="Best Run" segments={bestRun ? [
        { text: abbr(bestRun.name), color: colorForKey(bestRun.highest_key, null) },
        { text: `+${bestRun.highest_key}`, color: colorForKey(bestRun.highest_key, null) },
      ] : [{ text: "—", color: "#888" }]} />
      <SummaryRow label="Best Parse" segments={bestParse ? [
        { text: abbr(bestParse.name), color: colorForPct(bestParse.best_percent) },
        { text: `${bestParse.best_percent}%`, color: colorForPct(bestParse.best_percent) },
      ] : [{ text: "—", color: "#888" }]} />
      <SummaryRow label="Total Runs" segments={totalRuns ? [
        { text: String(totalRuns), color: "#fff" },
      ] : [{ text: "—", color: "#888" }]} />
      <SummaryRow label="Public Parses" segments={[
        { text: `${parsed.length}/${data.rows.length}`,
          color: parsed.length ? "#fff" : "#888" },
      ]} />

      <div className="text-q-gold font-bold mt-3 mb-1">Best Runs by Dungeon</div>
      <table className="w-full font-mono">
        <tbody>
          {rowsSorted.map((r) => (
            <tr key={r.name}>
              <td className="text-left">{abbr(r.name)}</td>
              <td className="text-right" style={{
                color: r.best_percent != null ? colorForPct(r.best_percent) : "#888",
              }}>
                {r.best_percent != null
                  ? `${r.best_percent}%${r.boss_percent != null
                      ? ` (${r.boss_percent}%)`
                      : ""}`
                  : "—"}
              </td>
              <td className="text-right pl-3" style={{
                color: r.highest_key != null ? colorForKey(r.highest_key, null) : "#888",
              }}>
                {r.highest_key != null ? `+${r.highest_key}` : "—"}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function SummaryRow({
  label, segments,
}: {
  label: string;
  segments: { text: string; color: string }[];
}) {
  return (
    <div className="flex items-center justify-between py-px">
      <span>{label}</span>
      <span className="font-mono font-bold flex gap-2">
        {segments.map((s, i) => (
          <span key={i} style={{ color: s.color }}>{s.text}</span>
        ))}
      </span>
    </div>
  );
}
