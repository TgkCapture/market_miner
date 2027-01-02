import { createContext, useCallback, useContext, useEffect, useState } from "react";
import { api } from "../api";

export interface Watchlist {
  watched: Set<string>;
  toggle: (symbol: string) => void;
  error: string | null;
}

export const WatchlistContext = createContext<Watchlist | null>(null);

export const useWatchlist = () => useContext(WatchlistContext);

/** Updates at once and rolls back if the server refuses, so the star never feels slow. */
export function useWatchlistState(): Watchlist {
  const [watched, setWatched] = useState<Set<string>>(() => new Set());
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
      const adding = !watched.has(symbol);
      const set = (on: boolean) =>
        setWatched((current) => {
          const next = new Set(current);
          if (on) next.add(symbol);
          else next.delete(symbol);
          return next;
        });
      set(adding);
      setError(null);
      (adding ? api.watch(symbol) : api.unwatch(symbol)).catch((e: unknown) => {
        set(!adding);
        setError(e instanceof Error ? e.message : String(e));
      });
    },
    [watched],
  );

  return { watched, toggle, error };
}
