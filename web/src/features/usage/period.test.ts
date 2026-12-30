import { describe, expect, it } from "vitest";

import type { DaySums } from "./api";
import { barsOf, rangeOf, tokensOf } from "./period";

function day(date: string, fields: Partial<DaySums> = {}): DaySums {
  return {
    day: date,
    runs: 1,
    incomplete: 0,
    input: 10,
    cache_write: null,
    cache_read: null,
    output: null,
    reasoning: null,
    cost: null,
    unpriced: false,
    ...fields,
  };
}

describe("the days of a period", () => {
  // Already the next day in Seoul, and still the one before in Honolulu.
  const now = Date.UTC(2026, 2, 1, 16);

  it.each([
    ["today", "Asia/Seoul", "2026-03-02", "2026-03-02"],
    ["today", "Pacific/Honolulu", "2026-03-01", "2026-03-01"],
    ["week", "Asia/Seoul", "2026-02-24", "2026-03-02"],
    ["month", "UTC", "2026-01-31", "2026-03-01"],
    ["all", "UTC", null, null],
  ] as const)("%s in %s", (period, zone, from, to) => {
    expect(rangeOf(period, zone, now)).toEqual({ zone, from, to });
  });
});

describe("the bars", () => {
  const zone = "UTC";

  it("leave a gap for a day without runs", () => {
    const { unit, bars } = barsOf(
      [day("2026-12-25"), day("2026-12-27")],
      { zone, from: "2026-12-24", to: "2026-12-28" },
      "2026-12-28",
    );
    expect(unit).toBe("day");
    expect(bars.map(({ start, sums }) => [start, sums?.input ?? null])).toEqual(
      [
        ["2026-12-24", null],
        ["2026-12-25", 10],
        ["2026-12-26", null],
        ["2026-12-27", 10],
        ["2026-12-28", null],
      ],
    );
  });

  it("are weeks from Monday in some months, and lose no day", () => {
    const { unit, bars } = barsOf(
      // A Sunday and the Monday after it.
      [day("2026-10-04"), day("2026-10-05"), day("2026-10-11")],
      { zone, from: null, to: null },
      "2026-12-30",
    );
    expect(unit).toBe("week");
    expect(bars.slice(0, 3).map(({ start, sums }) => [start, sums?.input]))
      // prettier-ignore
      .toEqual([
        ["2026-09-28", 10],
        ["2026-10-05", 20],
        ["2026-10-12", undefined],
      ]);
    expect(bars.at(-1)?.start).toBe("2026-12-28");
  });

  it("are months over years, across the end of one", () => {
    const { unit, bars } = barsOf(
      [day("2025-11-30"), day("2026-12-30")],
      { zone, from: null, to: null },
      "2026-12-30",
    );
    expect(unit).toBe("month");
    expect(bars).toHaveLength(14);
    expect(bars.map(({ start }) => start).slice(0, 4)).toEqual([
      "2025-11-01",
      "2025-12-01",
      "2026-01-01",
      "2026-02-01",
    ]);
  });

  it("keep what is unknown apart from nothing", () => {
    const unknown = { input: null };
    const { bars } = barsOf(
      [day("2026-01-05", unknown), day("2026-12-29", unknown)],
      { zone, from: null, to: null },
      "2026-12-30",
    );
    const last = bars.at(-1)?.sums;
    expect(last && tokensOf(last)).toBeNull();
    expect(tokensOf(day("2026-01-05", { input: 0 }))).toBe(0);
  });
});
