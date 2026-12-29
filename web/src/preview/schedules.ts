import { PRIMARY_TITLE, type Bot, type ChatRoom } from "../features/connection";

/**
 * Design preview only: made-up schedules for the draft of ADR 0330, and just
 * enough date arithmetic to sort them and to say when they run. In the app
 * the engine would work out every time, as it does today.
 */

/** Fields as the engine names them, then what only the draft has. */
export interface Schedule {
  readonly id: number;
  readonly kind: "reminder" | "prompt";
  readonly text: string;
  /** The first run as wall time in `zone`, `YYYY-MM-DDTHH:MM`. */
  readonly at: string;
  readonly zone: string;
  readonly repeat:
    "once" | "daily" | "weekdays" | "weekly" | "interval" | "cron";
  /** Only with `interval`. */
  readonly every_seconds: number | null;
  /** Only with `cron`. */
  readonly cron: string | null;
  readonly new_chat: boolean;
  readonly bot: number;
  readonly chat: number;
  readonly paused: boolean;
  /** Newest first. */
  readonly runs: readonly Run[];
}

export type Timing = Pick<
  Schedule,
  "at" | "zone" | "repeat" | "every_seconds" | "cron"
>;

export interface Run {
  readonly id: number;
  readonly time: number;
  readonly outcome: "running" | "done" | "failed" | "waiting";
  /** Whether it opened a chat for itself. */
  readonly new_chat: boolean;
  /** Why it failed or what it waits for. */
  readonly note?: string;
}

const MINUTE = 60_000;
const DAY = 24 * 60 * MINUTE;

export const HERE = Intl.DateTimeFormat().resolvedOptions().timeZone;
/** A zone that is not this device's, to show how that reads. */
const ELSEWHERE = HERE === "Asia/Seoul" ? "Europe/London" : "Asia/Seoul";

export const WEEKDAYS = [
  "Sunday",
  "Monday",
  "Tuesday",
  "Wednesday",
  "Thursday",
  "Friday",
  "Saturday",
] as const;

/* Wall time is handled as the UTC instant that reads the same. */

/** What clocks in `zone` show at `instant`. */
function toWall(instant: number, zone: string): number {
  const shown = new Date(instant).toLocaleString("sv-SE", { timeZone: zone });
  return Date.parse(`${shown.replace(" ", "T")}Z`);
}

function fromWall(wall: number, zone: string): number {
  const guess = wall - (toWall(wall, zone) - wall);
  return guess + (wall - toWall(guess, zone));
}

function parseWall(at: string): number {
  return Date.parse(`${at}:00Z`);
}

/** The instant that is `at` on this device's clock. */
function here(at: string): number {
  return fromWall(parseWall(at), HERE);
}

/** The draft's fixed moment, a Wednesday, so that every group has rows. */
export const NOW = here("2026-12-30T14:10");

/** The date `days` after the draft's today, `YYYY-MM-DD`. */
export function dateIn(days: number): string {
  return new Date(toWall(NOW, HERE) + days * DAY).toISOString().slice(0, 10);
}

/** 0 for Sunday, as in `WEEKDAYS`. */
export function weekdayOf(day: string): number {
  return new Date(parseWall(`${day}T00:00`)).getUTCDay();
}

interface Cron {
  readonly minutes: readonly number[];
  readonly hours: readonly number[];
  readonly days: readonly number[];
  /** `L`: the last day of the month. */
  readonly last: boolean;
  readonly months: readonly number[];
  readonly weekdays: readonly number[];
  readonly anyDay: boolean;
  readonly anyWeekday: boolean;
}

const MONTH_NAMES = "JAN FEB MAR APR MAY JUN JUL AUG SEP OCT NOV DEC".split(
  " ",
);
const DAY_NAMES = "SUN MON TUE WED THU FRI SAT".split(" ");

/** The values one cron field allows, sorted, or null when it is not one. */
function cronField(
  field: string,
  min: number,
  max: number,
  names: readonly string[] = [],
): number[] | null {
  const valueOf = (text: string) => {
    const name = names.indexOf(text.toUpperCase());
    if (name >= 0) return name + min;
    return /^\d+$/u.test(text) ? Number(text) : NaN;
  };
  const values = new Set<number>();
  for (const part of field.split(",")) {
    const [range = "", step, more] = part.split("/");
    const [from = "", to, extra] = range.split("-");
    const low = range === "*" ? min : valueOf(from);
    const high = range === "*" ? max : to === undefined ? low : valueOf(to);
    const by = step === undefined ? 1 : Number(step);
    const valid =
      more === undefined &&
      extra === undefined &&
      (step === undefined || range === "*" || to !== undefined) &&
      low >= min &&
      high <= max &&
      low <= high &&
      Number.isInteger(by) &&
      by >= 1;
    if (!valid) return null;
    for (let value = low; value <= high; value += by) values.add(value);
  }
  return [...values].sort((a, b) => a - b);
}

/** The common part of the engine's syntax: without `#`, `W` and `FRIL`. */
function parseCron(expression: string): Cron | null {
  const [minute, hour, day, month, weekday, more] = expression.split(" ");
  if (
    minute === undefined ||
    hour === undefined ||
    day === undefined ||
    month === undefined ||
    weekday === undefined ||
    more !== undefined
  ) {
    return null;
  }
  const last = day.toUpperCase() === "L";
  const minutes = cronField(minute, 0, 59);
  const hours = cronField(hour, 0, 23);
  const days = last ? [] : cronField(day, 1, 31);
  const months = cronField(month, 1, 12, MONTH_NAMES);
  const weekdays = cronField(weekday, 0, 7, DAY_NAMES);
  if (!minutes || !hours || !days || !months || !weekdays) return null;
  return {
    minutes,
    hours,
    days,
    last,
    months,
    weekdays: [...new Set(weekdays.map((value) => value % 7))].sort(
      (a, b) => a - b,
    ),
    anyDay: day === "*",
    anyWeekday: weekday === "*",
  };
}

function cronDay(cron: Cron, wall: number): boolean {
  const date = new Date(wall);
  if (!cron.months.includes(date.getUTCMonth() + 1)) return false;
  const byDay = cron.last
    ? new Date(wall + DAY).getUTCDate() === 1
    : cron.days.includes(date.getUTCDate());
  const byWeekday = cron.weekdays.includes(date.getUTCDay());
  // With both restricted, either one counts.
  return cron.anyDay || cron.anyWeekday
    ? byDay && byWeekday
    : byDay || byWeekday;
}

/** The first run after the draft's moment; null when there is none. */
export function nextRun(timing: Timing): number | null {
  const { at, zone, repeat, every_seconds, cron: expression } = timing;
  const start = parseWall(at);
  if (repeat === "cron") {
    const cron = parseCron(expression ?? "");
    if (cron === null) return null;
    const today = Math.floor(toWall(NOW, zone) / DAY) * DAY;
    // Four years reach every 29 February.
    for (let day = today; day < today + 1462 * DAY; day += DAY) {
      if (!cronDay(cron, day)) continue;
      for (const hour of cron.hours) {
        for (const minute of cron.minutes) {
          const run = fromWall(day + (hour * 60 + minute) * MINUTE, zone);
          if (run > NOW) return run;
        }
      }
    }
    return null;
  }
  if (Number.isNaN(start)) return null;
  const first = fromWall(start, zone);
  if (first > NOW && repeat !== "weekdays") return first;
  if (repeat === "once") return null;
  if (repeat === "interval") {
    const step = (every_seconds ?? 0) * 1000;
    return step < MINUTE
      ? null
      : first + (Math.floor((NOW - first) / step) + 1) * step;
  }
  for (let wall = start; ; wall += repeat === "weekly" ? 7 * DAY : DAY) {
    const weekday = new Date(wall).getUTCDay();
    if (repeat === "weekdays" && (weekday === 0 || weekday === 6)) continue;
    const run = fromWall(wall, zone);
    if (run > NOW) return run;
  }
}

const clock = new Intl.DateTimeFormat(undefined, {
  hour: "numeric",
  minute: "2-digit",
});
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

/** Whole days from the draft's today to the local day of `time`. */
function daysAway(time: number): number {
  return (
    Math.floor(toWall(time, HERE) / DAY) - Math.floor(toWall(NOW, HERE) / DAY)
  );
}

export const GROUPS = ["Today", "Tomorrow", "This week", "Later"] as const;

/** The group of the list `time` is in; a week ends on Sunday. */
export function groupOf(time: number): (typeof GROUPS)[number] {
  const days = daysAway(time);
  if (days <= 0) return "Today";
  if (days === 1) return "Tomorrow";
  const today = new Date(toWall(NOW, HERE)).getUTCDay();
  return days <= (7 - today) % 7 ? "This week" : "Later";
}

/** When it runs, as briefly as its group allows, or `alone` without one. */
export function briefTime(time: number, alone: boolean): string {
  const group = groupOf(time);
  if (alone && group === "Tomorrow") return `Tomorrow ${clock.format(time)}`;
  if (group === "This week") {
    return `${weekday.format(time)} ${clock.format(time)}`;
  }
  return group === "Later"
    ? `${date.format(time)}, ${clock.format(time)}`
    : clock.format(time);
}

/** A moment by itself, such as "Tomorrow at 09:00". */
export function fullTime(time: number): string {
  const near = new Map([
    [-1, "Yesterday"],
    [0, "Today"],
    [1, "Tomorrow"],
  ]).get(daysAway(time));
  return `${near ?? fullDate.format(time)} at ${clock.format(time)}`;
}

function listed(words: readonly string[]): string {
  return words.length < 2
    ? words.join("")
    : `${words.slice(0, -1).join(", ")} and ${words.at(-1) ?? ""}`;
}

/** A cron expression in words where there are simple ones, else null. */
function cronWords(expression: string): string | null {
  const cron = parseCron(expression);
  if (cron === null) return null;
  const [hour, ...hours] = cron.hours;
  const [minute, ...minutes] = cron.minutes;
  if (
    hour === undefined ||
    minute === undefined ||
    hours.length > 0 ||
    minutes.length > 0 ||
    cron.months.length < 12
  ) {
    return null;
  }
  const time = wallClock.format((hour * 60 + minute) * MINUTE);
  if (cron.last && cron.anyWeekday) {
    return `Last day of the month at ${time}`;
  }
  if (cron.anyDay) {
    const days = cron.weekdays;
    if (days.length === 7) return `Every day at ${time}`;
    return days.join() === "1,2,3,4,5"
      ? `Weekdays at ${time}`
      : `Every ${listed(days.map((day) => WEEKDAYS[day] ?? ""))} at ${time}`;
  }
  const [day, ...days] = cron.days;
  return cron.anyWeekday && day !== undefined && days.length === 0
    ? `Day ${String(day)} of the month at ${time}`
    : null;
}

const UNITS = [
  { seconds: 86_400, name: "day" },
  { seconds: 3600, name: "hour" },
  { seconds: 60, name: "minute" },
] as const;

/** An interval in the largest unit that divides it. */
function interval(seconds: number) {
  const unit = UNITS.find((entry) => seconds % entry.seconds === 0) ?? UNITS[2];
  return { count: seconds / unit.seconds, ...unit };
}

/** The place a zone is named after. */
export function zonePlace(zone: string): string {
  return (zone.split("/").at(-1) ?? zone).replaceAll("_", " ");
}

/** The repeat rule in words, with its zone only where that is another one. */
export function ruleWords(timing: Timing): string {
  const { at, zone, repeat, every_seconds, cron } = timing;
  if (repeat === "interval") {
    const { count, name } = interval(every_seconds ?? 60);
    return count === 1 ? `Every ${name}` : `Every ${String(count)} ${name}s`;
  }
  const start = parseWall(at);
  const time = Number.isNaN(start) ? "" : wallClock.format(start);
  const place = zone === HERE ? "" : ` in ${zonePlace(zone)}`;
  const words = {
    once: () => `Once on ${wallDate.format(start)} at ${time}`,
    daily: () => `Every day at ${time}`,
    weekdays: () => `Weekdays at ${time}`,
    weekly: () =>
      `Every ${WEEKDAYS[new Date(start).getUTCDay()] ?? ""} at ${time}`,
    cron: () => cronWords(cron ?? "") ?? `Cron ${cron ?? ""}`,
  }[repeat]();
  return words + place;
}

/** What the chat list calls a chat: its bot and, if it has one, its title. */
export function chatLabel(chat: ChatRoom, bots: readonly Bot[]): string {
  if (chat.members.length > 1) return chat.title;
  const name = bots.find(({ id }) => id === chat.botId)?.name ?? "Unknown bot";
  return chat.title === PRIMARY_TITLE ? name : `${name} · ${chat.title}`;
}

export function firstLine(text: string): string {
  return text.trim().split("\n", 1)[0] ?? "";
}

/** The title of the chat a run opened (ADR 0329). */
export function runTitle({ text }: Schedule, run: Run): string {
  const due = new Date(toWall(run.time, HERE)).toISOString();
  return `${firstLine(text).slice(0, 48)} · ${due.slice(5, 16).replace("T", " ")}`;
}

type RunFixture = readonly [at: string, outcome: Run["outcome"], note?: string];

function fixture(
  id: number,
  bot: number,
  chat: number,
  text: string,
  timing: Partial<Timing> & Pick<Timing, "repeat">,
  runs: readonly RunFixture[],
  more: Partial<Pick<Schedule, "kind" | "new_chat" | "paused">> = {},
): Schedule {
  return {
    id,
    bot,
    chat,
    text,
    kind: "prompt",
    at: "2026-12-14T09:00",
    zone: HERE,
    every_seconds: null,
    cron: null,
    new_chat: false,
    paused: false,
    ...timing,
    ...more,
    runs: runs.map(([at, outcome, note], index) => ({
      id: index,
      time: here(at),
      outcome,
      new_chat: more.new_chat === true,
      ...(note === undefined ? {} : { note }),
    })),
  };
}

/** The schedule whose last run failed, and the paused one. */
export const FAILED_ID = 3;
export const PAUSED_ID = 10;
/** The group chat whose details the draft shows, and a schedule of it. */
export const CHAT_ID = 14;
export const CHAT_SCHEDULE_ID = 2;

/** Bots and chats are those of `fixtures.ts`. */
export const SCHEDULES: readonly Schedule[] = [
  fixture(
    1,
    1,
    7,
    "Check disk usage on the backup host and tell me if anything is above 80%.",
    { repeat: "interval", every_seconds: 1800, at: "2026-12-14T00:00" },
    [
      ["2026-12-30T14:00", "done"],
      ["2026-12-30T13:30", "done"],
      ["2026-12-30T13:00", "done"],
    ],
  ),
  fixture(
    CHAT_SCHEDULE_ID,
    1,
    CHAT_ID,
    "Write the standup for today.\n\n- What changed since yesterday\n- What is blocked, and by whom\n- What needs a decision",
    { repeat: "weekdays" },
    [
      ["2026-12-30T09:00", "done"],
      ["2026-12-29T09:00", "done"],
      ["2026-12-28T09:00", "done"],
    ],
  ),
  fixture(
    FAILED_ID,
    4,
    12,
    "Open the launch page and check that every link and form works.",
    { repeat: "daily", at: "2026-12-14T18:00" },
    [
      ["2026-12-29T18:00", "failed", "AI sign-in expired"],
      ["2026-12-28T18:00", "done"],
      ["2026-12-27T18:00", "done"],
    ],
    { new_chat: true },
  ),
  fixture(
    4,
    2,
    13,
    "Check whether the release date is confirmed. If not, ask Juniper.",
    { repeat: "once", at: "2026-12-30T16:30" },
    [],
    { kind: "reminder" },
  ),
  fixture(
    5,
    5,
    17,
    "Draft the newsletter from this week's notes and send it to the review list.",
    { repeat: "weekly", at: "2026-12-18T10:00" },
    [
      ["2026-12-25T10:00", "waiting", "Wants to send an email"],
      ["2026-12-18T10:00", "done"],
    ],
    { new_chat: true },
  ),
  fixture(
    6,
    3,
    3,
    "Collect this month's invoices and list the missing ones.",
    { repeat: "cron", cron: "0 18 L * *" },
    [["2026-11-30T18:00", "done"]],
  ),
  fixture(
    7,
    1,
    9,
    "Summarize my open tasks.",
    { repeat: "cron", cron: "0 9 * * MON,WED,FRI" },
    [
      ["2026-12-30T09:00", "done"],
      ["2026-12-28T09:00", "done"],
    ],
  ),
  fixture(
    8,
    3,
    3,
    "Rotate the access logs and note how much space that freed.",
    { repeat: "cron", cron: "15 8 15 */3 *" },
    [["2026-10-15T08:15", "done"]],
  ),
  fixture(
    9,
    6,
    16,
    "Send the hours of last week to accounting.",
    { repeat: "weekly", at: "2026-12-14T09:00", zone: ELSEWHERE },
    [],
    { kind: "reminder" },
  ),
  fixture(
    PAUSED_ID,
    2,
    2,
    "Read the overnight feedback and sort it into bugs and wishes.",
    { repeat: "weekdays", at: "2026-12-14T08:30" },
    [
      ["2026-12-23T08:30", "done"],
      ["2026-12-22T08:30", "done"],
    ],
    { new_chat: true, paused: true },
  ),
  fixture(
    11,
    5,
    5,
    "오늘 읽을 만한 기사 세 개를 골라 짧게 요약해 줘.",
    { repeat: "daily", at: "2026-12-14T07:00" },
    [["2026-12-30T07:00", "done"]],
  ),
];
