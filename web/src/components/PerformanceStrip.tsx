import type { Performance, Period } from "../api";
import { formatDate, formatPercent, direction } from "../format";

const LABELS: [Period, string][] = [
  ["1w", "1W"],
  ["1m", "1M"],
  ["3m", "3M"],
  ["ytd", "YTD"],
  ["1y", "1Y"],
  ["all", "All"],
];

export function PerformanceStrip({ performance }: { performance: Performance[] }) {
  return (
    <section className="card perf reveal" aria-label="Performance">
      {LABELS.map(([period, label]) => {
        const p = performance.find((x) => x.period === period);
        return (
          <div key={period} className="perf-cell" title={p ? `Since ${formatDate(p.from)}` : "Not enough history yet"}>
            <span className="stat-label">{label}</span>
            {p ? (
              <span className={`perf-value text-${direction(p.change_pct)}`}>{formatPercent(p.change_pct)}</span>
            ) : (
              <span className="perf-value muted">—</span>
            )}
          </div>
        );
      })}
    </section>
  );
}
