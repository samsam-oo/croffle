import { describe, expect, it, vi } from "vitest";

import { answered, ran } from "../../test/schedules";
import {
  createSchedule,
  deleteSchedule,
  getRuns,
  getSchedules,
  updateSchedule,
} from "./api";

function answer(value: unknown) {
  const fetched = vi.fn<(path: string, init: RequestInit) => Promise<Response>>(
    () => Promise.resolve(Response.json(value)),
  );
  vi.stubGlobal("fetch", fetched);
  return () =>
    fetched.mock.calls.map(([path, { method, body }]) => [
      method,
      path,
      typeof body === "string" ? (JSON.parse(body) as unknown) : null,
    ]);
}

describe("reading schedules", () => {
  it("takes what the engine answers and leaves out what the app does not use", async () => {
    const calls = answer({
      schedules: [
        answered(),
        answered({
          id: 8,
          repeat: "cron",
          cron: "0 9 * * MON",
          channel: { provider: "discord", name: "Team" },
          last_run: ran({ outcome: "failed", fault: "unauthorized" }),
        }),
        answered({ id: 9, repeat: "interval", every_seconds: 1800 }),
      ],
    });
    const [daily, cron, interval] = await getSchedules("key");
    expect(calls()).toEqual([["GET", "/api/schedules", null]]);
    expect(daily).toMatchObject({ channel: null, cron: null, last_run: null });
    expect(daily).not.toHaveProperty("wake");
    expect(cron).toMatchObject({
      cron: "0 9 * * MON",
      channel: { provider: "discord", name: "Team" },
      last_run: {
        id: 40,
        cursor: 205,
        outcome: "failed",
        fault: "unauthorized",
      },
    });
    expect(interval?.every_seconds).toBe(1800);
  });

  it.each<[string, unknown]>([
    ["no list", {}],
    ["the same ID twice", { schedules: [answered(), answered()] }],
    ...Object.entries({
      "an unknown kind": { kind: "task" },
      "a blank text": { text: " " },
      "a time with an offset": { at: "2026-12-31T09:00:00Z" },
      "a time that is none": { at: "2026-13-31T09:00:00" },
      "an unknown rule": { repeat: "monthly" },
      "an interval without its length": { repeat: "interval" },
      "a cron rule without its expression": { repeat: "cron" },
      "a reminder in new chats": { kind: "reminder", new_chat: true },
      "a bot without an ID": { bot_id: 0 },
      "a due time as text": { due_at_ms: "1" },
      "no word on a pause": { paused: undefined },
      "an unknown outcome": { last_run: ran({ outcome: "lost" }) },
      "a run without its event": { last_run: ran({ cursor: 0 }) },
      "a fault that is no code": {
        last_run: ran({ outcome: "failed", fault: "<b>" }),
      },
    }).map(([name, fields]): [string, unknown] => [
      name,
      { schedules: [answered(fields)] },
    ]),
  ])("refuses %s", async (_name, value) => {
    answer(value);
    await expect(getSchedules("key")).rejects.toThrow("invalid");
  });

  it("refuses more runs than the engine keeps", async () => {
    const runs = Array.from({ length: 21 }, (_, at) => ran({ id: at + 1 }));
    answer({ runs });
    await expect(getRuns("key", 7)).rejects.toThrow("invalid");
    answer({ runs: runs.slice(1) });
    await expect(getRuns("key", 7)).resolves.toHaveLength(20);
  });
});

describe("changing schedules", () => {
  it("sends only what an edit changes, with the revision it is of", async () => {
    const calls = answer(answered());
    const from = await createSchedule("key", {
      bot_id: 1,
      session_id: 11,
      text: "Sum up the news.",
      timing: { repeat: "daily", time: "09:00", zone: "UTC" },
      new_chat: false,
    });
    await updateSchedule("key", from, { new_chat: true });
    expect(calls()).toEqual([
      [
        "POST",
        "/api/schedules",
        {
          op: "create",
          bot_id: 1,
          session_id: 11,
          text: "Sum up the news.",
          timing: { repeat: "daily", time: "09:00", zone: "UTC" },
          new_chat: false,
        },
      ],
      [
        "POST",
        "/api/schedules",
        { op: "update", id: 7, revision: 3, new_chat: true },
      ],
    ]);
  });

  it("refuses an answer about another schedule", async () => {
    answer({ id: 8, cancelled: true });
    await expect(deleteSchedule("key", 7)).rejects.toThrow("invalid");
    answer({ id: 7, cancelled: false });
    await expect(deleteSchedule("key", 7)).rejects.toThrow("invalid");
  });
});
