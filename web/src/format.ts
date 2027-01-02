import type { Session } from "./api";

const price = new Intl.NumberFormat("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const whole = new Intl.NumberFormat("en-US", { maximumFractionDigits: 0 });
const compact = new Intl.NumberFormat("en-US", { notation: "compact", maximumFractionDigits: 2 });

export const formatPrice = (n: number) => price.format(n);

export const formatNumber = (n: number) => whole.format(n);

export const formatCompact = (n: number) => compact.format(n);

/** Malawi kwacha, compact: "MK 2.34B". */
export const formatKwacha = (n: number) => `MK ${compact.format(n)}`;

/** Signed kwacha amount: "+MK 1,200.00", "−MK 80.50". */
export function formatSignedKwacha(n: number): string {
  const sign = n > 0 ? "+" : n < 0 ? "−" : "";
  return `${sign}MK ${price.format(Math.abs(n))}`;
}

/** Signed change: "+1.50", "−0.80", "0.00". Uses a real minus sign. */
export function formatChange(n: number): string {
  if (n === 0) return price.format(0);
  return `${n > 0 ? "+" : "−"}${price.format(Math.abs(n))}`;
}

/** Signed percentage: "+0.90%", "−0.25%", "0.00%". Tiny non-zero moves read "<0.01%". */
export function formatPercent(n: number): string {
  if (n === 0) return "0.00%";
  if (Math.abs(n) < 0.005) return "<0.01%";
  return `${n > 0 ? "+" : "−"}${price.format(Math.abs(n))}%`;
}

export type Direction = "up" | "down" | "flat";

export const direction = (n: number): Direction => (n > 0 ? "up" : n < 0 ? "down" : "flat");

/** "20 Nov 2026, 15:00" in Malawi time, where the exchange is. */
export function formatAsOf(iso: string): string {
  return new Intl.DateTimeFormat("en-GB", {
    day: "numeric",
    month: "short",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    timeZone: "Africa/Blantyre",
  }).format(new Date(iso));
}

export function formatDate(isoDate: string): string {
  return new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" })
    .format(new Date(`${isoDate}T00:00:00Z`));
}

const malawiTime = new Intl.DateTimeFormat("en-GB", { hour: "2-digit", minute: "2-digit", timeZone: "Africa/Blantyre" });
const malawiDay = new Intl.DateTimeFormat("en-GB", { weekday: "short", timeZone: "Africa/Blantyre" });
const malawiDate = new Intl.DateTimeFormat("en-CA", { timeZone: "Africa/Blantyre" });

/** Today in Malawi as YYYY-MM-DD, the date the server judges a future trade date by. */
export const malawiToday = (now: Date = new Date()) => malawiDate.format(now);

export function countdown(ms: number): string {
  const minutes = Math.max(0, Math.floor(ms / 60_000));
  if (minutes < 60) return `${minutes}m`;
  return `${Math.floor(minutes / 60)}h ${String(minutes % 60).padStart(2, "0")}m`;
}

export function sessionLabel(s: Session, nowMs: number): string {
  const at = (iso: string) => malawiTime.format(new Date(iso));
  switch (s.phase) {
    case "pre_open":
      return `Pre-open · opens ${at(s.phase_ends_at)}`;
    case "open":
      return `Open · closes ${at(s.phase_ends_at)} · ${countdown(Date.parse(s.phase_ends_at) - nowMs)}`;
    case "closing":
      return `Closing · ends ${at(s.phase_ends_at)}`;
    case "post_close":
      return `Post-close · stats at ${at(s.phase_ends_at)}`;
    case "closed": {
      const next = new Date(s.next_open);
      const sameDay = malawiDate.format(next) === s.local_date;
      return `Closed · opens ${sameDay ? "" : `${malawiDay.format(next)} `}${at(s.next_open)}`;
    }
  }
}

export function closureReason(s: Session): string | null {
  switch (s.closure?.kind) {
    case "weekend":
      return "Closed for the weekend";
    case "public_holiday":
      return `Assumed closed for a Malawi public holiday: ${s.closure.name}`;
    case "configured":
      return s.closure.name ? `Closed: ${s.closure.name}` : "Closed (configured)";
    default:
      return null;
  }
}

/** "just now", "5 min ago", "3 h ago", "2 d ago". */
export function timeAgo(iso: string, now: Date = new Date()): string {
  const secs = Math.max(0, Math.round((now.getTime() - new Date(iso).getTime()) / 1000));
  if (secs < 60) return "just now";
  const mins = Math.floor(secs / 60);
  if (mins < 60) return `${mins} min ago`;
  const hours = Math.floor(mins / 60);
  if (hours < 24) return `${hours} h ago`;
  return `${Math.floor(hours / 24)} d ago`;
}
