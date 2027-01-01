import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import type { SecurityStats } from "../api";
import { Stock } from "./Stock";

const detail = {
  symbol: "ALFA",
  isin: "MWALFA000001",
  first_seen: "2026-11-12T13:00:00Z",
  last_seen: "2026-11-20T13:00:00Z",
  data_points: 3,
  quote: { symbol: "ALFA", isin: "MWALFA000001", open: 100, close: 110, change: 10, change_pct: 10, volume: 10, turnover: 1100 },
};

const stats: SecurityStats = {
  symbol: "ALFA",
  date: "2026-11-20",
  close: 110,
  first_session: "2026-11-12",
  sessions_recorded: 3,
  high_52w: { date: "2026-11-13", close: 120 },
  low_52w: { date: "2026-11-12", close: 100 },
  all_time_high: { date: "2026-11-13", close: 120 },
  all_time_low: { date: "2026-11-12", close: 100 },
  performance: [{ period: "1w", from: "2026-11-13", from_close: 120, change: -10, change_pct: -8.3333 }],
  recent_sessions: 3,
  sessions_traded: 2,
  avg_volume: 6.67,
  avg_turnover: 700,
  last_traded: "2026-11-20",
};

const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status });

let observed: Element[];
let releaseStats: (r: Response) => void;

beforeEach(() => {
  observed = [];
  vi.stubGlobal(
    "IntersectionObserver",
    class {
      observe(el: Element) {
        observed.push(el);
      }
      unobserve() {}
      disconnect() {}
    },
  );
  vi.stubGlobal(
    "fetch",
    vi.fn((url: string) => {
      if (url.endsWith("/stats")) return new Promise<Response>((resolve) => (releaseStats = resolve));
      if (url.includes("/history")) return Promise.resolve(json({ symbol: "ALFA", points: [] }));
      return Promise.resolve(json(detail));
    }),
  );
});

afterEach(() => vi.unstubAllGlobals());

const renderStock = () =>
  render(
    <MemoryRouter initialEntries={["/stock/ALFA"]}>
      <Routes>
        <Route path="/stock/:symbol" element={<Stock theme="dark" />} />
      </Routes>
    </MemoryRouter>,
  );

describe("Stock", () => {
  it("reveals the performance strip when stats arrive after the details", async () => {
    renderStock();
    await screen.findByText("MWALFA000001", { selector: ".fact-value" });

    releaseStats(json(stats));
    const strip = await screen.findByRole("region", { name: "Performance" });
    await waitFor(() => expect(observed).toContain(strip));
    expect(screen.getByText("2 of last 3")).toBeInTheDocument();
    expect(screen.getByText("100.00 – 120.00")).toBeInTheDocument();
  });

  it("shows a dash in the stat tiles when stats can't be loaded", async () => {
    renderStock();
    releaseStats(json({ error: "boom" }, 500));
    await waitFor(() => expect(screen.getAllByText("—").length).toBeGreaterThanOrEqual(4));
    expect(screen.queryByRole("region", { name: "Performance" })).not.toBeInTheDocument();
  });
});
