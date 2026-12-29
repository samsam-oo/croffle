import { describe, expect, it } from "vitest";

import type { Schedule } from "./api";
import { briefTime, fullTime, grouped, HERE, ruleWords } from "./words";

/** 09:00 as this device's locale writes it, in words that name a time. */
const NINE = new Intl.DateTimeFormat(undefined, {
  hour: "numeric",
  minute: "2-digit",
}).format(new Date(2026, 0, 1, 9));

function words(rule: Partial<Schedule>): string {
  return ruleWords({
    at: "2026-12-30T09:00:00",
    zone: HERE,
    repeat: "daily",
    every_seconds: null,
    cron: null,
    ...rule,
  });
}

describe("rules in words", () => {
  it.each<[Partial<Schedule>, string]>([
    [{ repeat: "daily" }, `Every day at ${NINE}`],
    [{ repeat: "weekdays" }, `Weekdays at ${NINE}`],
    [{ repeat: "weekly" }, `Every Wednesday at ${NINE}`],
    [
      { repeat: "weekly", at: "2027-01-03T09:00:00" },
      `Every Sunday at ${NINE}`,
    ],
    [{ zone: "America/New_York" }, `Every day at ${NINE} in New York`],
    [{ repeat: "interval", every_seconds: 60 }, "Every minute"],
    [{ repeat: "interval", every_seconds: 5400 }, "Every 90 minutes"],
    [{ repeat: "interval", every_seconds: 7200 }, "Every 2 hours"],
    [{ repeat: "interval", every_seconds: 172_800 }, "Every 2 days"],
    [{ repeat: "interval", every_seconds: 90 }, "Every 90 seconds"],
  ])("%j", (rule, expected) => {
    expect(words(rule)).toBe(expected);
  });

  it.each<[string, string]>([
    ["0 9 * * *", `Every day at ${NINE}`],
    ["0 9 * * 0-6", `Every day at ${NINE}`],
    ["0 9 * * mon-fri", `Weekdays at ${NINE}`],
    ["0 9 * * MON,WED,FRI", `Every Monday, Wednesday and Friday at ${NINE}`],
    ["0 9 * * 0,7", `Every Sunday at ${NINE}`],
    ["0 9 L * *", `Last day of the month at ${NINE}`],
    ["0 9 15 * *", `Day 15 of the month at ${NINE}`],
    // No simple words: shown as it is.
    ...[
      "*/30 9 * * *",
      "0 9,18 * * *",
      "0 9 15 */3 *",
      "0 9 1 * MON",
      "0 9 * * MON#2",
      "0 9 * * */2",
      "0 9 15W * *",
    ].map((cron): [string, string] => [cron, `Cron ${cron}`]),
  ])("cron %s", (cron, expected) => {
    expect(words({ repeat: "cron", cron })).toBe(expected);
  });
});

describe("the parts of the list", () => {
  // A Wednesday.
  const now = new Date(2026, 11, 30, 14, 10).getTime();
  const at = (day: number, hour = 9, minute = 0) =>
    new Date(2026, 11, day, hour, minute).getTime();
  const schedule = (id: number, due_at_ms: number, paused = false) =>
    ({ id, due_at_ms, paused }) as Schedule;

  it("sorts by due time, with overdue ones today and paused ones last", () => {
    const parts = grouped(
      [
        schedule(1, at(35)), // Monday
        schedule(2, at(34, 23)), // Sunday
        schedule(3, at(30, 18), true),
        schedule(4, at(31, 0)),
        schedule(5, at(30, 18)),
        schedule(6, at(29)),
        schedule(7, at(32)),
      ],
      now,
    );
    expect(
      parts.map(({ title, members }) => [title, members.map(({ id }) => id)]),
    ).toEqual([
      ["Today", [6, 5]],
      ["Tomorrow", [4]],
      ["This week", [7, 2]],
      ["Later", [1]],
      ["Paused", [3]],
    ]);
  });

  it("says a time as briefly as its place allows", () => {
    expect(briefTime(at(31), now, false)).toBe(NINE);
    expect(briefTime(at(31), now, true)).toBe(`Tomorrow ${NINE}`);
    expect(briefTime(at(32), now, false)).toBe(`Fri ${NINE}`);
    expect(fullTime(at(29), now)).toBe(`Yesterday at ${NINE}`);
    expect(fullTime(at(30), now)).toBe(`Today at ${NINE}`);
  });
});
