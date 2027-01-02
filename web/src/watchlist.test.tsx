import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { api, writeToken } from "./api";
import { StarButton } from "./components/StarButton";
import { WatchlistContext, useWatchlistState } from "./hooks/useWatchlist";

let fetchMock: ReturnType<typeof vi.fn>;
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status });
const empty = () => new Response(null, { status: 204 });
const authHeader = (call: number) => (fetchMock.mock.calls[call][1]?.headers as Record<string, string>).Authorization;

function memoryStorage(): Storage {
  const items = new Map<string, string>();
  return {
    get length() { return items.size; },
    clear: () => items.clear(),
    getItem: (k) => items.get(k) ?? null,
    key: (i) => [...items.keys()][i] ?? null,
    removeItem: (k) => void items.delete(k),
    setItem: (k, v) => void items.set(k, String(v)),
  };
}

beforeEach(() => {
  vi.stubGlobal("localStorage", memoryStorage());
  fetchMock = vi.fn();
  vi.stubGlobal("fetch", fetchMock);
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("write access", () => {
  it("sends the token only once one is stored", async () => {
    fetchMock.mockResolvedValue(empty());
    await api.watch("ALFA");
    expect(authHeader(0)).toBeUndefined();
    writeToken.set("correct-horse-battery");
    await api.watch("ALFA");
    expect(authHeader(1)).toBe("Bearer correct-horse-battery");
  });

  it("asks for the token after a 401 and retries with it", async () => {
    fetchMock.mockResolvedValueOnce(json({ error: "token needed" }, 401)).mockResolvedValueOnce(empty());
    vi.spyOn(window, "prompt").mockReturnValue(" correct-horse-battery ");
    await api.watch("ALFA");
    expect(fetchMock).toHaveBeenCalledTimes(2);
    expect(authHeader(1)).toBe("Bearer correct-horse-battery");
    expect(writeToken.get()).toBe("correct-horse-battery");
  });

  it("sends the token with private reads and asks for it on a 401", async () => {
    fetchMock.mockResolvedValueOnce(json({ error: "token needed" }, 401)).mockResolvedValueOnce(json([]));
    vi.spyOn(window, "prompt").mockReturnValue("correct-horse-battery");
    expect(await api.watchlist()).toEqual([]);
    expect(authHeader(1)).toBe("Bearer correct-horse-battery");
  });

  it("gives up when no token is entered", async () => {
    fetchMock.mockResolvedValueOnce(json({ error: "token needed" }, 401));
    vi.spyOn(window, "prompt").mockReturnValue(null);
    await expect(api.watch("ALFA")).rejects.toThrow("token needed");
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });
});

describe("token prompt", () => {
  const fresh = async () => {
    vi.resetModules();
    return import("./api");
  };
  const unauthorized = () => json({ error: "token needed" }, 401);

  it("asks once for reads that fail together", async () => {
    const { api } = await fresh();
    fetchMock.mockImplementation(async (_: string, init: RequestInit) =>
      (init.headers as Record<string, string>).Authorization ? json([]) : unauthorized());
    const prompt = vi.spyOn(window, "prompt").mockReturnValue("correct-horse-battery");
    await Promise.all([api.portfolio(), api.trades(), api.watchlist()]);
    expect(prompt).toHaveBeenCalledTimes(1);
  });

  it("stops asking for reads once dismissed, but asks again for a change", async () => {
    const { api } = await fresh();
    fetchMock.mockImplementation(async () => unauthorized());
    const prompt = vi.spyOn(window, "prompt").mockReturnValue(null);
    await expect(api.watchlist()).rejects.toThrow();
    await expect(api.watchlist()).rejects.toThrow();
    expect(prompt).toHaveBeenCalledTimes(1);
    await expect(api.watch("ALFA")).rejects.toThrow();
    expect(prompt).toHaveBeenCalledTimes(2);
  });
});

function Provider({ children }: { children: ReactNode }) {
  return <WatchlistContext.Provider value={useWatchlistState()}>{children}</WatchlistContext.Provider>;
}

describe("StarButton", () => {
  it("watches and unwatches", async () => {
    fetchMock.mockResolvedValueOnce(json([])).mockResolvedValue(empty());
    render(<Provider><StarButton symbol="ALFA" /></Provider>);
    const star = screen.getByRole("button", { name: "Watch ALFA" });
    await waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(1));

    fireEvent.click(star);
    expect(star).toHaveAttribute("aria-pressed", "true");
    await waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(2));
    expect(fetchMock.mock.calls[1][0]).toBe("/api/watchlist/ALFA");
    expect(fetchMock.mock.calls[1][1].method).toBe("PUT");

    fireEvent.click(star);
    expect(star).toHaveAttribute("aria-pressed", "false");
    await waitFor(() => expect(fetchMock.mock.calls[2]?.[1].method).toBe("DELETE"));
  });

  it("takes no new toggle until the last one settles", async () => {
    let settle: (r: Response) => void = () => {};
    fetchMock.mockResolvedValueOnce(json([])).mockReturnValueOnce(new Promise<Response>((r) => (settle = r)));
    render(<Provider><StarButton symbol="ALFA" /></Provider>);
    await waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(1));
    const star = screen.getByRole("button", { name: "Watch ALFA" });
    fireEvent.click(star);
    fireEvent.click(star);
    expect(fetchMock).toHaveBeenCalledTimes(2);
    expect(star).toBeDisabled();
    await act(async () => settle(empty()));
    expect(star).toBeEnabled();
    expect(star).toHaveAttribute("aria-pressed", "true");
  });

  it("rolls back when the server refuses", async () => {
    fetchMock
      .mockResolvedValueOnce(json([]))
      .mockResolvedValueOnce(json({ error: "changes from other machines need PORTFOLIO_TOKEN" }, 403));
    render(<Provider><StarButton symbol="ALFA" /></Provider>);
    await waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(1));
    const star = screen.getByRole("button", { name: "Watch ALFA" });
    await act(async () => fireEvent.click(star));
    await waitFor(() => expect(star).toHaveAttribute("aria-pressed", "false"));
  });
});
