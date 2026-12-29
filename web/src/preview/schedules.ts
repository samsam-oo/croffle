import type { Run, Schedule, Timing } from "../features/schedules/api";
import { lastCursor } from "./fixtures";

/**
 * Design preview only: made-up schedules, as `/api/schedules` answers them.
 * Changes stay until the frame reloads. Times are this device's, whatever the
 * zone, and only as good as a preview needs. A run asked for starts after two
 * seconds and ends after ten more.
 */

type Rule = Pick<Schedule, "repeat" | "every_seconds" | "cron" | "zone"> & {
  readonly time: string;
  /** The days it runs on. */
  readonly on: (day: Date) => boolean;
};

const HERE = Intl.DateTimeFormat().resolvedOptions().timeZone;
/** A zone that is not this device's, to show how that reads. */
const ELSEWHERE = HERE === "Asia/Seoul" ? "Europe/London" : "Asia/Seoul";
const STARTS_MS = 2000;
const ENDS_MS = 12_000;
/** Read once, before the app cleans the address; see `schedules`. */
const START = new URLSearchParams(window.location.search).get("schedules");
/** The chat of a Discord channel, which is in no chat list. */
const DISCORD = 9001;

const rule = (
  repeat: Schedule["repeat"],
  time: string,
  on: Rule["on"] = () => true,
  more: Partial<Rule> = {},
): Rule => ({
  repeat,
  time,
  on,
  zone: HERE,
  every_seconds: null,
  cron: null,
  ...more,
});
const cron = (cron: string, time: string, on: Rule["on"]) =>
  rule("cron", time, on, { cron });
const onDays =
  (...days: readonly number[]) =>
  (day: Date) =>
    days.includes(day.getDay());
const isLastOfMonth = (day: Date) =>
  new Date(day.getFullYear(), day.getMonth(), day.getDate() + 1).getDate() ===
  1;

/** The first time of `rule` after now, or the last ones before it. */
function occurrences({ time, on }: Rule, step: 1 | -1, count: number) {
  const now = new Date();
  const [hour = 0, minute = 0] = time.split(":").map(Number);
  const found: number[] = [];
  for (let days = 0; found.length < count && days < 400; days += 1) {
    const day = new Date(
      now.getFullYear(),
      now.getMonth(),
      now.getDate() + step * days,
      hour,
      minute,
    );
    if (on(day) && (day.getTime() - now.getTime()) * step > 0) {
      found.push(day.getTime());
    }
  }
  return found;
}

function dueOf(rule: Rule): number {
  if (rule.repeat === "interval") {
    const step = (rule.every_seconds ?? 60) * 1000;
    return (Math.floor(Date.now() / step) + 1) * step;
  }
  return occurrences(rule, 1, 1)[0] ?? Date.now();
}

const wall = (time: number) =>
  new Date(time).toLocaleString("sv-SE").replace(" ", "T");

interface Kept {
  schedule: Schedule;
  runs: readonly Run[];
  /** When Run now was pressed for the newest run. */
  asked: number | null;
}

let nextId = 1;

function make(
  bot_id: number,
  session_id: number,
  text: string,
  when: Rule,
  outcomes: readonly (Run["outcome"] | `failed:${string}`)[],
  more: Partial<Schedule> = {},
): Kept {
  const id = nextId++;
  const due = dueOf(when);
  const past =
    when.repeat === "interval"
      ? outcomes.map(
          (_, at) => due - (at + 1) * (when.every_seconds ?? 0) * 1e3,
        )
      : occurrences(when, -1, outcomes.length);
  const runs = outcomes.flatMap((entry, at): Run[] => {
    const time = past[at];
    if (time === undefined) return [];
    const [outcome, fault = ""] = entry.split(":");
    return [
      {
        id: id * 100 - at,
        at_ms: time,
        session_id,
        cursor: lastCursor(session_id),
        outcome: outcome as Run["outcome"],
        fault,
        manual: false,
      },
    ];
  });
  const { repeat, every_seconds, cron, zone } = when;
  return {
    runs,
    asked: null,
    schedule: {
      id,
      kind: "prompt",
      text,
      at: wall(due),
      zone,
      repeat,
      every_seconds,
      cron,
      new_chat: false,
      bot_id,
      session_id,
      channel: null,
      due_at_ms: due,
      paused: false,
      requested: false,
      revision: 1,
      last_run: null,
      ...more,
    },
  };
}

/** Bots and chats are those of `fixtures.ts`. */
function fixtures(): Kept[] {
  const later = new Date(Date.now() + 140 * 60_000);
  return [
    make(
      1,
      7,
      "Check disk usage on the backup host and tell me if anything is above 80%.",
      rule("interval", "", undefined, { every_seconds: 1800 }),
      ["done", "done", "done"],
    ),
    make(
      1,
      14,
      "Write the standup for today.\n\n- What changed since yesterday\n- What is blocked, and by whom\n- What needs a decision",
      rule("weekdays", "09:00", onDays(1, 2, 3, 4, 5)),
      ["done", "done", "stopped"],
    ),
    make(
      4,
      12,
      "Open the launch page and check that every link and form works.",
      rule("daily", "18:00"),
      ["failed:unauthorized", "done", "done"],
      { new_chat: true },
    ),
    make(
      2,
      13,
      "Check whether the release date is confirmed. If not, ask Juniper.",
      rule(
        "once",
        wall(later.getTime()).slice(11, 16),
        (day) => day.getDate() === later.getDate(),
      ),
      [],
      { kind: "reminder" },
    ),
    make(
      5,
      17,
      "Draft the newsletter from this week's notes and send it to the review list.",
      rule("weekly", "10:00", onDays(5)),
      ["waiting", "done"],
      { new_chat: true },
    ),
    make(
      3,
      3,
      "Collect this month's invoices and list the missing ones.",
      cron("0 18 L * *", "18:00", isLastOfMonth),
      ["done"],
    ),
    make(
      1,
      9,
      "Summarize my open tasks.",
      cron("0 9 * * MON,WED,FRI", "09:00", onDays(1, 3, 5)),
      ["done", "done"],
    ),
    make(
      3,
      3,
      "Rotate the access logs and note how much space that freed.",
      cron(
        "15 8 15 */3 *",
        "08:15",
        (day) => day.getDate() === 15 && day.getMonth() % 3 === 0,
      ),
      ["done"],
    ),
    make(
      6,
      16,
      "Send the hours of last week to accounting.",
      rule("weekly", "09:00", onDays(1), { zone: ELSEWHERE }),
      [],
      { kind: "reminder" },
    ),
    make(
      2,
      2,
      "Read the overnight feedback and sort it into bugs and wishes.",
      rule("weekdays", "08:30", onDays(1, 2, 3, 4, 5)),
      ["done", "done"],
      { new_chat: true, paused: true },
    ),
    make(
      5,
      5,
      "오늘 읽을 만한 기사 세 개를 골라 짧게 요약해 줘.",
      rule("daily", "07:00"),
      ["done"],
    ),
    make(
      2,
      DISCORD,
      "Collect the questions of the week that nobody answered.",
      rule("weekly", "16:00", onDays(4)),
      ["done"],
      { channel: { provider: "discord", name: "#support" } },
    ),
  ];
}

let kept: Kept[] | null = null;

function answer({ schedule, runs, asked }: Kept): Schedule {
  const since = asked === null ? Infinity : Date.now() - asked;
  return {
    ...schedule,
    requested: since < STARTS_MS,
    last_run: runsOf({ schedule, runs, asked })[0] ?? null,
  };
}

function runsOf({ runs, asked }: Kept): readonly Run[] {
  const since = asked === null ? Infinity : Date.now() - asked;
  return runs
    .map((run, at) =>
      at === 0 && since < ENDS_MS
        ? { ...run, outcome: "running" as const }
        : run,
    )
    .slice(since < STARTS_MS ? 1 : 0);
}

function ruleOf(timing: Timing): Rule {
  const { repeat, zone } = timing;
  switch (repeat) {
    case "once": {
      const [date = "", time = ""] = timing.at.split("T");
      return rule(repeat, time, (day) => wall(day.getTime()).startsWith(date), {
        zone,
      });
    }
    case "weekly":
      return rule(repeat, timing.time, onDays(timing.weekday % 7), { zone });
    case "weekdays":
      return rule(repeat, timing.time, onDays(1, 2, 3, 4, 5), { zone });
    case "daily":
      return rule(repeat, timing.time, undefined, { zone });
  }
}

type Change = {
  readonly id: number;
  readonly bot_id: number;
  readonly session_id: number;
  readonly text?: string;
  readonly timing?: Timing;
  readonly new_chat?: boolean;
  readonly revision?: number;
} & {
  readonly op:
    "create" | "update" | "pause" | "resume" | "run" | "cancel" | "runs";
};

/**
 * Answers `/api/schedules`; undefined for what the preview refuses. The query
 * `schedules=empty` starts without any, and `schedules=failed` never loads.
 */
export function schedules(
  method: string,
  body: BodyInit | null | undefined,
): unknown {
  if (START === "failed") return undefined;
  kept ??= START === "empty" ? [] : fixtures();
  if (method === "GET") return { schedules: kept.map(answer) };
  if (typeof body !== "string") return undefined;
  const change = JSON.parse(body) as Change;
  if (change.op === "create") {
    if (change.timing === undefined) return undefined;
    const made = make(
      change.bot_id,
      change.session_id,
      change.text ?? "",
      ruleOf(change.timing),
      [],
      { new_chat: change.new_chat === true },
    );
    kept.push(made);
    return answer(made);
  }
  const found = kept.find(({ schedule }) => schedule.id === change.id);
  if (found === undefined) return undefined;
  const { schedule } = found;
  switch (change.op) {
    case "runs":
      return { runs: runsOf(found) };
    case "cancel":
      kept = kept.filter((entry) => entry !== found);
      return { id: change.id, cancelled: true };
    case "run":
      found.asked = Date.now();
      found.runs = [
        {
          id: (found.runs[0]?.id ?? change.id * 100) + 1,
          at_ms: Date.now() + STARTS_MS,
          session_id: schedule.session_id,
          cursor: lastCursor(schedule.session_id),
          outcome: "done",
          fault: "",
          manual: true,
        },
        ...found.runs,
      ];
      break;
    case "pause":
    case "resume":
      found.schedule = { ...schedule, paused: change.op === "pause" };
      break;
    case "update": {
      const next = change.timing && ruleOf(change.timing);
      const due = next === undefined ? schedule.due_at_ms : dueOf(next);
      found.schedule = {
        ...schedule,
        ...(next && {
          repeat: next.repeat,
          zone: next.zone,
          every_seconds: null,
          cron: null,
          due_at_ms: due,
          at: wall(due),
        }),
        text: change.text ?? schedule.text,
        new_chat: change.new_chat ?? schedule.new_chat,
        revision: schedule.revision + 1,
      };
    }
  }
  return answer(found);
}
