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

export type Side = "buy" | "sell";

export interface Trade {
  id: number;
  symbol: string;
  side: Side;
  trade_date: string;
  quantity: number;
  price: number;
  fees: number;
  note: string | null;
  created_at: string;
}

export interface NewTrade {
  symbol: string;
  side: Side;
  trade_date: string;
  quantity: number;
  price: number;
  fees: number;
  note: string | null;
}

export interface Holding {
  symbol: string;
  quantity: number;
  avg_cost: number;
  cost: number;
  price: number | null;
  price_as_of: string | null;
  market_value: number | null;
  unrealised: number | null;
  unrealised_pct: number | null;
  day_change: number | null;
  weight_pct: number | null;
  realised: number;
}

export interface PortfolioTotals {
  cost: number;
  market_value: number;
  unrealised: number;
  unrealised_pct: number | null;
  realised: number;
  day_change: number;
  day_change_pct: number | null;
  fees: number;
}

export interface Portfolio {
  as_of: string | null;
  holdings: Holding[];
  closed: { symbol: string; realised: number }[];
  totals: PortfolioTotals;
}

export interface WatchItem {
  symbol: string;
  added_at: string;
  quote: Quote | null;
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

const TOKEN_KEY = "market-miner:write-token";

export const writeToken = {
  get: () => localStorage.getItem(TOKEN_KEY),
  set: (token: string) => localStorage.setItem(TOKEN_KEY, token),
};

async function sendJson<T>(method: string, path: string, body?: unknown, signal?: AbortSignal): Promise<T> {
  const headers: Record<string, string> = { Accept: "application/json" };
  if (body !== undefined) headers["Content-Type"] = "application/json";
  const token = writeToken.get();
  if (token) headers.Authorization = `Bearer ${token}`;
  const res = await fetch(path, { method, headers, signal, body: body === undefined ? undefined : JSON.stringify(body) });
  if (!res.ok) {
    const err = await res.json().catch(() => null);
    throw new ApiError(res.status, err?.error ?? res.statusText);
  }
  return (res.status === 204 ? undefined : await res.json()) as T;
}

let asking: Promise<string | null> | null = null;
let declinedForReads = false;

/** Calls that fail together share one prompt, so opening the portfolio never stacks them. */
function askForToken(): Promise<string | null> {
  asking ??= Promise.resolve()
    .then(() => {
      const token = window.prompt("This server needs its PORTFOLIO_TOKEN for your watchlist and portfolio.")?.trim() || null;
      if (token) writeToken.set(token);
      declinedForReads = token === null;
      return token;
    })
    .finally(() => {
      asking = null;
    });
  return asking;
}

/**
 * A server with PORTFOLIO_TOKEN set answers 401 until the browser has it, so ask and retry.
 * Background reads stop asking once the prompt is dismissed; a change the user makes asks again.
 */
async function withToken<T>(request: () => Promise<T>, userAction: boolean): Promise<T> {
  const sent = writeToken.get();
  try {
    return await request();
  } catch (e) {
    if (!(e instanceof ApiError) || e.status !== 401) throw e;
    if (writeToken.get() !== sent) return request();
    if (!userAction && declinedForReads) throw e;
    if (!(await askForToken())) throw e;
    return request();
  }
}

const write = <T>(method: string, path: string, body?: unknown) =>
  withToken(() => sendJson<T>(method, path, body), true);
const readPrivate = <T>(path: string, signal?: AbortSignal) =>
  withToken(() => sendJson<T>("GET", path, undefined, signal), false);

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
  watchlist: (signal?: AbortSignal) => readPrivate<WatchItem[]>("/api/watchlist", signal),
  watch: (symbol: string) => write<void>("PUT", `/api/watchlist/${encodeURIComponent(symbol)}`),
  unwatch: (symbol: string) => write<void>("DELETE", `/api/watchlist/${encodeURIComponent(symbol)}`),
  portfolio: (signal?: AbortSignal) => readPrivate<Portfolio>("/api/portfolio", signal),
  trades: (signal?: AbortSignal) => readPrivate<Trade[]>("/api/portfolio/trades", signal),
  addTrade: (trade: NewTrade) => write<Trade>("POST", "/api/portfolio/trades", trade),
  deleteTrade: (id: number) => write<void>("DELETE", `/api/portfolio/trades/${id}`),
  streamUrl: "/api/stream",
};
