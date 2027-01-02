import { useEffect, useState } from "react";
import { api, type Session } from "../api";

/** Scrape health can change without a new snapshot, so don't wait longer than this. */
export const MAX_SESSION_AGE_MS = 5 * 60_000;

export interface SessionClock {
  session: Session | null;
  nowMs: number;
}

/** Counts down on the server's clock, so a wrong device clock can't skew the times. */
export function useSession(reconnectKey: unknown): SessionClock {
  const [session, setSession] = useState<Session | null>(null);
  const [offset, setOffset] = useState(0);
  const [tick, setTick] = useState(() => Date.now());

  useEffect(() => {
    const controller = new AbortController();
    let refresh: ReturnType<typeof setTimeout> | undefined;

    const load = () => {
      api
        .session(controller.signal)
        .then((s) => {
          setSession(s);
          const receivedAt = Date.now();
          setOffset(Date.parse(s.now) - receivedAt);
          setTick(receivedAt);
          clearTimeout(refresh);
          const untilChange = Date.parse(s.refresh_at) - Date.parse(s.now) + 1_000;
          refresh = setTimeout(load, Math.min(MAX_SESSION_AGE_MS, Math.max(1_000, untilChange)));
        })
        .catch(() => {
          if (controller.signal.aborted) return;
          clearTimeout(refresh);
          refresh = setTimeout(load, 60_000);
        });
    };
    const onVisible = () => document.visibilityState === "visible" && load();

    load();
    document.addEventListener("visibilitychange", onVisible);
    const minute = setInterval(() => setTick(Date.now()), 60_000);
    return () => {
      controller.abort();
      clearTimeout(refresh);
      clearInterval(minute);
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, [reconnectKey]);

  return { session, nowMs: tick + offset };
}
