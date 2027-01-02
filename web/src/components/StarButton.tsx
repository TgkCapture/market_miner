import { useWatchlist } from "../hooks/useWatchlist";

export function StarButton({ symbol }: { symbol: string }) {
  const watchlist = useWatchlist();
  if (!watchlist) return null;
  const on = watchlist.watched.has(symbol);
  return (
    <button type="button" className={`star ${on ? "star-on" : ""}`} aria-pressed={on} aria-label={`Watch ${symbol}`}
      disabled={watchlist.pending.has(symbol)}
      title={on ? "Remove from watchlist" : "Add to watchlist"}
      onClick={(e) => {
        e.stopPropagation();
        watchlist.toggle(symbol);
      }}>
      <svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true">
        <path d="m12 3 2.7 5.6 6.1.9-4.4 4.3 1 6.1L12 17l-5.4 2.9 1-6.1-4.4-4.3 6.1-.9Z"
          fill={on ? "currentColor" : "none"} stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" />
      </svg>
    </button>
  );
}
