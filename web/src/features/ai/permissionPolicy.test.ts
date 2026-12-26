import { afterEach, describe, expect, it, vi } from "vitest";

import { PERMISSIONS } from "./permissionPolicy";
import { loadPolicies, savePolicy } from "./policyAutosave";

const KEY = "cd".repeat(32);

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

describe("what bots may do in croffle", () => {
  it("reads every bot's own permissions", async () => {
    const sent = serve({
      bots: [
        { bot_id: 1, permissions: { manage: false } },
        { bot_id: 4, permissions: { manage: true } },
      ],
    });

    await expect(loadPolicies(KEY, PERMISSIONS)).resolves.toEqual(
      new Map([
        [1, { manage: false }],
        [4, { manage: true }],
      ]),
    );
    expect(sent).toEqual([{ route: "GET /api/ai/permissions", body: null }]);
  });

  it.each([
    ["no permissions", null],
    ["a missing field", {}],
    ["an unknown field", { manage: true, admin: true }],
    ["an approval mode", { manage: "auto" }],
    ["a permission as text", { manage: "false" }],
    ["a permission as a number", { manage: 1 }],
  ])("refuses a reply with %s", async (_case, permissions) => {
    serve({ bots: [{ bot_id: 1, permissions }] });
    await expect(loadPolicies(KEY, PERMISSIONS)).rejects.toMatchObject({
      code: "invalid",
    });
  });

  it.each([true, false])("writes one bot's choice %s", async (manage) => {
    const sent = serve({ ok: true });
    await savePolicy(KEY, PERMISSIONS, 3, { manage });
    expect(sent).toEqual([
      {
        route: "POST /api/ai/permissions",
        body: { bot_id: 3, permissions: { manage } },
      },
    ]);
  });
});
