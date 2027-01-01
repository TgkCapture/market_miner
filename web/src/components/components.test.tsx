import { describe, expect, it } from "vitest";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import type { MarketSummary, Quote } from "../api";
import { MarketTable, sortQuotes } from "./MarketTable";
import { Movers, topMovers } from "./Movers";
import { PerformanceStrip } from "./PerformanceStrip";
import { StatStrip } from "./StatStrip";

const q = (symbol: string, open: number, close: number, turnover: number): Quote => ({
  symbol,
  isin: `MW${symbol}`,
  open,
  close,
  change: close - open,
  change_pct: ((close - open) / open) * 100,
  volume: turnover / close,
  turnover,
});

const QUOTES = [q("ALFA", 100, 101.5, 1_218_000), q("BETA", 450, 449.2, 2_340_000_000), q("GAMA", 3000, 3000, 0)];

const symbolsInTable = () =>
  screen.getAllByRole("row").slice(1).map((r) => within(r).getAllByRole("cell")[0].querySelector(".symbol")?.textContent);

describe("MarketTable", () => {
  it("sorts by turnover by default and toggles on header click", () => {
    render(<MemoryRouter><MarketTable quotes={QUOTES} /></MemoryRouter>);
    expect(symbolsInTable()).toEqual(["BETA", "ALFA", "GAMA"]);

    fireEvent.click(screen.getByRole("button", { name: /symbol/i }));
    expect(symbolsInTable()).toEqual(["ALFA", "BETA", "GAMA"]);

    fireEvent.click(screen.getByRole("button", { name: /symbol/i }));
    expect(symbolsInTable()).toEqual(["GAMA", "BETA", "ALFA"]);
  });

  it("filters by search text", () => {
    render(<MemoryRouter><MarketTable quotes={QUOTES} /></MemoryRouter>);
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "al" } });
    expect(symbolsInTable()).toEqual(["ALFA"]);

    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "zzz" } });
    expect(screen.getByText(/No symbols match/)).toBeInTheDocument();
  });

  it("sortQuotes breaks ties by symbol", () => {
    const tied = [q("B", 1, 1, 5), q("A", 1, 1, 5)];
    expect(sortQuotes(tied, { key: "turnover", dir: "desc" }).map((x) => x.symbol)).toEqual(["A", "B"]);
  });
});

describe("Movers", () => {
  it("picks gainers, losers and most traded", () => {
    const m = topMovers(QUOTES);
    expect(m.gainers.map((x) => x.symbol)).toEqual(["ALFA"]);
    expect(m.losers.map((x) => x.symbol)).toEqual(["BETA"]);
    expect(m.mostTraded.map((x) => x.symbol)).toEqual(["BETA", "ALFA"]);
  });

  it("renders links to each stock", () => {
    render(<MemoryRouter><Movers quotes={QUOTES} /></MemoryRouter>);
    const links = screen.getAllByRole("link", { name: /ALFA/ });
    expect(links[0]).toHaveAttribute("href", "/stock/ALFA");
  });
});

describe("StatStrip", () => {
  it("shows totals and breadth", () => {
    const data: MarketSummary = {
      as_of: "2026-11-20T13:00:00Z",
      status: "closed",
      quotes: QUOTES,
      total_turnover: 2_341_218_000,
      total_volume: 1000,
      advancers: 1,
      decliners: 1,
      unchanged: 1,
      untraded: 1,
    };
    render(<StatStrip data={data} />);
    expect(screen.getByText("MK 2.34B")).toBeInTheDocument();
    expect(screen.getByRole("img", { name: "1 up, 1 unchanged, 1 down, 1 not traded" })).toBeInTheDocument();
    expect(screen.getByText("1 of 3 didn't trade")).toBeInTheDocument();
  });
});

describe("PerformanceStrip", () => {
  it("shows each period and marks ones without enough history", () => {
    render(
      <PerformanceStrip
        performance={[
          { period: "1w", from: "2026-11-13", from_close: 95, change: 5, change_pct: 5.2632 },
          { period: "ytd", from: "2025-12-31", from_close: 110, change: -10, change_pct: -9.0909 },
        ]}
      />,
    );
    expect(screen.getByTitle("Since 13 Nov 2026")).toHaveTextContent("+5.26%");
    expect(screen.getByTitle("Since 31 Dec 2025")).toHaveTextContent("−9.09%");
    expect(screen.getAllByTitle("Not enough history yet")).toHaveLength(4);
  });
});
