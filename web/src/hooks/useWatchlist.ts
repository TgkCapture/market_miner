import { createContext, useCallback, useContext, useEffect, useState } from "react";
import { api } from "../api";

export interface Watchlist {
  watched: Set<string>;
  pending: Set<string>;
  toggle: (symbol: string) => void;
  error: string | null;
}

export const WatchlistContext = createContext<Watchlist | null>(null);

export const useWatchlist = () => useContext(WatchlistContext);

const withOrWithout = (set: Set<string>, symbol: string, on: boolean) => {
  const next = new Set(set);
  if (on) next.add(symbol);
  else next.delete(symbol);
  return next;
};

/**
 * Updates at once and rolls back if the server refuses, so the star never feels slow. A symbol
 * takes no new toggle until its request settles: a PUT and DELETE in flight together could land
 * in either order and leave the server out of step with the star.
 */
export function useWatchlistState(): Watchlist {
  const [watched, setWatched] = useState<Set<string>>(() => new Set());
  const [pending, setPending] = useState<Set<string>>(() => new Set());
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    api
      .watchlist(controller.signal)
      .then((items) => setWatched(new Set(items.map((i) => i.symbol))))
      .catch(() => {});
    return () => controller.abort();
  }, []);

  const toggle = useCallback(
    (symbol: string) => {
      if (pending.has(symbol)) return;
      const adding = !watched.has(symbol);
      setWatched((w) => withOrWithout(w, symbol, adding));
      setPending((p) => withOrWithout(p, symbol, true));
      setError(null);
      (adding ? api.watch(symbol) : api.unwatch(symbol))
        .catch((e: unknown) => {
          setWatched((w) => withOrWithout(w, symbol, !adding));
          setError(e instanceof Error ? e.message : String(e));
        })
        .finally(() => setPending((p) => withOrWithout(p, symbol, false)));
    },
    [watched, pending],
  );

  return { watched, pending, toggle, error };
}
