import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import type { MarketSummary, Portfolio as PortfolioData, Trade } from "../api";
import { MarketContext } from "../hooks/useMarket";
import { Portfolio } from "./Portfolio";

const portfolio: PortfolioData = {
  as_of: "2026-11-20T13:00:00Z",
  holdings: [{
    symbol: "ALFA", quantity: 60, avg_cost: 90.1, cost: 5406, price: 101.5, price_as_of: "2026-11-20T13:00:00Z",
    market_value: 6090, unrealised: 684, unrealised_pct: 12.65, day_change: 90, weight_pct: 100, realised: 196,
  }],
  closed: [],
  totals: { cost: 5406, market_value: 6090, unrealised: 684, unrealised_pct: 12.65, realised: 196, day_change: 90, day_change_pct: 1.5, fees: 10 },
};

const trade: Trade = {
  id: 7, symbol: "ALFA", side: "buy", trade_date: "2026-11-10", quantity: 100, price: 90, fees: 10, note: null,
  created_at: "2026-11-10T08:00:00Z",
};

const market = {
  data: { as_of: "2026-11-20T13:00:00Z", quotes: [{ symbol: "ALFA" }, { symbol: "BETA" }] } as MarketSummary,
  connection: "live" as const,
  error: null,
};

const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status });
let fetchMock: ReturnType<typeof vi.fn>;

function respondWith(writes: (method: string, url: string) => Response) {
  fetchMock.mockImplementation(async (url: string, init?: RequestInit) => {
    const method = init?.method ?? "GET";
    if (method !== "GET") return writes(method, url);
    return url === "/api/portfolio" ? json(portfolio) : json([trade]);
  });
}

const renderPage = () =>
  render(
    <MemoryRouter>
      <MarketContext.Provider value={market}><Portfolio /></MarketContext.Provider>
    </MemoryRouter>,
  );

beforeEach(() => {
  fetchMock = vi.fn();
  vi.stubGlobal("fetch", fetchMock);
  vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const writeCalls = () => fetchMock.mock.calls.filter(([, init]) => init?.method && init.method !== "GET");

describe("Portfolio", () => {
  it("shows holdings and totals", async () => {
    respondWith(() => json({}, 500));
    renderPage();
    const holdings = await screen.findByRole("region", { name: "Holdings" });
    const row = within(holdings).getAllByRole("row")[1];
    expect(row).toHaveTextContent("ALFA");
    expect(row).toHaveTextContent("90.10");
    expect(row).toHaveTextContent("MK 6,090.00");
    expect(screen.getByRole("region", { name: "Portfolio totals" })).toHaveTextContent("+MK 684.00");
  });

  it("records a trade as exact JSON", async () => {
    respondWith(() => json(trade, 201));
    renderPage();
    const form = await screen.findByRole("form", { name: "Record a trade" });
    fireEvent.click(within(form).getByRole("button", { name: "Sell" }));
    fireEvent.change(within(form).getByLabelText("Symbol"), { target: { value: "ALFA" } });
    fireEvent.change(within(form).getByLabelText("Date"), { target: { value: "2026-11-12" } });
    fireEvent.change(within(form).getByLabelText("Shares"), { target: { value: "40" } });
    fireEvent.change(within(form).getByLabelText("Price (MK)"), { target: { value: "95.5" } });
    fireEvent.submit(form);

    await waitFor(() => expect(writeCalls()).toHaveLength(1));
    const [url, init] = writeCalls()[0];
    expect(url).toBe("/api/portfolio/trades");
    expect(JSON.parse(init.body)).toEqual({
      symbol: "ALFA", side: "sell", trade_date: "2026-11-12", quantity: 40, price: 95.5, fees: 0, note: null,
    });
  });

  it("shows why the server refused a trade", async () => {
    respondWith(() => json({ error: "selling 101 ALFA on 2026-11-12 would exceed the 100 held then" }, 409));
    renderPage();
    const form = await screen.findByRole("form", { name: "Record a trade" });
    fireEvent.change(within(form).getByLabelText("Symbol"), { target: { value: "ALFA" } });
    fireEvent.change(within(form).getByLabelText("Shares"), { target: { value: "101" } });
    fireEvent.change(within(form).getByLabelText("Price (MK)"), { target: { value: "95" } });
    fireEvent.submit(form);
    expect(await within(form).findByRole("alert")).toHaveTextContent("would exceed the 100 held");
  });

  it("refuses fractional shares before sending", async () => {
    respondWith(() => json(trade, 201));
    renderPage();
    const form = await screen.findByRole("form", { name: "Record a trade" });
    fireEvent.change(within(form).getByLabelText("Symbol"), { target: { value: "ALFA" } });
    fireEvent.change(within(form).getByLabelText("Shares"), { target: { value: "1.5" } });
    fireEvent.change(within(form).getByLabelText("Price (MK)"), { target: { value: "95" } });
    fireEvent.submit(form);
    expect(await within(form).findByRole("alert")).toHaveTextContent("whole number");
    expect(writeCalls()).toHaveLength(0);
  });

  it("offers held symbols missing from the live board", async () => {
    portfolio.holdings[0].symbol = "DELTA";
    respondWith(() => json({}, 500));
    try {
      renderPage();
      const form = await screen.findByRole("form", { name: "Record a trade" });
      await waitFor(() => expect(within(form).getByRole("option", { name: "DELTA" })).toBeInTheDocument());
      expect(within(form).getByRole("option", { name: "BETA" })).toBeInTheDocument();
    } finally {
      portfolio.holdings[0].symbol = "ALFA";
    }
  });

  it("deletes a trade after confirming", async () => {
    respondWith(() => new Response(null, { status: 204 }));
    vi.spyOn(window, "confirm").mockReturnValue(true);
    renderPage();
    fireEvent.click(await screen.findByRole("button", { name: /^Delete buy of 100 ALFA on / }));
    await waitFor(() => expect(writeCalls()).toHaveLength(1));
    expect(writeCalls()[0][0]).toBe("/api/portfolio/trades/7");
    expect(writeCalls()[0][1].method).toBe("DELETE");
  });
});
