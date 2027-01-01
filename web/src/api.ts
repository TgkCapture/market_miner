// Types mirror the JSON returned by the Rust API (src/api).

export type MarketStatus = "open" | "closed" | "unknown";

export interface Quote {
  symbol: string;
  isin: string | null;
  open: number;
  close: number;
  change: number;
  change_pct: number;
  volume: number;
  turnover: number;
}

export interface MarketSummary {
  as_of: string;
  status: MarketStatus;
  quotes: Quote[];
  total_turnover: number;
  total_volume: number;
  advancers: number;
  decliners: number;
  unchanged: number;
  untraded: number;
}

export interface Security {
  symbol: string;
  isin: string | null;
  first_seen: string | null;
  last_seen: string | null;
  data_points: number;
}

export interface SecurityDetail extends Security {
  quote: Quote | null;
}

export interface HistoryPoint {
  as_of: string;
  open: number;
  close: number;
  change: number;
  change_pct: number;
  volume: number;
  turnover: number;
}

export interface History {
  symbol: string;
  points: HistoryPoint[];
}

export type Period = "1w" | "1m" | "3m" | "ytd" | "1y" | "all";

export interface Performance {
  period: Period;
  from: string;
  from_close: number;
  change: number;
  change_pct: number;
}

export interface PricePoint {
  date: string;
  close: number;
}

export interface SecurityStats {
  symbol: string;
  date: string;
  close: number;
  first_session: string;
  sessions_recorded: number;
  high_52w: PricePoint;
  low_52w: PricePoint;
  all_time_high: PricePoint;
  all_time_low: PricePoint;
  performance: Performance[];
  recent_sessions: number;
  sessions_traded: number;
  avg_volume: number;
  avg_turnover: number;
  last_traded: string | null;
}

export interface Rankings {
  period: Period;
  rankings: (Performance & { symbol: string })[];
  insufficient_history: string[];
  stale: string[];
}

export type Phase = "pre_open" | "open" | "closing" | "post_close" | "closed";

export type Closure =
  | { kind: "weekend" }
  | { kind: "public_holiday"; name: string }
  | { kind: "configured"; name: string | null };

export interface PhaseWindow {
  phase: Phase;
  starts_at: string;
  ends_at: string;
}

export interface Session {
  now: string;
  local_time: string;
  phase: Phase;
  local_date: string;
  trading_day: boolean;
  closure: Closure | null;
  phase_ends_at: string;
  next_open: string;
  refresh_at: string;
  schedule: { date: string; phases: PhaseWindow[] };
  exchange: { reported: MarketStatus | null; disagrees: boolean };
  data: { as_of: string | null; expected_session: string; behind: boolean; scrape_failing: boolean };
}

export class ApiError extends Error {
  constructor(
    public status: number,
    message: string,
  ) {
    super(message);
  }
}

async function getJson<T>(path: string, signal?: AbortSignal): Promise<T> {
  const res = await fetch(path, { signal, headers: { Accept: "application/json" } });
  if (!res.ok) {
    const body = await res.json().catch(() => null);
    throw new ApiError(res.status, body?.error ?? res.statusText);
  }
  return res.json() as Promise<T>;
}

export const api = {
  latest: (signal?: AbortSignal) => getJson<MarketSummary>("/api/market/latest", signal),
  security: (symbol: string, signal?: AbortSignal) =>
    getJson<SecurityDetail>(`/api/securities/${encodeURIComponent(symbol)}`, signal),
  history: (symbol: string, from?: Date, signal?: AbortSignal) => {
    const params = new URLSearchParams({ limit: "5000" });
    if (from) params.set("from", from.toISOString());
    return getJson<History>(`/api/securities/${encodeURIComponent(symbol)}/history?${params}`, signal);
  },
  stats: (symbol: string, signal?: AbortSignal) =>
    getJson<SecurityStats>(`/api/securities/${encodeURIComponent(symbol)}/stats`, signal),
  performance: (period: Period, signal?: AbortSignal) =>
    getJson<Rankings>(`/api/market/performance?period=${period}`, signal),
  session: (signal?: AbortSignal) => getJson<Session>("/api/market/session", signal),
  streamUrl: "/api/stream",
};
