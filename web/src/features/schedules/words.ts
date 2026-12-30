/** What the app says about when a schedule runs, and in what order. */
import { dateFormat, t, type PlainKey } from "../../i18n";
import type { Schedule } from "./api";

/** This device's time zone. */
export const HERE = Intl.DateTimeFormat().resolvedOptions().timeZone;

const DAY_MS = 86_400_000;

/** The ISO weekdays, 1 for Monday. */
export const WEEKDAYS = [1, 2, 3, 4, 5, 6, 7] as const;

/** From Monday, what each is called among several. */
const LISTED = [
  "schedules.listed.monday",
  "schedules.listed.tuesday",
  "schedules.listed.wednesday",
  "schedules.listed.thursday",
  "schedules.listed.friday",
  "schedules.listed.saturday",
  "schedules.listed.sunday",
] as const satisfies readonly PlainKey[];

const clock = dateFormat({ hour: "numeric", minute: "2-digit" });
const weekday = dateFormat({ weekday: "short" });
const date = dateFormat({ month: "short", day: "numeric" });
const fullDate = dateFormat({
  weekday: "short",
  month: "short",
  day: "numeric",
});
/* Local times of a schedule's zone, read as if they were UTC. */
const wallClock = dateFormat({
  hour: "numeric",
  minute: "2-digit",
  timeZone: "UTC",
});
const wallDate = dateFormat({
  month: "short",
  day: "numeric",
  timeZone: "UTC",
});
const wallWeekday = dateFormat({ weekday: "long", timeZone: "UTC" });

/** The name of an ISO weekday by itself, such as "Monday". */
export function weekdayName(day: number): string {
  // January 2024 began on a Monday.
  return wallWeekday(Date.UTC(2024, 0, day));
}

/** Counts this device's days, also over a change to daylight saving time. */
function dayOf(time: number): number {
  const at = new Date(time);
  return Date.UTC(at.getFullYear(), at.getMonth(), at.getDate()) / DAY_MS;
}

const GROUPS = [
  { id: "today", title: "schedules.group.today" },
  { id: "tomorrow", title: "schedules.group.tomorrow" },
  { id: "week", title: "schedules.group.week" },
  { id: "later", title: "schedules.group.later" },
  { id: "paused", title: "schedules.paused" },
] as const satisfies readonly { id: string; title: PlainKey }[];

/** The part of the list a due time is in. A week ends on Sunday. */
function groupOf(time: number, now: number): (typeof GROUPS)[number]["id"] {
  const days = dayOf(time) - dayOf(now);
  // Overdue while its chat is busy or the engine was off.
  if (days <= 0) return "today";
  if (days === 1) return "tomorrow";
  return days <= (7 - new Date(now).getDay()) % 7 ? "week" : "later";
}

/** The parts of the list that are not empty, each soonest first. */
export function grouped(schedules: readonly Schedule[], now: number) {
  const sorted = schedules.toSorted(
    (a, b) => a.due_at_ms - b.due_at_ms || a.id - b.id,
  );
  return GROUPS.map(({ id, title }) => ({
    id,
    title: t(title),
    members: sorted.filter(
      ({ paused, due_at_ms }) =>
        (paused ? "paused" : groupOf(due_at_ms, now)) === id,
    ),
  })).filter(({ members }) => members.length > 0);
}

/** A due time as briefly as its group allows, or `alone` without one. */
export function briefTime(time: number, now: number, alone: boolean): string {
  const at = clock(time);
  switch (groupOf(time, now)) {
    case "tomorrow":
      return alone ? t("schedules.brief.tomorrow", { time: at }) : at;
    case "week":
      return t("schedules.brief.week", { day: weekday(time), time: at });
    case "later":
      return t("schedules.brief.later", { day: date(time), time: at });
    default:
      return at;
  }
}

/** A moment by itself, such as "Tomorrow at 09:00". */
export function fullTime(time: number, now: number): string {
  const at = clock(time);
  switch (dayOf(time) - dayOf(now)) {
    case -1:
      return t("schedules.time.yesterday", { time: at });
    case 0:
      return t("schedules.time.today", { time: at });
    case 1:
      return t("schedules.time.tomorrow", { time: at });
    default:
      return t("schedules.time.day", { day: fullDate(time), time: at });
  }
}

/** One or more ISO weekdays, such as "Monday, Wednesday and Friday". */
function weekdayWords(days: readonly number[]): string {
  const [first = 0, ...others] = days;
  if (others.length === 0) return weekdayName(first);
  const names = LISTED.filter((_, index) => days.includes(index + 1)).map(
    (name) => t(name),
  );
  return t("schedules.listed", {
    days: names.slice(0, -1).join(", "),
    last: names.at(-1) ?? "",
  });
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
  const time = wallClock(Date.UTC(2000, 0, 1, +hour, +minute));
  if (day === "*") {
    if (week === "*") return t("schedules.rule.daily", { time });
    const days = cronWeekdays(week);
    if (days === null) return null;
    if (days.length === 7) return t("schedules.rule.daily", { time });
    if (days.join() === "1,2,3,4,5") {
      return t("schedules.rule.weekdays", { time });
    }
    return t("schedules.rule.weekly", { day: weekdayWords(days), time });
  }
  if (week !== "*") return null;
  if (day.toUpperCase() === "L") return t("schedules.rule.monthEnd", { time });
  return /^\d{1,2}$/.test(day)
    ? t("schedules.rule.monthly", { day, time })
    : null;
}

/** An interval in the largest unit that divides it. */
function intervalWords(seconds: number): string {
  const [size, rule] = (
    [
      [86_400, "schedules.rule.days"],
      [3600, "schedules.rule.hours"],
      [60, "schedules.rule.minutes"],
    ] as const
  ).find(([unit]) => seconds % unit === 0) ?? [1, "schedules.rule.seconds"];
  const count = seconds / size;
  return t(rule, { count, times: String(count) });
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
  const time = wallClock(start);
  const words = {
    once: () => t("schedules.rule.once", { day: wallDate(start), time }),
    daily: () => t("schedules.rule.daily", { time }),
    weekdays: () => t("schedules.rule.weekdays", { time }),
    weekly: () =>
      t("schedules.rule.weekly", { day: weekdayName(weekdayOf(at)), time }),
    cron: () =>
      cronWords(cron ?? "") ??
      t("schedules.rule.cron", { expression: cron ?? "" }),
  }[repeat]();
  return zone === HERE
    ? words
    : t("schedules.rule.zone", { rule: words, place: zonePlace(zone) });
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
