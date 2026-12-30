import type { ChatEvent } from "../connection";
import type { Item } from "./timeline";

const NONE: ReadonlyMap<string, number> = new Map();

/** Key of the date shown above entry `key`, apart from every entry key. */
export function dayKey(key: string): string {
  return `day:${key}`;
}

/**
 * Where a new local calendar day starts among `entries`: the key of each that
 * opens one, mapped to its time in milliseconds. One without a time dates
 * nothing. The first dated entry opens a day only as the `first` one of all,
 * and days only move forward: an entry placed below a later one, such as a
 * reply waiting below its tool call, stays in that day.
 */
export function dayStarts(
  entries: Iterable<{
    readonly key: string;
    readonly time: number | undefined;
  }>,
  first = false,
): ReadonlyMap<string, number> {
  const breaks = new Map<string, number>();
  // When the day of the latest dated entry ends, local midnight; null before one.
  let end: number | null = null;
  for (const { key, time } of entries) {
    if (time === undefined || time === 0 || (end !== null && time < end)) {
      continue;
    }
    if (end !== null || first) {
      breaks.set(key, time);
    }
    const day = new Date(time);
    end = new Date(
      day.getFullYear(),
      day.getMonth(),
      day.getDate() + 1,
    ).getTime();
  }
  return breaks;
}

/**
 * The days that start among the shown `items` (see `dayStarts`). Each takes
 * the time of its event in `events`, the one whose cursor is its key. `first`
 * tells that nothing comes before them.
 */
export function dayBreaks(
  items: readonly Item[],
  events: readonly ChatEvent[],
  first: boolean,
): ReadonlyMap<string, number> {
  let times: Map<string, number> | null = null;
  for (const event of events) {
    if (event.createdAtMs !== 0n) {
      times ??= new Map();
      times.set(event.cursor.toString(), Number(event.createdAtMs));
    }
  }
  if (times === null) {
    return NONE;
  }
  const known = times;
  return dayStarts(
    items.map(({ key }) => ({ key, time: known.get(key) })),
    first,
  );
}
