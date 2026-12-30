import { afterEach, describe, expect, it, vi } from "vitest";

import {
  type ApprovalPolicy,
  APPROVALS,
  sharedMode,
  withMode,
} from "./approvalPolicy";
import { loadPolicies, savePolicy } from "./policyAutosave";

const KEY = "cd".repeat(32);

interface Sent {
  path: string;
  method: string;
  authorization: string | null;
  body: string | null;
}

/** Replies to every request with `reply`; returns what was sent. */
function serve(reply: unknown, status = 200): Sent[] {
  const sent: Sent[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn((path: string, init: RequestInit) => {
      sent.push({
        path,
        method: init.method ?? "GET",
        authorization: new Headers(init.headers).get("Authorization"),
        body: typeof init.body === "string" ? init.body : null,
      });
      return Promise.resolve(
        new Response(JSON.stringify(reply), {
          status,
          headers: { "Content-Type": "application/json" },
        }),
      );
    }),
  );
  return sent;
}

const AUTO: ApprovalPolicy = {
  commands: "auto",
  mcp: "auto",
  mcp_setup: "auto",
  computer: "auto",
  channels: "auto",
  soul: "auto",
  skills: "auto",
  schedules: "auto",
  bots: "auto",
  manage: "auto",
};
const MANUAL: ApprovalPolicy = {
  commands: "manual",
  mcp: "manual",
  mcp_setup: "manual",
  computer: "manual",
  channels: "manual",
  soul: "manual",
  skills: "manual",
  schedules: "manual",
  bots: "manual",
  manage: "manual",
};

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("approval policies", () => {
  it("reads every bot's policy in ID order, with the key only in the header", async () => {
    const mixed = { ...AUTO, computer: "manual", bots: "manual" };
    const sent = serve({
      bots: [
        { bot_id: 1, approvals: AUTO },
        { bot_id: 2, approvals: MANUAL },
        { bot_id: 7, approvals: mixed },
      ],
    });

    await expect(loadPolicies(KEY, APPROVALS)).resolves.toEqual(
      new Map([
        [1, AUTO],
        [2, MANUAL],
        [7, mixed],
      ]),
    );
    expect(sent).toEqual([
      {
        path: "/api/ai/approvals",
        method: "GET",
        authorization: `Bearer ${KEY}`,
        body: null,
      },
    ]);
  });

  it("reads an engine without bots as no policies", async () => {
    serve({ bots: [] });
    await expect(loadPolicies(KEY, APPROVALS)).resolves.toEqual(new Map());
  });

  /** What an engine answered before MCP had approvals of its own. */
  const sevenKinds = {
    commands: "auto",
    computer: "auto",
    channels: "auto",
    soul: "auto",
    skills: "auto",
    schedules: "auto",
    bots: "auto",
  };
  /** What one answered before other settings had approvals of their own. */
  const nineKinds = { ...sevenKinds, mcp: "auto", mcp_setup: "auto" };
  it.each([
    ["a list instead of an object", []],
    ["no bots", {}],
    ["bots that are not a list", { bots: { bot_id: 1, approvals: AUTO } }],
    ["a bot without a policy", { bots: [{ bot_id: 1 }] }],
    ["a bot without an ID", { bots: [{ approvals: AUTO }] }],
    [
      "a policy without the MCP kinds",
      { bots: [{ bot_id: 1, approvals: sevenKinds }] },
    ],
    [
      "a policy without the settings kind",
      { bots: [{ bot_id: 1, approvals: nineKinds }] },
    ],
    [
      "a policy with an unknown kind",
      { bots: [{ bot_id: 1, approvals: { ...AUTO, network: "auto" } }] },
    ],
    [
      "a mode other than Auto or Manual",
      { bots: [{ bot_id: 1, approvals: { ...AUTO, soul: "ask" } }] },
    ],
    [
      "a capitalized mode",
      { bots: [{ bot_id: 1, approvals: { ...AUTO, skills: "Manual" } }] },
    ],
    [
      "a boolean mode",
      { bots: [{ bot_id: 1, approvals: { ...AUTO, commands: true } }] },
    ],
    ["a null policy", { bots: [{ bot_id: 1, approvals: null }] }],
    ["bot ID 0", { bots: [{ bot_id: 0, approvals: AUTO }] }],
    ["a negative bot ID", { bots: [{ bot_id: -2, approvals: AUTO }] }],
    ["a fractional bot ID", { bots: [{ bot_id: 1.5, approvals: AUTO }] }],
    ["a bot ID as text", { bots: [{ bot_id: "1", approvals: AUTO }] }],
    [
      "a bot twice",
      {
        bots: [
          { bot_id: 1, approvals: AUTO },
          { bot_id: 1, approvals: MANUAL },
        ],
      },
    ],
    [
      "bots out of ID order",
      {
        bots: [
          { bot_id: 2, approvals: AUTO },
          { bot_id: 1, approvals: MANUAL },
        ],
      },
    ],
  ])("refuses a reply with %s", async (_case, reply) => {
    serve(reply);
    await expect(loadPolicies(KEY, APPROVALS)).rejects.toMatchObject({
      code: "invalid",
    });
  });

  it("passes on the engine's refusal of a load", async () => {
    serve({ error: "unauthorized" }, 401);
    await expect(loadPolicies(KEY, APPROVALS)).rejects.toMatchObject({
      status: 401,
      code: "unauthorized",
    });
  });

  it("sets all ten kinds and reports a shared mode only when all agree", () => {
    expect(withMode("auto")).toEqual(AUTO);
    expect(withMode("manual")).toEqual(MANUAL);
    expect(sharedMode(AUTO)).toBe("auto");
    expect(sharedMode(MANUAL)).toBe("manual");
    for (const kind of Object.keys(AUTO)) {
      expect(sharedMode({ ...AUTO, [kind]: "manual" })).toBeNull();
      expect(sharedMode({ ...MANUAL, [kind]: "auto" })).toBeNull();
    }
  });

  it("writes one bot's whole policy, all ten kinds", async () => {
    const sent = serve({ ok: true });
    await savePolicy(KEY, APPROVALS, 3, { ...AUTO, channels: "manual" });

    expect(sent).toHaveLength(1);
    expect(sent[0]).toMatchObject({
      path: "/api/ai/approvals",
      method: "POST",
      authorization: `Bearer ${KEY}`,
    });
    expect(JSON.parse(sent[0]?.body ?? "null")).toEqual({
      bot_id: 3,
      approvals: { ...AUTO, channels: "manual" },
    });
  });

  it.each([
    ["an empty reply", {}],
    ["ok false", { ok: false }],
    ["ok as text", { ok: "true" }],
    ["an extra field", { ok: true, approvals: AUTO }],
  ])("refuses a write answered with %s", async (_case, reply) => {
    serve(reply);
    await expect(savePolicy(KEY, APPROVALS, 1, MANUAL)).rejects.toMatchObject({
      code: "invalid",
    });
  });

  it.each([
    [400, "invalid"],
    [429, "limited"],
    [404, "not_found"],
  ])(
    "passes on the engine's refusal of a write (%i %s)",
    async (status, code) => {
      serve({ error: code }, status);
      await expect(savePolicy(KEY, APPROVALS, 1, MANUAL)).rejects.toMatchObject(
        { status, code },
      );
    },
  );
});
