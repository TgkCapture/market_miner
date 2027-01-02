import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, renderHook } from "@testing-library/react";
import { MAX_SESSION_AGE_MS, useSession } from "./useSession";

const session = (now: string, refresh_at: string) => ({ now, refresh_at, phase: "open" });

let fetchMock: ReturnType<typeof vi.fn>;
const respond = (body: unknown) => fetchMock.mockResolvedValueOnce(new Response(JSON.stringify(body)));
const flush = () => act(async () => {});

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date("2027-01-04T10:00:00Z"));
  fetchMock = vi.fn();
  vi.stubGlobal("fetch", fetchMock);
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("useSession", () => {
  it("refetches just after refresh_at", async () => {
    respond(session("2027-01-04T10:00:00Z", "2027-01-04T10:02:00Z"));
    respond(session("2027-01-04T10:02:01Z", "2027-01-04T12:30:00Z"));
    renderHook(() => useSession("k"));
    await flush();
    expect(fetchMock).toHaveBeenCalledTimes(1);

    await act(() => vi.advanceTimersByTimeAsync(120_000));
    expect(fetchMock).toHaveBeenCalledTimes(1);
    await act(() => vi.advanceTimersByTimeAsync(1_000));
    expect(fetchMock).toHaveBeenCalledTimes(2);
  });

  it("never waits longer than the maximum age", async () => {
    respond(session("2027-01-04T10:00:00Z", "2027-01-04T22:00:00Z"));
    respond(session("2027-01-04T10:05:00Z", "2027-01-04T22:00:00Z"));
    renderHook(() => useSession("k"));
    await flush();
    await act(() => vi.advanceTimersByTimeAsync(MAX_SESSION_AGE_MS));
    expect(fetchMock).toHaveBeenCalledTimes(2);
  });

  it("refetches when the key changes, e.g. a new snapshot", async () => {
    respond(session("2027-01-04T10:00:00Z", "2027-01-04T12:30:00Z"));
    respond(session("2027-01-04T10:00:00Z", "2027-01-04T12:30:00Z"));
    const { rerender } = renderHook(({ k }) => useSession(k), { initialProps: { k: "a" } });
    await flush();
    rerender({ k: "b" });
    await flush();
    expect(fetchMock).toHaveBeenCalledTimes(2);
  });

  it("follows the server's clock", async () => {
    respond(session("2027-01-04T10:30:00Z", "2027-01-04T12:30:00Z"));
    const { result } = renderHook(() => useSession("k"));
    await flush();
    expect(result.current.nowMs).toBe(Date.parse("2027-01-04T10:30:00Z"));
  });

  it("stays on the server's clock when a refetch lands between ticks", async () => {
    respond(session("2027-01-04T10:00:00Z", "2027-01-04T10:00:50Z"));
    respond(session("2027-01-04T10:00:51Z", "2027-01-04T12:30:00Z"));
    const { result } = renderHook(() => useSession("k"));
    await flush();
    await act(() => vi.advanceTimersByTimeAsync(51_000));
    expect(fetchMock).toHaveBeenCalledTimes(2);
    expect(result.current.nowMs).toBe(Date.parse("2027-01-04T10:00:51Z"));
  });
});
