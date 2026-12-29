/** What the app says about when a schedule runs, and in what order. */
import type { Schedule } from "./api";

/** This device's time zone. */
export const HERE = Intl.DateTimeFormat().resolvedOptions().timeZone;

const DAY_MS = 86_400_000;

/** By ISO number, 1 for Monday. */
export const WEEKDAYS = [
  [1, "Monday"],
  [2, "Tuesday"],
  [3, "Wednesday"],
  [4, "Thursday"],
  [5, "Friday"],
  [6, "Saturday"],
  [7, "Sunday"],
] as const;

const weekdayNames: ReadonlyMap<number, string> = new Map(WEEKDAYS);

const clock = new Intl.DateTimeFormat(undefined, {
  hour: "numeric",
  minute: "2-digit",
});
const weekday = new Intl.DateTimeFormat(undefined, { weekday: "short" });
const date = new Intl.DateTimeFormat(undefined, {
  month: "short",
  day: "numeric",
});
const fullDate = new Intl.DateTimeFormat(undefined, {
  weekday: "short",
  month: "short",
  day: "numeric",
});
/* Local times of a schedule's zone, read as if they were UTC. */
const wallClock = new Intl.DateTimeFormat(undefined, {
  hour: "numeric",
  minute: "2-digit",
  timeZone: "UTC",
});
const wallDate = new Intl.DateTimeFormat(undefined, {
  month: "short",
  day: "numeric",
  timeZone: "UTC",
});

/** Counts this device's days, also over a change to daylight saving time. */
function dayOf(time: number): number {
  const at = new Date(time);
  return Date.UTC(at.getFullYear(), at.getMonth(), at.getDate()) / DAY_MS;
}

export const GROUPS = [
  "Today",
  "Tomorrow",
  "This week",
  "Later",
  "Paused",
] as const;

/** The part of the list a due time is in. A week ends on Sunday. */
function groupOf(time: number, now: number): (typeof GROUPS)[number] {
  const days = dayOf(time) - dayOf(now);
  // Overdue while its chat is busy or the engine was off.
  if (days <= 0) return "Today";
  if (days === 1) return "Tomorrow";
  return days <= (7 - new Date(now).getDay()) % 7 ? "This week" : "Later";
}

/** The parts of the list that are not empty, each soonest first. */
export function grouped(schedules: readonly Schedule[], now: number) {
  const sorted = schedules.toSorted(
    (a, b) => a.due_at_ms - b.due_at_ms || a.id - b.id,
  );
  return GROUPS.map((title) => ({
    title,
    members: sorted.filter(
      ({ paused, due_at_ms }) =>
        (paused ? "Paused" : groupOf(due_at_ms, now)) === title,
    ),
  })).filter(({ members }) => members.length > 0);
}

/** A due time as briefly as its group allows, or `alone` without one. */
export function briefTime(time: number, now: number, alone: boolean): string {
  const at = clock.format(time);
  switch (groupOf(time, now)) {
    case "Tomorrow":
      return alone ? `Tomorrow ${at}` : at;
    case "This week":
      return `${weekday.format(time)} ${at}`;
    case "Later":
      return `${date.format(time)}, ${at}`;
    default:
      return at;
  }
}

/** A moment by itself, such as "Tomorrow at 09:00". */
export function fullTime(time: number, now: number): string {
  const near = new Map([
    [-1, "Yesterday"],
    [0, "Today"],
    [1, "Tomorrow"],
  ]).get(dayOf(time) - dayOf(now));
  return `${near ?? fullDate.format(time)} at ${clock.format(time)}`;
}

function listed(words: readonly string[]): string {
  return words.length < 2
    ? words.join("")
    : `${words.slice(0, -1).join(", ")} and ${words.at(-1) ?? ""}`;
}

const CRON_DAYS = "SUN MON TUE WED THU FRI SAT".split(" ");

function cronDay(name: string): number {
  const at = CRON_DAYS.indexOf(name.toUpperCase());
  if (at >= 0) return at;
  return /^[0-7]$/.test(name) ? Number(name) : NaN;
}

/** The ISO weekdays of lists and ranges such as `MON-FRI`, else null. */
function cronWeekdays(field: string): readonly number[] | null {
  const days = new Set<number>();
  for (const part of field.split(",")) {
    const [from = "", to = from, more] = part.split("-");
    const first = cronDay(from);
    const last = cronDay(to);
    if (more !== undefined || !(first <= last)) return null;
    // 0 and 7 are both Sunday.
    for (let day = first; day <= last; day += 1) days.add(day === 0 ? 7 : day);
  }
  return [...days].sort((a, b) => a - b);
}

/** A cron expression in words where there are simple ones, else null. */
function cronWords(expression: string): string | null {
  const [minute = "", hour = "", day = "", month, week = "", more] =
    expression.split(" ");
  if (
    !/^\d{1,2}$/.test(minute) ||
    !/^\d{1,2}$/.test(hour) ||
    month !== "*" ||
    more !== undefined
  ) {
    return null;
  }
  const time = wallClock.format(Date.UTC(2000, 0, 1, +hour, +minute));
  if (day === "*") {
    if (week === "*") return `Every day at ${time}`;
    const days = cronWeekdays(week);
    if (days === null) return null;
    if (days.length === 7) return `Every day at ${time}`;
    if (days.join() === "1,2,3,4,5") return `Weekdays at ${time}`;
    return `Every ${listed(days.map((at) => weekdayNames.get(at) ?? ""))} at ${time}`;
  }
  if (week !== "*") return null;
  if (day.toUpperCase() === "L") return `Last day of the month at ${time}`;
  return /^\d{1,2}$/.test(day) ? `Day ${day} of the month at ${time}` : null;
}

/** An interval in the largest unit that divides it. */
function intervalWords(seconds: number): string {
  const [size, name] = (
    [
      [86_400, "day"],
      [3600, "hour"],
      [60, "minute"],
    ] as const
  ).find(([unit]) => seconds % unit === 0) ?? [1, "second"];
  const times = seconds / size;
  return times === 1 ? `Every ${name}` : `Every ${String(times)} ${name}s`;
}

/** The place a time zone is named after. */
export function zonePlace(zone: string): string {
  return (zone.split("/").at(-1) ?? zone).replaceAll("_", " ");
}

/** The ISO weekday of the local time `at`. */
export function weekdayOf(at: string): number {
  return new Date(`${at.slice(0, 10)}T00:00:00Z`).getUTCDay() || 7;
}

/** The rule in words, with its time zone only where that is another one. */
export function ruleWords(
  rule: Pick<Schedule, "at" | "zone" | "repeat" | "every_seconds" | "cron">,
): string {
  const { at, zone, repeat, every_seconds, cron } = rule;
  if (repeat === "interval") return intervalWords(every_seconds ?? 0);
  const start = Date.parse(`${at}Z`);
  const time = wallClock.format(start);
  const words = {
    once: () => `Once on ${wallDate.format(start)} at ${time}`,
    daily: () => `Every day at ${time}`,
    weekdays: () => `Weekdays at ${time}`,
    weekly: () => `Every ${weekdayNames.get(weekdayOf(at)) ?? ""} at ${time}`,
    cron: () => cronWords(cron ?? "") ?? `Cron ${cron ?? ""}`,
  }[repeat]();
  return zone === HERE ? words : `${words} in ${zonePlace(zone)}`;
}

/** The date tomorrow on this device, `YYYY-MM-DD`. */
export function tomorrow(): string {
  const day = new Date();
  day.setDate(day.getDate() + 1);
  return day.toLocaleDateString("sv-SE");
}

/** What clocks in `zone` show now, spelled as a schedule's `at`. */
export function wallNow(zone: string): string {
  try {
    return new Date()
      .toLocaleString("sv-SE", { timeZone: zone })
      .replace(" ", "T");
  } catch {
    // The engine may know a zone this browser does not. It then decides.
    return "";
  }
}

export function firstLine(text: string): string {
  return text.trim().split("\n", 1)[0] ?? "";
}
