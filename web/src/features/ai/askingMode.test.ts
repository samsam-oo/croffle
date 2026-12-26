import { afterEach, describe, expect, it, vi } from "vitest";

import { ASKING, forgetAnswers } from "./askingMode";
import { loadPolicies, savePolicy } from "./policyAutosave";

const KEY = "ab".repeat(32);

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

describe("asking modes", () => {
  it("reads every bot's mode", async () => {
    const sent = serve({
      bots: [
        { bot_id: 1, mode: "autonomous" },
        { bot_id: 2, mode: "balanced" },
        { bot_id: 7, mode: "collaborative" },
      ],
    });

    await expect(loadPolicies(KEY, ASKING)).resolves.toEqual(
      new Map([
        [1, "autonomous"],
        [2, "balanced"],
        [7, "collaborative"],
      ]),
    );
    expect(sent).toEqual([{ route: "GET /api/ai/asking", body: null }]);
  });

  it.each([
    ["no mode", {}],
    ["a null mode", { mode: null }],
    ["an empty mode", { mode: "" }],
    ["an approval mode", { mode: "auto" }],
    ["a capitalized mode", { mode: "Balanced" }],
    ["a mode by its position", { mode: 1 }],
    ["a mode in a list", { mode: ["balanced"] }],
  ])("refuses a reply with %s", async (_case, fields) => {
    serve({ bots: [{ bot_id: 1, ...fields }] });
    await expect(loadPolicies(KEY, ASKING)).rejects.toMatchObject({
      code: "invalid",
    });
  });

  it("writes one bot's mode as plain text", async () => {
    const sent = serve({ ok: true });
    await savePolicy(KEY, ASKING, 3, "collaborative");
    expect(sent).toEqual([
      {
        route: "POST /api/ai/asking",
        body: { bot_id: 3, mode: "collaborative" },
      },
    ]);
  });

  it("forgets one bot's answers without naming a mode", async () => {
    const sent = serve({ ok: true });
    await forgetAnswers(KEY, 3);
    expect(sent).toEqual([
      { route: "POST /api/ai/asking", body: { bot_id: 3, forget: true } },
    ]);
  });

  it.each([
    ["an empty reply", {}],
    ["ok false", { ok: false }],
    ["an extra field", { ok: true, mode: "balanced" }],
  ])("does not take %s as forgotten", async (_case, reply) => {
    serve(reply);
    await expect(forgetAnswers(KEY, 3)).rejects.toMatchObject({
      code: "invalid",
    });
  });
});
