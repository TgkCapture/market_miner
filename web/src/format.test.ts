import { describe, expect, it } from "vitest";
import { direction, formatAsOf, formatChange, formatDate, formatKwacha, formatPercent, formatPrice, formatSignedKwacha, malawiToday, timeAgo } from "./format";
import { withAlpha } from "./components/PriceChart";

describe("format", () => {
  it("signs kwacha amounts", () => {
    expect(formatSignedKwacha(1200)).toBe("+MK 1,200.00");
    expect(formatSignedKwacha(-80.5)).toBe("−MK 80.50");
    expect(formatSignedKwacha(0)).toBe("MK 0.00");
  });

  it("gives today in Malawi, which is ahead of UTC late in the evening", () => {
    expect(malawiToday(new Date("2027-01-04T21:59:00Z"))).toBe("2027-01-04");
    expect(malawiToday(new Date("2027-01-04T22:00:00Z"))).toBe("2027-01-05");
  });

  it("formats prices with two decimals and separators", () => {
    expect(formatPrice(1234.56)).toBe("1,234.56");
    expect(formatPrice(17.4)).toBe("17.40");
  });

  it("signs changes with a real minus", () => {
    expect(formatChange(1.5)).toBe("+1.50");
    expect(formatChange(-0.8)).toBe("−0.80");
    expect(formatChange(0)).toBe("0.00");
    expect(formatPercent(0.8991)).toBe("+0.90%");
    expect(formatPercent(-0.2468)).toBe("−0.25%");
    expect(formatPercent(0)).toBe("0.00%");
    expect(formatPercent(-0.0006)).toBe("<0.01%");
    expect(formatPercent(0.004)).toBe("<0.01%");
  });

  it("formats kwacha compactly", () => {
    expect(formatKwacha(1_234_567_890)).toBe("MK 1.23B");
    expect(formatKwacha(123_456.78)).toBe("MK 123.46K");
  });

  it("classifies direction", () => {
    expect(direction(1)).toBe("up");
    expect(direction(-1)).toBe("down");
    expect(direction(0)).toBe("flat");
  });

  it("shows exchange time in Malawi time", () => {
    expect(formatAsOf("2026-11-20T13:00:00Z")).toBe("20 Nov 2026, 15:00");
  });

  it("describes age", () => {
    const now = new Date("2026-11-20T13:00:00Z");
    expect(formatDate("2026-01-05")).toBe("5 Jan 2026");
    expect(timeAgo("2026-11-20T12:59:30Z", now)).toBe("just now");
    expect(timeAgo("2026-11-20T12:55:00Z", now)).toBe("5 min ago");
    expect(timeAgo("2026-11-20T10:00:00Z", now)).toBe("3 h ago");
    expect(timeAgo("2026-11-18T13:00:00Z", now)).toBe("2 d ago");
  });

  it("converts hex colours for the chart", () => {
    expect(withAlpha("#34d399", 0.3)).toBe("rgba(52, 211, 153, 0.3)");
    expect(withAlpha("not-a-colour", 0.3)).toBe("not-a-colour");
  });
});
