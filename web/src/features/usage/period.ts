/** Days as `YYYY-MM-DD`, the periods of the page, and the bars of its chart. */
import type { DaySums, Sums } from "./api";

export const PERIODS = ["today", "week", "month", "all"] as const;
export type Period = (typeof PERIODS)[number];

/** How many days before today each begins. */
const BACK = { today: 0, week: 6, month: 29, all: null } as const;

/** Days of `zone`, inclusive; null has no end. */
export interface Range {
  readonly zone: string;
  readonly from: string | null;
  readonly to: string | null;
}

const DAY_MS = 86_400_000;
const DAY = /^\d{4}-\d\d-\d\d$/;

/** The start of `day` in UTC, only to count and write days. */
export function dayTime(day: string): number {
  return Date.parse(`${day}T00:00:00Z`);
}

export function isDay(value: string): boolean {
  return DAY.test(value) && !Number.isNaN(dayTime(value));
}

function addDays(day: string, days: number): string {
  return new Date(dayTime(day) + days * DAY_MS).toISOString().slice(0, 10);
}

/** The date in `zone` at `now`. */
export function dayIn(zone: string, now: number): string {
  // Swedish writes dates this way.
  return new Date(now).toLocaleDateString("sv-SE", { timeZone: zone });
}

export function rangeOf(period: Period, zone: string, now: number): Range {
  const back = BACK[period];
  if (back === null) return { zone, from: null, to: null };
  const to = dayIn(zone, now);
  return { zone, from: addDays(to, -back), to };
}

export type Unit = "day" | "week" | "month";

export interface Bar {
  /** Its first day. */
  readonly start: string;
  /** Null without runs. */
  readonly sums: Sums | null;
}

/** So many bars are still legible on a phone. */
const MAX_BARS = 45;

function plus(a: number | null, b: number | null): number | null {
  return a === null ? b : b === null ? a : a + b;
}

function add(a: Sums, b: Sums): Sums {
  return {
    runs: a.runs + b.runs,
    incomplete: a.incomplete + b.incomplete,
    input: plus(a.input, b.input),
    cache_write: plus(a.cache_write, b.cache_write),
    cache_read: plus(a.cache_read, b.cache_read),
    output: plus(a.output, b.output),
    reasoning: plus(a.reasoning, b.reasoning),
    cost: plus(a.cost, b.cost),
    unpriced: a.unpriced || b.unpriced,
  };
}

/** All tokens of a row; null if it has no count at all. */
export function tokensOf(sums: Sums): number | null {
  return plus(
    plus(sums.input, sums.output),
    plus(sums.cache_write, sums.cache_read),
  );
}

/** The first day of the bar that `day` is in; weeks begin on Monday. */
function startOf(day: string, unit: Unit): string {
  switch (unit) {
    case "day":
      return day;
    case "week":
      return addDays(day, -((new Date(dayTime(day)).getUTCDay() + 6) % 7));
    case "month":
      return `${day.slice(0, 7)}-01`;
  }
}

function next(start: string, unit: Unit): string {
  // Any month has its next one's first days within 31.
  return unit === "month"
    ? startOf(addDays(start, 31), unit)
    : addDays(start, unit === "week" ? 7 : 1);
}

/**
 * A bar for each day of `range`, also those without runs, or for each week or
 * month where that would be too many. Without an end the range is from the
 * first run until `today`.
 */
export function barsOf(
  days: readonly DaySums[],
  range: Range,
  today: string,
): { readonly unit: Unit; readonly bars: readonly Bar[] } {
  const last = days.at(-1)?.day ?? today;
  const from = range.from ?? days[0]?.day ?? today;
  // A run may be later than this device's clock.
  const to = range.to ?? (last > today ? last : today);
  const length = (dayTime(to) - dayTime(from)) / DAY_MS + 1;
  const unit =
    length <= MAX_BARS ? "day" : length <= MAX_BARS * 7 ? "week" : "month";
  const found = new Map<string, Sums>();
  for (const day of days) {
    const start = startOf(day.day, unit);
    const before = found.get(start);
    found.set(start, before === undefined ? day : add(before, day));
  }
  const bars: Bar[] = [];
  for (
    let start = startOf(from, unit);
    start <= to;
    start = next(start, unit)
  ) {
    bars.push({ start, sums: found.get(start) ?? null });
  }
  return { unit, bars };
}
