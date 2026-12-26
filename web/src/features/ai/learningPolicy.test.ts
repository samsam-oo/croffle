import { afterEach, describe, expect, it, vi } from "vitest";

import { LEARNING, type LearningPolicy } from "./learningPolicy";
import { loadPolicies, savePolicy } from "./policyAutosave";

const KEY = "ef".repeat(32);

const EVERYTHING: LearningPolicy = {
  memory: true,
  dream: true,
  dream_hour: 3,
  dream_zone: "UTC",
  skills: true,
  skill_steps: 10,
  auto_enable: true,
};

/** Replies to every request with `reply`; returns the bodies sent. */
function serve(reply: unknown): { route: string; body: unknown }[] {
  const sent: { route: string; body: unknown }[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn((path: string, init: RequestInit) => {
      sent.push({
        route: `${init.method ?? "GET"} ${path}`,
        body:
          typeof init.body === "string"
            ? (JSON.parse(init.body) as unknown)
            : null,
      });
      return Promise.resolve(new Response(JSON.stringify(reply)));
    }),
  );
  return sent;
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("what bots learn", () => {
  it("reads every bot's choice, with the fewest and most steps", async () => {
    const few = { ...EVERYTHING, memory: false, dream_hour: 0, skill_steps: 3 };
    const many = {
      ...EVERYTHING,
      skills: false,
      dream_hour: 23,
      skill_steps: 100,
    };
    const sent = serve({
      bots: [
        { bot_id: 1, learning: few },
        { bot_id: 4, learning: many },
      ],
    });

    await expect(loadPolicies(KEY, LEARNING)).resolves.toEqual(
      new Map([
        [1, few],
        [4, many],
      ]),
    );
    expect(sent).toEqual([{ route: "GET /api/ai/learning", body: null }]);
  });

  it.each([
    ["no choice", null],
    [
      "the old policy",
      { memory: true, skills: true, skill_steps: 10, auto_enable: true },
    ],
    ["Dream as text", { ...EVERYTHING, dream: "true" }],
    ["a negative hour", { ...EVERYTHING, dream_hour: -1 }],
    ["an hour past the day", { ...EVERYTHING, dream_hour: 24 }],
    ["a fractional hour", { ...EVERYTHING, dream_hour: 0.5 }],
    ["an hour as text", { ...EVERYTHING, dream_hour: "3" }],
    ["no zone", { ...EVERYTHING, dream_zone: undefined }],
    ["a blank zone", { ...EVERYTHING, dream_zone: " " }],
    ["a numeric zone", { ...EVERYTHING, dream_zone: 9 }],
    ["an unknown field", { ...EVERYTHING, tasks: true }],
    ["a switch as text", { ...EVERYTHING, memory: "true" }],
    ["steps as text", { ...EVERYTHING, skill_steps: "10" }],
    ["too few steps", { ...EVERYTHING, skill_steps: 2 }],
    ["too many steps", { ...EVERYTHING, skill_steps: 101 }],
    ["part of a step", { ...EVERYTHING, skill_steps: 10.5 }],
  ])("refuses a reply with %s", async (_case, learning) => {
    serve({ bots: [{ bot_id: 1, learning }] });
    await expect(loadPolicies(KEY, LEARNING)).rejects.toMatchObject({
      code: "invalid",
    });
  });

  it("writes one bot's whole choice, also what skills being off hides", async () => {
    const sent = serve({ ok: true });
    const choice = {
      memory: false,
      dream: false,
      dream_hour: 22,
      dream_zone: "Asia/Seoul",
      skills: false,
      skill_steps: 25,
      auto_enable: false,
    };
    await savePolicy(KEY, LEARNING, 3, choice);
    expect(sent).toEqual([
      {
        route: "POST /api/ai/learning",
        body: { bot_id: 3, learning: choice },
      },
    ]);
  });
});
