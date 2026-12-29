import { beforeEach, describe, expect, it, vi } from "vitest";

import { picks, presetOf } from "./channelPresets";
import * as api from "./channels";

/** Not a real key; only proves which device the requests belong to. */
const KEY = "fake-device-key-for-tests-only";
const ID = "0".repeat(31) + "1";
const ROOM = "200000000000000001";
const OTHER_ROOM = "200000000000000002";
const USER = "300000000000000001";

function connection(change: Partial<api.Connection> = {}): api.Connection {
  return {
    id: ID,
    revision: 1,
    sponsor: 1,
    identity: "100000000000000001",
    config: api.closedConfig("discord", "Team", 1),
    status: "connected",
    ...change,
  };
}

/** Answers requests in turn: a value as JSON, or a refusal by its code. */
const replies: (object | string)[] = [];

/** The reply with these connections. */
const holding = (...connections: unknown[]) => ({ enabled: true, connections });

beforeEach(() => {
  replies.length = 0;
  vi.stubGlobal(
    "fetch",
    vi.fn(() => {
      const reply = replies.shift() ?? "unavailable";
      return Promise.resolve(
        new Response(
          JSON.stringify(typeof reply === "string" ? { error: reply } : reply),
          {
            status: typeof reply === "string" ? 409 : 200,
            headers: { "Content-Type": "application/json" },
          },
        ),
      );
    }),
  );
});

/** `value` without `fields`, as an engine from before them sends it. */
function without(value: object, ...fields: string[]): Record<string, unknown> {
  return Object.fromEntries(
    Object.entries(value).filter(([field]) => !fields.includes(field)),
  );
}

describe("a stored channel config", () => {
  it("stays closed when it is from before anyone could be let in", async () => {
    const stored: api.ChannelConfig = {
      ...api.closedConfig("discord", "Team", 1),
      grants: [{ ...api.noGrant(1), send: true }],
      rules: { ...api.defaultRules(), memory: true },
    };
    const rules = without(
      stored.rules,
      "read_bots",
      "read_webhooks",
      "read_edits",
      "live_updates",
      "answer_bots",
      "platform_history",
      "memory_scope",
      "memory_users",
      "memory_in_rooms",
    );
    // Its limit counted by the minute.
    const old = {
      ...without(
        stored,
        "all_rooms",
        "all_users",
        "blocked_rooms",
        "blocked_users",
        "blocked_roles",
        "user_rate",
        "rate_minutes",
        "user_rate_minutes",
      ),
      rate: 20,
      grants: stored.grants.map((grant) => ({
        ...without(grant, "history"),
        read: true,
      })),
      rules,
      overrides: { [ROOM]: rules },
    };
    replies.push(holding({ ...connection(), config: old }));
    const [read] = (await api.getChannels(KEY)).connections;
    expect(read?.config).toMatchObject({
      all_rooms: false,
      all_users: false,
      rate: 20,
      rate_minutes: 1,
      user_rate: 0,
      user_rate_minutes: 1,
    });
    expect(read?.config.grants).toEqual(stored.grants);
    // Memory keeps to the listed people, never to a wider scope.
    for (const entry of [read?.config.rules, read?.config.overrides[ROOM]]) {
      expect(entry).toMatchObject({
        memory: true,
        memory_scope: "listed",
        memory_in_rooms: false,
        app_tools: false,
        read_bots: false,
        answer_bots: false,
        platform_history: false,
      });
    }
  });

  it.each([
    { all_users: "yes" },
    { all_users: true, blocked_users: null },
    { all_rooms: true, blocked_rooms: ROOM },
    { user_rate: null },
    { user_rate: api.MAX_RATE + 1 },
    { rate_minutes: 0 },
    { rate_minutes: null },
    { user_rate_minutes: api.MAX_RATE_MINUTES + 1 },
    { rules: { ...api.defaultRules(), memory_scope: "everyone" } },
    { rules: { ...api.defaultRules(), memory_users: [1] } },
    { rules: { ...api.defaultRules(), platform_history: "yes" } },
    { grants: [{ ...api.noGrant(1), history: 1 }] },
  ])("is refused rather than read as open: %j", async (change) => {
    const stored = connection();
    replies.push(
      holding({ ...stored, config: { ...stored.config, ...change } }),
    );
    await expect(api.getChannels(KEY)).rejects.toMatchObject({
      code: "invalid",
    });
  });
});

describe("a new channel", () => {
  it("answers everyone with open app tools and maximum context defaults", () => {
    expect(api.OPEN_ANSWER_DEFAULTS).toEqual({
      app_tools: true,
      memory: true,
      user_profile: true,
      memory_scope: "all",
      memory_in_rooms: true,
      context: api.MAX_CONTEXT,
      retention: 2_592_000,
      read_bots: true,
      read_webhooks: true,
      read_edits: true,
      live_updates: true,
      platform_history: true,
    });
    for (const provider of ["discord", "slack"] as const) {
      const config = api.newConfig(provider, "Team", 1);
      expect(config).toMatchObject({
        all_rooms: true,
        all_users: true,
        grants: [{ bot: 1, send: true, react: true, history: true }],
        rate: 0,
        rate_minutes: 1,
        user_rate: 0,
        user_rate_minutes: 1,
        rules: {
          receive_only: false,
          dm: true,
          all: false,
          reply: provider === "slack" ? "thread" : "same",
          answer_bots: false,
          ...api.OPEN_ANSWER_DEFAULTS,
        },
      });
      expect(presetOf(config.rules)).toBe("replies");
      // Slack has replies only in threads, where this thread mode counts them.
      expect(picks(config.rules, provider, true)).toEqual([
        "mentions",
        "replies to the bot",
        "direct messages",
      ]);
    }
  });

  it("asks nothing of a webhook that the engine refuses", () => {
    for (const provider of ["incoming", "outgoing"] as const) {
      expect(api.newConfig(provider, "Team", 1)).toMatchObject({
        all_rooms: false,
        all_users: false,
        rate: 0,
        user_rate: 0,
        grants: [],
        rules: {
          platform_history: false,
          app_tools: false,
          memory: false,
          user_profile: false,
        },
      });
    }
  });
});

describe("changes of a channel config", () => {
  it("keeps the choices for memory and profile with another bot, but not platform history", () => {
    const shared: api.Rules = {
      ...api.defaultRules(),
      platform_history: true,
      app_tools: true,
      memory: true,
      user_profile: true,
      memory_scope: "selected",
      memory_users: [USER],
      memory_in_rooms: false,
    };
    const next = api.withOwner(
      {
        ...api.newConfig("discord", "Team", 1),
        rules: shared,
        overrides: { [ROOM]: shared },
      },
      2,
    );
    expect(next).toMatchObject({ owner: 2, all_users: true });
    for (const entry of [next.rules, next.overrides[ROOM]]) {
      expect(entry).toEqual({ ...shared, platform_history: false });
    }
  });

  it("lets another bot send and react, unless it has grants of its own", () => {
    const first = { bot: 1, send: true, react: true, history: true };
    const config = api.newConfig("slack", "Team", 1);
    expect(api.withOwner(config, 2).grants).toEqual([
      first,
      { bot: 2, send: true, react: true, history: false },
    ]);
    const grants = [first, { ...api.noGrant(2), history: true }];
    expect(api.withOwner({ ...config, grants }, 2).grants).toEqual(grants);
    const hook = api.newConfig("incoming", "Issues", 1);
    expect(api.withOwner(hook, 2).grants).toEqual([]);
  });

  it("keeps the rules of channels still taken, and both lists", () => {
    const open: api.ChannelConfig = {
      ...api.newConfig("discord", "Team", 1),
      rooms: [ROOM],
      overrides: {
        [ROOM]: api.defaultRules(),
        [OTHER_ROOM]: api.defaultRules(),
      },
    };
    const blocked = api.withRooms(open, { blocked_rooms: [ROOM] });
    expect(Object.keys(blocked.overrides)).toEqual([OTHER_ROOM]);
    const listed = api.withRooms(open, { all_rooms: false });
    expect(Object.keys(listed.overrides)).toEqual([ROOM]);
    // An empty list never means every channel.
    const none = api.withRooms(blocked, { all_rooms: false, rooms: [] });
    expect(none).toMatchObject({ overrides: {}, blocked_rooms: [ROOM] });
    expect(api.allowsRoom(none, OTHER_ROOM)).toBe(false);
  });

  it("takes the ID of a Slack app, but not as a channel", () => {
    expect(api.readIds("slack", "users", "B0EXAMPLE1").bad).toBeNull();
    expect(api.readIds("slack", "rooms", "B0EXAMPLE1").bad).toBe("B0EXAMPLE1");
  });
});
