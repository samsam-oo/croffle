import type { ChatEvent } from "../connection";
import type { Item } from "./timeline";

const NONE: ReadonlyMap<string, number> = new Map();

/** Key of the date shown above entry `key`, apart from every entry key. */
export function dayKey(key: string): string {
  return `day:${key}`;
}

/**
 * Where a new local calendar day starts among the shown `items`: the key of
 * each entry that opens one, mapped to its time in milliseconds. Each entry
 * takes the time of its event in `events`, the one whose cursor is its key;
 * an event logged without a time (0) dates nothing. The first dated entry
 * opens no day, and days only move forward: an entry placed below a later
 * one, such as a reply waiting below its tool call, stays in that day.
 */
export function dayBreaks(
  items: readonly Item[],
  events: readonly ChatEvent[],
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
  const breaks = new Map<string, number>();
  // When the day of the latest dated entry ends, local midnight; null before one.
  let end: number | null = null;
  for (const item of items) {
    const time = times.get(item.key);
    if (time === undefined || (end !== null && time < end)) {
      continue;
    }
    if (end !== null) {
      breaks.set(item.key, time);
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
