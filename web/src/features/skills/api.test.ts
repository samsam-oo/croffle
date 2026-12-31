import { afterEach, describe, expect, it, vi } from "vitest";
import { RequestError } from "../connection/http";
import { listEntries, readDoc } from "../profile/api";
import {
  actOnSkill,
  batchSkills,
  createSkill,
  demoteSkill,
  listSkills,
  readSkill,
  setSkillVisibility,
  skillProblem,
  updateSkill,
  type Skill,
} from "./api";

const KEY = "fake-device-key-for-tests-only";
const NOW = "2026-12-31T10:00:00.000Z";
const SKILL: Skill = {
  id: 7,
  title: "Meeting minutes",
  summary: "After a meeting.",
  version: 3,
  updated_at: NOW,
  enabled: true,
  shared: true,
  visibility: "selected",
  bot_ids: [1, 2],
  bot_id: 1,
};

function serve(reply: object, status = 200) {
  const sent: unknown[] = [];
  vi.stubGlobal("fetch", (_path: string, init: RequestInit) => {
    sent.push(JSON.parse(init.body as string) as unknown);
    return Promise.resolve(Response.json(reply, { status }));
  });
  return sent;
}

afterEach(() => vi.unstubAllGlobals());

describe("skill management data", () => {
  it("retrieves own, selected and future-all skills with server-wide search", async () => {
    const own = {
      ...SKILL,
      id: 8,
      shared: false,
      visibility: "owner",
      bot_ids: null,
    };
    const future = { ...SKILL, id: 9, visibility: "all", bot_ids: null };
    const items = [own, SKILL, future];
    const reply = { total: 3, enabled: 2, disabled: 1, items };
    const sent = serve(reply);
    await expect(
      listSkills(KEY, 0, 10, { query: "  minutes  " }),
    ).resolves.toEqual(reply);
    expect(sent).toEqual([
      { op: "list", include_private: true, offset: 0, limit: 10, q: "minutes" },
    ]);
  });

  it("sends each filter and the order, and nothing for what is not chosen", async () => {
    const sent = serve({ total: 0, enabled: 4, disabled: 0, items: [] });
    await listSkills(KEY, 50, 50, {
      enabled: false,
      visibility: "selected",
      botId: 2,
      sort: "updated",
    });
    expect(sent).toEqual([
      {
        op: "list",
        include_private: true,
        enabled: false,
        visibility: "selected",
        bot_id: 2,
        sort: "updated",
        offset: 50,
        limit: 50,
      },
    ]);
  });

  it.each([
    [undefined, { total: 0, items: [] }],
    [undefined, { total: 3, enabled: 1, disabled: 1, items: [] }],
    [undefined, { total: 0, enabled: -1, disabled: 1, items: [] }],
    [true, { total: 1, enabled: 2, disabled: 1, items: [] }],
    [false, { total: 2, enabled: 2, disabled: 1, items: [] }],
  ])("refuses counts that do not add up: %s %o", async (enabled, reply) => {
    serve(reply);
    await expect(listSkills(KEY, 0, 10, { enabled })).rejects.toMatchObject({
      code: "invalid",
    });
  });

  it("changes several at once and tells those refused from those changed", async () => {
    const off = { ...SKILL, enabled: false };
    const reply = { items: [off], failed: [{ id: 8, error: "conflict" }] };
    const sent = serve(reply);
    await expect(
      batchSkills(KEY, [SKILL, { ...SKILL, id: 8, version: 5 }], {
        action: "disable",
      }),
    ).resolves.toEqual(reply);
    expect(sent).toEqual([
      {
        op: "batch",
        action: "disable",
        skills: [
          { id: 7, version: 3 },
          { id: 8, version: 5 },
        ],
      },
    ]);
  });

  it.each([
    { items: [], failed: [] },
    { items: [{ ...SKILL, enabled: false }] },
    { items: [SKILL], failed: [] },
    { items: [{ ...SKILL, id: 9, enabled: false }], failed: [] },
    {
      items: [{ ...SKILL, enabled: false }],
      failed: [{ id: 7, error: "conflict" }],
    },
    { items: [], failed: [{ id: 7, error: "unknown" }] },
  ])("does not confirm another bulk change: %o", async (reply) => {
    serve(reply);
    await expect(
      batchSkills(KEY, [SKILL], { action: "disable" }),
    ).rejects.toMatchObject({ code: "invalid" });
  });

  it("takes every skill not refused as deleted, and never sends an invalid bulk change", async () => {
    const sent = serve({ items: [], failed: [{ id: 8, error: "invalid" }] });
    await expect(
      batchSkills(KEY, [SKILL, { id: 8, version: 1 }], { action: "delete" }),
    ).resolves.toEqual({ items: [], failed: [{ id: 8, error: "invalid" }] });
    expect(sent).toHaveLength(1);
    for (const from of [
      [],
      [SKILL, SKILL],
      Array.from({ length: 101 }, (_, i) => ({ id: i + 1, version: 1 })),
    ])
      await expect(
        batchSkills(KEY, from, { action: "delete" }),
      ).rejects.toMatchObject({ code: "invalid" });
    expect(sent).toHaveLength(1);
  });

  it("does not turn every current chosen bot into future-all, and keeps activation and original owner", async () => {
    const sent = serve(SKILL);
    await expect(
      setSkillVisibility(KEY, SKILL, "selected", [2, 1]),
    ).resolves.toEqual(SKILL);
    expect(sent).toEqual([
      {
        op: "visibility",
        id: 7,
        version: 3,
        visibility: "selected",
        bot_ids: [2, 1],
      },
    ]);
  });

  it("retains an empty explicit selection after its original bot is deleted", async () => {
    const orphan = {
      ...SKILL,
      bot_id: null,
      visibility: "all" as const,
      bot_ids: null,
    };
    const selected = {
      ...orphan,
      visibility: "selected" as const,
      bot_ids: [],
    };
    const sent = serve(selected);
    await expect(
      setSkillVisibility(KEY, orphan, "selected", []),
    ).resolves.toEqual(selected);
    expect(sent).toEqual([
      {
        op: "visibility",
        id: 7,
        version: 3,
        visibility: "selected",
        bot_ids: [],
      },
    ]);
  });

  it("creates an exact chosen assignment, without a competing legacy flag", async () => {
    const sent = serve(SKILL);
    await expect(
      createSkill(KEY, {
        title: SKILL.title,
        summary: SKILL.summary,
        content: "List decisions.",
        enabled: true,
        visibility: "selected",
        bot_ids: [1, 2],
        bot_id: 1,
      }),
    ).resolves.toEqual(SKILL);
    expect(sent).toEqual([
      {
        op: "create",
        title: SKILL.title,
        summary: SKILL.summary,
        content: "List decisions.",
        enabled: true,
        visibility: "selected",
        bot_ids: [1, 2],
        bot_id: 1,
      },
    ]);
  });

  it("keeps legacy creation available without changing its all-bots meaning", async () => {
    const all = { ...SKILL, visibility: "all" as const, bot_ids: null };
    const sent = serve(all);
    await expect(
      createSkill(KEY, {
        title: SKILL.title,
        summary: SKILL.summary,
        content: "List decisions.",
        enabled: true,
        shared: true,
      }),
    ).resolves.toEqual(all);
    expect(sent).toEqual([
      {
        op: "create",
        title: SKILL.title,
        summary: SKILL.summary,
        content: "List decisions.",
        enabled: true,
        shared: true,
      },
    ]);
  });

  it.each([
    { visibility: "selected", bot_ids: null },
    { visibility: "selected", bot_ids: [1, 1] },
    { visibility: "selected", bot_ids: [0] },
    {
      visibility: "selected",
      bot_ids: Array.from({ length: 257 }, (_, i) => i + 1),
    },
    { visibility: "all", bot_ids: [] },
    { visibility: "owner", bot_ids: null, shared: true },
    { visibility: "selected", bot_ids: [9007199254740992] },
  ])(
    "refuses a malformed assignment instead of broadening it: %o",
    async (change) => {
      serve({ ...SKILL, ...change, content: "Steps." });
      await expect(readSkill(KEY, 7)).rejects.toMatchObject({
        code: "invalid",
      });
    },
  );

  it.each([
    { ids: [1, 1] },
    { ids: [0] },
    { ids: [Number.MAX_SAFE_INTEGER + 1] },
    { ids: Array.from({ length: 257 }, (_, i) => i + 1) },
  ])("never sends invalid selected IDs: %o", async ({ ids }) => {
    const sent = serve(SKILL);
    await expect(
      setSkillVisibility(KEY, SKILL, "selected", ids),
    ).rejects.toMatchObject({ code: "invalid" });
    expect(sent).toEqual([]);
  });

  it.each([
    { visibility: "all", bot_ids: null },
    { bot_ids: [1] },
    { enabled: false },
    { bot_id: 2 },
    { id: 8 },
  ])("does not confirm a different scope change: %o", async (change) => {
    serve({ ...SKILL, ...change });
    await expect(
      setSkillVisibility(KEY, SKILL, "selected", [1, 2]),
    ).rejects.toMatchObject({ code: "invalid" });
  });

  it("preserves the exact stale revision and surfaces the conflict without retrying", async () => {
    const sent = serve({ error: "conflict" }, 409);
    await expect(setSkillVisibility(KEY, SKILL, "all")).rejects.toMatchObject({
      status: 409,
      code: "conflict",
    });
    expect(sent).toEqual([
      { op: "visibility", id: 7, version: 3, visibility: "all" },
    ]);
  });

  it("retains edit, activation, and orphan reassignment request semantics", async () => {
    let sent = serve({ ...SKILL, version: 4, enabled: false });
    await updateSkill(KEY, SKILL, { content: "New steps." }, false);
    expect(sent).toEqual([
      {
        op: "update",
        id: 7,
        version: 3,
        content: "New steps.",
        enabled: false,
      },
    ]);
    sent = serve({ ...SKILL, enabled: false });
    await actOnSkill(KEY, SKILL, "disable");
    expect(sent).toEqual([{ op: "disable", id: 7, version: 3 }]);
    sent = serve({
      ...SKILL,
      shared: false,
      visibility: "owner",
      bot_ids: null,
      bot_id: 2,
    });
    await demoteSkill(KEY, { ...SKILL, bot_id: null }, 2);
    expect(sent).toEqual([{ op: "demote", id: 7, version: 3, bot_id: 2 }]);
  });

  it("reads only the exact skill and revision requested", async () => {
    serve({ ...SKILL, content: "Old steps." });
    await expect(readSkill(KEY, 8)).rejects.toMatchObject({ code: "invalid" });
    await expect(readSkill(KEY, 7, 2)).rejects.toMatchObject({
      code: "invalid",
    });
    await expect(readSkill(KEY, 7, 3)).resolves.toMatchObject({
      content: "Old steps.",
      version: 3,
    });
  });

  it("keeps server refusal details out of scoped skill errors", () => {
    const error = new RequestError(403, "private_server_detail", {
      title: "secret",
    });
    expect(skillProblem(error)).toBe("skills.problem.access");
    expect(skillProblem(new RequestError(409, "conflict"))).toBe(
      "skills.problem.changed",
    );
  });
});

describe("profile skill assignment data", () => {
  const entry = {
    ...SKILL,
    status: "active",
    tags: [],
    links: [],
    role: null,
    snippet: "",
    overridden: false,
  };

  it("preserves chosen IDs and override state in the bot's skill list", async () => {
    serve({ total: 1, items: [{ ...entry, overridden: true }] });
    await expect(
      listEntries(KEY, 1, "skills", "", 0, 10),
    ).resolves.toMatchObject({
      items: [
        {
          visibility: "selected",
          bot_ids: [1, 2],
          shared: true,
          overridden: true,
        },
      ],
    });
  });

  it("keeps exact assignment data when opening a profile skill", async () => {
    serve({
      ...entry,
      skill: true,
      content: "Steps.",
      created_at: NOW,
      backlinks: [],
      related: [],
    });
    await expect(readDoc(KEY, 1, 7)).resolves.toMatchObject({
      visibility: "selected",
      bot_ids: [1, 2],
      enabled: true,
      bot_id: 1,
    });
  });

  it("rejects contradictory scope data in profile lists too", async () => {
    serve({ total: 1, items: [{ ...entry, visibility: "all" }] });
    await expect(
      listEntries(KEY, 1, "skills", "", 0, 10),
    ).rejects.toMatchObject({ code: "invalid" });
  });
});
