import { act, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { chatTime, useToday } from "./chatTime";

/** Local time, so the tests hold in any time zone. */
const at = (year: number, month: number, day: number, hour = 0, minute = 0) =>
  new Date(year, month - 1, day, hour, minute).getTime();

const format = (time: number, options: Intl.DateTimeFormatOptions) =>
  new Intl.DateTimeFormat(undefined, options).format(time);

describe("chatTime", () => {
  const today = at(2026, 1, 1);

  it("shows the time from local midnight on, and Yesterday for the day before", () => {
    const clock = { hour: "numeric", minute: "2-digit" } as const;
    expect(chatTime(today, today)).toBe(format(today, clock));
    const late = at(2026, 1, 1, 23, 59);
    expect(chatTime(late, today)).toBe(format(late, clock));
    // Yesterday reaches across the turn of the year.
    expect(chatTime(today - 1, today)).toBe("Yesterday");
    expect(chatTime(at(2025, 12, 31), today)).toBe("Yesterday");
  });

  it("dates older messages, with the year only outside the current one", () => {
    const short = { month: "short", day: "numeric" } as const;
    const older = at(2026, 3, 4, 12);
    expect(chatTime(older, at(2026, 3, 6))).toBe(format(older, short));
    const lastYear = at(2025, 12, 30, 23, 59);
    expect(chatTime(lastYear, today)).toBe(
      format(lastYear, { dateStyle: "short" }),
    );
    // An engine clock ahead of this device: its own date, not today's time.
    const ahead = at(2026, 1, 2);
    expect(chatTime(ahead, today)).toBe(format(ahead, short));
  });

  it("makes up no date for a message logged without a time", () => {
    expect(chatTime(0, today)).toBeNull();
  });
});

describe("useToday", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("moves on at each local midnight", () => {
    vi.useFakeTimers({ now: at(2026, 12, 30, 23, 59) });
    const { result, unmount } = renderHook(() => useToday());
    expect(result.current).toBe(at(2026, 12, 30));

    act(() => {
      vi.advanceTimersByTime(60_000);
    });
    expect(result.current).toBe(at(2026, 12, 31));
    act(() => {
      vi.advanceTimersByTime(at(2027, 1, 1) - at(2026, 12, 31));
    });
    expect(result.current).toBe(at(2027, 1, 1));

    unmount();
    expect(vi.getTimerCount()).toBe(0);
  });
});
