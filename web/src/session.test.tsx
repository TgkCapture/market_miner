import { afterEach, describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import type { Session } from "./api";
import { Header } from "./components/Header";
import { closureReason, countdown, sessionLabel } from "./format";

const base: Session = {
  now: "2027-01-04T11:25:00Z",
  local_time: "2027-01-04T13:25:00+02:00",
  phase: "open",
  local_date: "2027-01-04",
  trading_day: true,
  closure: null,
  phase_ends_at: "2027-01-04T12:30:00Z",
  next_open: "2027-01-05T07:30:00Z",
  refresh_at: "2027-01-04T12:30:00Z",
  schedule: { date: "2027-01-04", phases: [] },
  exchange: { reported: null, disagrees: false },
  data: { as_of: "2026-12-31T15:00:00Z", expected_session: "2026-12-31", behind: false, scrape_failing: false },
};
const now = Date.parse(base.now);

describe("sessionLabel", () => {
  it("labels each phase in Malawi time", () => {
    expect(sessionLabel(base, now)).toBe("Open · closes 14:30 · 1h 05m");
    expect(sessionLabel({ ...base, phase: "pre_open", phase_ends_at: "2027-01-04T07:30:00Z" }, now)).toBe("Pre-open · opens 09:30");
    expect(sessionLabel({ ...base, phase: "closing", phase_ends_at: "2027-01-04T13:00:00Z" }, now)).toBe("Closing · ends 15:00");
    expect(sessionLabel({ ...base, phase: "post_close", phase_ends_at: "2027-01-04T15:00:00Z" }, now)).toBe("Post-close · stats at 17:00");
  });

  it("names the day when the next open isn't today", () => {
    const friday = { ...base, phase: "closed" as const, local_date: "2027-01-08", next_open: "2027-01-11T07:30:00Z" };
    expect(sessionLabel(friday, now)).toBe("Closed · opens Mon 09:30");
    const earlyMonday = { ...base, phase: "closed" as const, next_open: "2027-01-04T07:30:00Z" };
    expect(sessionLabel(earlyMonday, now)).toBe("Closed · opens 09:30");
  });

  it("formats countdowns and closure reasons", () => {
    expect(countdown(59_000)).toBe("0m");
    expect(countdown(45 * 60_000)).toBe("45m");
    expect(countdown(125 * 60_000)).toBe("2h 05m");
    expect(closureReason({ ...base, closure: { kind: "public_holiday", name: "Kamuzu Day" } })).toBe(
      "Assumed closed for a Malawi public holiday: Kamuzu Day",
    );
    expect(closureReason(base)).toBeNull();
  });
});

describe("Header session clock", () => {
  afterEach(() => vi.unstubAllGlobals());

  const renderWith = (session: Session) => {
    vi.stubGlobal("fetch", vi.fn(() => Promise.resolve(new Response(JSON.stringify(session)))));
    render(
      <MemoryRouter>
        <Header theme="dark" onToggleTheme={() => {}} />
      </MemoryRouter>,
    );
  };

  it("shows the calendar phase", async () => {
    renderWith(base);
    expect(await screen.findByText(/^Open · closes 14:30/)).toBeInTheDocument();
    expect(screen.queryByText("Data may be delayed")).not.toBeInTheDocument();
  });

  it("warns when data is behind or the exchange disagrees", async () => {
    renderWith({
      ...base,
      phase: "closed",
      closure: { kind: "configured", name: "Eid al-Fitr" },
      exchange: { reported: "open", disagrees: true },
      data: { ...base.data, behind: true },
    });
    expect(await screen.findByText("Data may be delayed")).toBeInTheDocument();
    expect(screen.getByText("Exchange reports open")).toBeInTheDocument();
    expect(screen.getByTitle("Closed: Eid al-Fitr")).toBeInTheDocument();
  });
});
