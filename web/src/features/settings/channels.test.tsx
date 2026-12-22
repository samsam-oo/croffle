import { create } from "@bufbuild/protobuf";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { openOverHttp, openSecurely, SECURE_ORIGINS } from "../../test/origin";
import type { Bot } from "../connection";
import * as api from "./channels";
import { ChannelsPage } from "./ChannelsPage";
import { ChannelStore } from "./channelStore";
import { settingsRevisions } from "./revisions";

/** Not a real key; only proves which device the requests belong to. */
const KEY = "fake-device-key-for-tests-only";
const BOTS: readonly Bot[] = [
  { id: 1, name: "Helper", sessionId: 11n },
  { id: 2, name: "Second", sessionId: 12n },
];
const ROOM = "200000000000000001";
const OTHER_ROOM = "200000000000000002";
const USER = "300000000000000001";
/** Fake Slack credentials; no such tokens exist. */
const BOT_TOKEN = "xoxb-fake-for-tests";
const APP_TOKEN = "xapp-fake-for-tests";

interface Change {
  op: string;
  id?: string;
  revision?: number;
  config?: api.ChannelConfig;
  secrets?: api.Secrets;
}

/** An in-memory engine for `/api/channels`. */
const engine = {
  enabled: true,
  connections: [] as api.Connection[],
  /** Every change asked for, in order. */
  changes: [] as Change[],
  /** The next change is refused with this code, when set. */
  refuse: null as string | null,
  /** Settled before a change is answered, when set. */
  hold: null as Promise<void> | null,
  /** How often the connections were asked for. */
  reads: 0,
  /** Settled before a read is answered, when set. */
  holdRead: null as Promise<void> | null,
};

/** Holds every read from now on until all of them are answered, or fail. */
function holdReads(): { release: () => void; fail: () => void } {
  let release: () => void = () => undefined;
  let refuse: (error: Error) => void = () => undefined;
  engine.holdRead = new Promise<void>((resolve, reject) => {
    release = resolve;
    refuse = reject;
  });
  return {
    release,
    fail: () => {
      refuse(new TypeError("Failed to fetch"));
    },
  };
}

function json(status: number, value: unknown): Response {
  return new Response(JSON.stringify(value), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function connection(
  index: number,
  change: Partial<api.ChannelConfig> = {},
  fields: Partial<api.Connection> = {},
): api.Connection {
  const provider = change.provider ?? "discord";
  return {
    id: index.toString(16).padStart(32, "0"),
    revision: 1,
    sponsor: 1,
    identity: api.isChat(provider) ? "100000000000000001" : "",
    status: "connected",
    config: { ...api.newConfig(provider, "Team", 1), ...change },
    ...fields,
  };
}

async function handle(path: string, init: RequestInit): Promise<Response> {
  if (new Headers(init.headers).get("Authorization") !== `Bearer ${KEY}`) {
    return json(401, { error: "unauthorized" });
  }
  if (path !== "/api/channels") return json(404, { error: "not_found" });
  if (typeof init.body === "string") {
    const change = JSON.parse(init.body) as Change;
    engine.changes.push(change);
    await engine.hold;
    if (engine.refuse !== null) {
      const error = engine.refuse;
      engine.refuse = null;
      return json(400, { error });
    }
    const { id, revision, config } = change;
    const stored = engine.connections.find((entry) => entry.id === id);
    if (id !== undefined && stored?.revision !== revision) {
      return json(409, { error: "conflict" });
    }
    if (change.op === "remove") {
      engine.connections = engine.connections.filter(
        (entry) => entry !== stored,
      );
    } else if (config !== undefined) {
      engine.connections =
        stored === undefined
          ? [...engine.connections, connection(99, config)]
          : engine.connections.map((entry) =>
              entry === stored
                ? { ...entry, config, revision: entry.revision + 1 }
                : entry,
            );
    }
  } else {
    engine.reads += 1;
    await engine.holdRead;
  }
  return json(200, {
    enabled: engine.enabled,
    connections: engine.connections,
  });
}

beforeEach(() => {
  engine.enabled = true;
  engine.connections = [];
  engine.changes = [];
  engine.refuse = null;
  engine.hold = null;
  engine.reads = 0;
  engine.holdRead = null;
  vi.stubGlobal(
    "fetch",
    vi.fn((path: string, init: RequestInit) => handle(path, init)),
  );
});

describe("channels API", () => {
  it("reads a config whole and refuses a malformed one", async () => {
    const stored = connection(1, {
      rooms: [ROOM],
      grants: [{ bot: 2, send: true, react: false, read: false }],
      overrides: { [ROOM]: { ...api.defaultRules(), keywords: ["help"] } },
    });
    engine.connections = [stored];
    await expect(api.getChannels(KEY)).resolves.toEqual({
      enabled: true,
      connections: [stored],
    });

    for (const bad of [
      { ...stored, id: "short" },
      { ...stored, status: "sleeping" },
      { ...stored, config: { ...stored.config, rate: api.MAX_RATE + 1 } },
      { ...stored, config: { ...stored.config, provider: "irc" } },
      { ...stored, config: { ...stored.config, overrides: { [ROOM]: {} } } },
    ]) {
      engine.connections = [bad as api.Connection];
      await expect(api.getChannels(KEY)).rejects.toMatchObject({
        code: "invalid",
      });
    }
  });

  it("reads rules from before memory and profile as sharing neither", async () => {
    const stored = connection(1);
    const old = Object.fromEntries(
      Object.entries(stored.config.rules).filter(
        ([field]) => field !== "memory" && field !== "user_profile",
      ),
    ) as unknown as api.Rules;
    const holding = (rules: api.Rules): api.Connection => ({
      ...stored,
      config: { ...stored.config, rules, overrides: { [ROOM]: rules } },
    });
    engine.connections = [holding(old)];
    const [read] = (await api.getChannels(KEY)).connections;
    expect(read?.config.rules).toEqual(api.defaultRules());
    expect(read?.config.overrides[ROOM]).toEqual(api.defaultRules());
    expect(api.defaultRules()).toMatchObject({
      memory: false,
      user_profile: false,
    });

    engine.connections = [
      holding({ ...old, memory: "yes" } as unknown as api.Rules),
    ];
    await expect(api.getChannels(KEY)).rejects.toMatchObject({
      code: "invalid",
    });
  });

  it("starts platform bots, but no webhook, with typing shown", () => {
    const typing = (provider: api.Provider) =>
      api.newConfig(provider, "Team", 1).rules.typing;
    expect(typing("discord")).toBe(true);
    expect(typing("slack")).toBe(true);
    // The engine takes only rules a provider has.
    expect(typing("incoming")).toBe(false);
    expect(typing("outgoing")).toBe(false);
  });

  it("takes IDs as the platforms copy them, and names what is not one", () => {
    expect(
      api.readIds("discord", "users", ` <@${USER}>, <@!${USER}>\n${ROOM} `),
    ).toEqual({ ids: [USER, ROOM], bad: null });
    expect(
      api.readIds("slack", "rooms", "<#C0EXAMPLE1|team chat> G0EXAMPLE2"),
    ).toEqual({ ids: ["C0EXAMPLE1", "G0EXAMPLE2"], bad: null });
    expect(api.readIds("slack", "rooms", "U0EXAMPLE1").bad).toBe("U0EXAMPLE1");
    expect(api.readIds("discord", "rooms", "#general").bad).toBe("#general");
  });

  it("finds a swapped or incomplete credential before it is sent", () => {
    const problem = (provider: api.Provider, token: string, app = "") =>
      api.secretsProblem(provider, { token, app_token: app })?.field ?? null;
    expect(problem("slack", BOT_TOKEN, APP_TOKEN)).toBeNull();
    expect(problem("slack", APP_TOKEN, BOT_TOKEN)).toBe("token");
    expect(problem("slack", BOT_TOKEN)).toBe("app_token");
    expect(problem("incoming", "k".repeat(31))).toBe("token");
    expect(problem("outgoing", "https://hooks.example.com/x?y=1")).toBeNull();
    for (const bad of [
      "http://hooks.example.com/x",
      "https://user:pass@hooks.example.com/x",
      "https://hooks.example.com/x#part",
      "hooks.example.com",
    ]) {
      expect(problem("outgoing", bad), bad).toBe("token");
    }
  });

  it("follows changes of the connections only", () => {
    const event = (cursor: bigint, kind: string, text: string) =>
      create(EventSchema, { cursor, kind, text, actorId: 1n });
    expect(
      settingsRevisions([
        event(1n, "settings_changed", "channel_connections"),
        // The rooms linked by the engine's environment.
        event(2n, "settings_changed", "channels"),
        event(3n, "user", "channel_connections"),
      ]).channels,
    ).toBe(1n);
  });
});

describe("channel autosave", () => {
  const stored = connection(1);
  const { id } = stored;

  async function loaded() {
    engine.connections = [stored];
    const store = new ChannelStore(KEY);
    store.load();
    await vi.waitFor(() => {
      expect(store.getSnapshot().channels).not.toBeNull();
    });
    return store;
  }
  const named = (name: string) => ({ ...stored.config, name });

  it("sends only the newest of the changes made during a write", async () => {
    const store = await loaded();
    let release: () => void = () => undefined;
    engine.hold = new Promise<void>((resolve) => {
      release = resolve;
    });
    store.edit(id, named("One"));
    await vi.waitFor(() => {
      expect(engine.changes).toHaveLength(1);
    });
    store.edit(id, named("Two"));
    store.edit(id, named("Three"));
    release();
    await vi.waitFor(() => {
      expect(store.getSnapshot().drafts.size).toBe(0);
    });
    // The second write builds on the revision the first one made.
    expect(
      engine.changes.map(({ revision, config }) => [revision, config?.name]),
    ).toEqual([
      [1, "One"],
      [2, "Three"],
    ]);
  });

  it("never writes over another device's change", async () => {
    const store = await loaded();
    engine.connections = [{ ...stored, revision: 5, config: named("Theirs") }];
    store.edit(id, named("Mine"));
    await vi.waitFor(() => {
      expect(store.getSnapshot().channels?.connections[0]?.config.name).toBe(
        "Theirs",
      );
    });
    expect(store.getSnapshot().replaced.has(id)).toBe(true);
    expect(store.getSnapshot().drafts.size).toBe(0);
    expect(engine.changes).toHaveLength(1);
  });

  it.each([
    { what: "a newer revision", revision: 5 },
    // As when another channel took the name.
    { what: "the same revision", revision: 1 },
  ])(
    "drops every change made before a conflict loads $what",
    async ({ revision }) => {
      const store = await loaded();
      const seen: string[] = [];
      store.subscribe(() => {
        const { channels, drafts, replaced } = store.getSnapshot();
        const config =
          drafts.get(id)?.config ?? channels?.connections[0]?.config;
        const view = `${config?.name ?? ""}${replaced.has(id) ? ", replaced" : ""}`;
        if (seen.at(-1) !== view) seen.push(view);
      });
      const read = holdReads();
      engine.connections = [{ ...stored, revision, config: named("Theirs") }];
      engine.refuse = "conflict";
      store.edit(id, named("Mine"));
      await vi.waitFor(() => {
        expect(engine.reads).toBe(2);
      });
      store.edit(id, named("Newer"));
      read.release();
      await vi.waitFor(() => {
        expect(store.getSnapshot().drafts.size).toBe(0);
      });
      // This read goes out only after the newer change had its turn.
      store.load();
      await vi.waitFor(() => {
        expect(engine.reads).toBe(3);
      });
      expect(seen).toEqual(["Mine", "Newer", "Theirs, replaced"]);
      expect(engine.changes.map(({ config }) => config?.name)).toEqual([
        "Mine",
      ]);
    },
  );

  it("keeps a refused change until it is corrected, or outdated", async () => {
    const store = await loaded();
    engine.refuse = "invalid";
    store.edit(id, named("Bad"));
    await vi.waitFor(() => {
      expect(store.getSnapshot().drafts.get(id)?.failure).toMatch(/refused/u);
    });
    expect(store.getSnapshot().drafts.get(id)?.config.name).toBe("Bad");
    // A plain reload leaves it alone; another device's change replaces it.
    const before = store.getSnapshot().channels;
    store.load();
    await vi.waitFor(() => {
      expect(store.getSnapshot().channels).not.toBe(before);
    });
    expect(store.getSnapshot().drafts.has(id)).toBe(true);
    engine.connections = [{ ...stored, revision: 2 }];
    store.load();
    await vi.waitFor(() => {
      expect(store.getSnapshot().replaced.has(id)).toBe(true);
    });
    expect(store.getSnapshot().drafts.has(id)).toBe(false);
  });
});

describe("Channels page", () => {
  function show() {
    render(
      <ChannelsPage engineKey={KEY} bots={BOTS} revision={0n} botId={2} />,
    );
    return userEvent.setup();
  }

  /** Opens a channel from the list, then one of its tabs when given. */
  async function open(
    user: UserEvent,
    tab?: string,
    name = "Open Team, Discord",
  ) {
    await user.click(await screen.findByRole("button", { name }));
    if (tab !== undefined) {
      await user.click(screen.getByRole("tab", { name: tab }));
    }
  }

  /** A channel people can use, which answers them. */
  function ready(change: Partial<api.ChannelConfig> = {}): api.Connection {
    return connection(1, {
      rooms: [ROOM],
      users: [USER],
      rules: { ...api.defaultRules(), receive_only: false },
      ...change,
    });
  }

  async function openAdd(user: UserEvent) {
    const add = await screen.findByRole("button", { name: "Add channel" });
    await waitFor(() => {
      expect(add).toBeEnabled();
    });
    await user.click(add);
    return within(await screen.findByRole("dialog", { name: "Add channel" }));
  }

  /** Enters a credential the way people do: copied from the platform. */
  async function paste(user: UserEvent, field: HTMLElement, secret: string) {
    await user.click(field);
    await user.paste(secret);
  }

  it("adds a Slack bot open to no one, with only the access chosen", async () => {
    const user = show();
    const form = await openAdd(user);
    await paste(user, form.getByLabelText("Bot token"), "meant-for-discord");
    await user.click(form.getByRole("button", { name: "Slack" }));
    // What was entered for one platform is never sent to another.
    expect(form.getByLabelText("Bot token")).toHaveValue("");

    await user.type(form.getByRole("textbox", { name: "Name" }), " Design ");
    await paste(user, form.getByLabelText("Bot token"), BOT_TOKEN);
    await user.click(form.getByRole("button", { name: "Add channel" }));
    expect(form.getByRole("alert")).toHaveTextContent("xapp-");
    expect(form.getByLabelText("App-level token")).toHaveFocus();
    expect(engine.changes).toEqual([]);

    await paste(user, form.getByLabelText("App-level token"), APP_TOKEN);
    const own = form.getByRole("group", {
      name: "What Second can do on its own",
    });
    await user.click(within(own).getByRole("checkbox", { name: "Send" }));
    await user.click(form.getByRole("button", { name: "Add channel" }));

    // The new channel opens where the next step is.
    expect(
      await screen.findByText(/No one can use this channel yet/u),
    ).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Member IDs" })).toBeVisible();
    expect(engine.changes).toEqual([
      {
        op: "save",
        config: {
          ...api.newConfig("slack", "Design", 2),
          grants: [{ bot: 2, send: true, react: false, read: false }],
        },
        secrets: { token: BOT_TOKEN, app_token: APP_TOKEN },
      },
    ]);
  });

  it("keeps the form and its text when the platform refuses the token", async () => {
    const user = show();
    const form = await openAdd(user);
    await user.type(form.getByRole("textbox", { name: "Name" }), "Team");
    await user.type(form.getByLabelText("Bot token"), "fake-token");
    engine.refuse = "invalid";
    await user.click(form.getByRole("button", { name: "Add channel" }));
    expect(await form.findByRole("alert")).toHaveTextContent(
      "Discord refused this.",
    );
    expect(form.getByRole("textbox", { name: "Name" })).toHaveValue("Team");
    expect(form.getByRole("button", { name: "Add channel" })).toBeEnabled();
  });

  it("makes up a signing secret and shows where to send events", async () => {
    // Also where the browser gives a page only `crypto.getRandomValues`.
    openOverHttp();
    const user = show();
    const form = await openAdd(user);
    await user.click(form.getByRole("button", { name: "Incoming webhook" }));
    const secret = form.getByLabelText<HTMLInputElement>("Signing secret");
    expect(secret.value).toMatch(/^[0-9a-f]{64}$/u);
    const { value } = secret;
    // It shows in its field alone, not a second time to copy.
    expect(document.body).not.toHaveTextContent(value);
    await user.type(form.getByRole("textbox", { name: "Name" }), "Issues");
    await user.click(form.getByRole("button", { name: "Add channel" }));

    expect(await screen.findByLabelText("Webhook address")).toHaveTextContent(
      `${window.location.origin}/hooks/${connection(99).id}`,
    );
    expect(
      screen.getByText(/Results are not shown in chat or posted back/u),
    ).toBeVisible();
    expect(engine.changes[0]?.secrets?.token).toBe(value);
    // The secret is gone from the page once it was sent.
    expect(document.body).not.toHaveTextContent(value);
  });

  it("adds and replaces tokens over plain HTTP with a warning only", async () => {
    openOverHttp();
    const user = show();
    const form = await openAdd(user);
    expect(form.getByRole("note")).toHaveTextContent(/\bHTTP\b/u);
    await user.click(form.getByRole("button", { name: "Slack" }));
    await user.type(form.getByRole("textbox", { name: "Name" }), "Design");
    await paste(user, form.getByLabelText("Bot token"), BOT_TOKEN);
    await paste(user, form.getByLabelText("App-level token"), APP_TOKEN);
    await user.click(form.getByRole("button", { name: "Add channel" }));

    // Stored without another question; the warning goes with the fields.
    await user.click(await screen.findByRole("tab", { name: "Setup" }));
    expect(screen.queryByRole("note")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Replace" }));
    const replace = within(
      screen.getByRole("form", { name: "Replace credentials" }),
    );
    expect(replace.getByRole("note")).toHaveTextContent(/\bHTTP\b/u);
    await paste(user, replace.getByLabelText("Bot token"), `${BOT_TOKEN}-2`);
    await paste(
      user,
      replace.getByLabelText("App-level token"),
      `${APP_TOKEN}-2`,
    );
    engine.refuse = "invalid";
    await user.click(replace.getByRole("button", { name: "Replace" }));
    expect(await replace.findByRole("alert")).toHaveTextContent(
      "Slack refused this.",
    );
    // What was entered is still there to try again.
    await user.click(replace.getByRole("button", { name: "Replace" }));
    await waitFor(() => {
      expect(
        screen.queryByRole("form", { name: "Replace credentials" }),
      ).toBeNull();
    });

    const renewed = {
      id: connection(99).id,
      revision: 1,
      secrets: { token: `${BOT_TOKEN}-2`, app_token: `${APP_TOKEN}-2` },
    };
    expect(engine.changes).toMatchObject([
      { op: "save", secrets: { token: BOT_TOKEN, app_token: APP_TOKEN } },
      { op: "save", ...renewed },
      { op: "save", ...renewed },
    ]);
  });

  it.each(SECURE_ORIGINS)("gives no warning on %s", async (origin) => {
    openSecurely(origin);
    engine.connections = [connection(1)];
    const user = show();
    const form = await openAdd(user);
    expect(form.getByLabelText("Bot token")).toBeVisible();
    expect(form.queryByRole("note")).toBeNull();
    await user.click(form.getByRole("button", { name: "Cancel" }));

    await open(user, "Setup");
    await user.click(screen.getByRole("button", { name: "Replace" }));
    expect(screen.getByLabelText("Bot token")).toBeVisible();
    expect(screen.queryByRole("note")).toBeNull();
  });

  it("takes no credentials without the engine's key but still changes the rest", async () => {
    openOverHttp();
    engine.enabled = false;
    engine.connections = [connection(1)];
    const user = show();
    expect(await screen.findByText(/encryption key/u)).toBeVisible();
    expect(screen.getByRole("button", { name: "Add channel" })).toBeDisabled();
    expect(screen.queryByRole("note")).toBeNull();

    await open(user, "Setup");
    expect(screen.getByRole("button", { name: "Replace" })).toBeDisabled();
    await user.click(screen.getByRole("switch", { name: "Team on" }));
    await waitFor(() => {
      expect(engine.connections[0]?.config.enabled).toBe(false);
    });
    expect(engine.changes[0]).not.toHaveProperty("secrets");
  });

  it("adds pasted IDs, refuses a name, and drops a removed channel's rules", async () => {
    engine.connections = [
      connection(1, {
        rooms: [ROOM, OTHER_ROOM],
        overrides: { [ROOM]: api.defaultRules() },
      }),
    ];
    const user = show();
    await open(user);
    const users = screen.getByRole("textbox", { name: "User IDs" });
    await user.type(users, "someone{Enter}");
    expect(screen.getByRole("alert")).toHaveTextContent(
      "“someone” is not a Discord user ID.",
    );
    expect(engine.changes).toEqual([]);
    await user.clear(users);
    await user.type(users, `<@${USER}>{Enter}`);
    await waitFor(() => {
      expect(engine.connections[0]?.config.users).toEqual([USER]);
    });

    await user.click(
      screen.getByRole("button", { name: `Remove channel ${ROOM}` }),
    );
    await waitFor(() => {
      expect(engine.connections[0]?.config).toMatchObject({
        rooms: [OTHER_ROOM],
        users: [USER],
        overrides: {},
      });
    });
  });

  it("grants the answering bot nothing by itself until it is checked", async () => {
    engine.connections = [
      // Bot 9 was deleted: its grant goes with the next change.
      connection(1, {
        grants: [{ bot: 9, send: true, react: true, read: true }],
      }),
    ];
    const user = show();
    await open(user, "Bots");
    const helper = within(screen.getByRole("group", { name: "Helper" }));
    const read = helper.getByRole("checkbox", { name: "Read recent" });
    expect(read).not.toBeChecked();
    await user.click(read);
    await waitFor(() => {
      expect(engine.connections[0]?.config.grants).toEqual([
        { bot: 1, send: false, react: false, read: true },
      ]);
    });
    await user.click(read);
    await waitFor(() => {
      expect(engine.connections[0]?.config.grants).toEqual([]);
    });
  });

  const answeringBot = () =>
    screen.getByRole("combobox", { name: "Answering bot" });

  it("switches the answering bot once confirmed, sharing nothing with it", async () => {
    const shared = {
      ...api.defaultRules(),
      receive_only: false,
      memory: true,
      user_profile: true,
    };
    const stored = ready({
      grants: [
        { bot: 1, send: true, react: true, read: true },
        { bot: 2, send: true, react: false, read: false },
      ],
      rules: shared,
      overrides: { [ROOM]: { ...shared, keywords: ["help"] } },
      instructions: "Be brief.",
    });
    engine.connections = [stored];
    const user = show();
    await open(user, "Setup");
    expect(answeringBot()).toHaveDisplayValue("Helper");
    await user.selectOptions(answeringBot(), "Second");
    expect(
      screen.getByText(
        /does not see earlier conversations.*memory and profile are turned off/u,
      ),
    ).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Keep" }));
    expect(answeringBot()).toHaveDisplayValue("Helper");
    expect(answeringBot()).toHaveFocus();
    expect(engine.changes).toEqual([]);

    await user.selectOptions(answeringBot(), "Second");
    await user.click(screen.getByRole("button", { name: "Switch bot" }));
    const unshared = { ...shared, memory: false, user_profile: false };
    await waitFor(() => {
      expect(engine.changes).toEqual([
        {
          op: "save",
          id: stored.id,
          revision: 1,
          config: {
            ...stored.config,
            owner: 2,
            rules: unshared,
            overrides: { [ROOM]: { ...unshared, keywords: ["help"] } },
          },
        },
      ]);
    });
    expect(answeringBot()).toHaveDisplayValue("Second");
    expect(screen.queryByRole("button", { name: "Switch bot" })).toBeNull();
  });

  it("switches the bot of an incoming webhook, which has no memory to share", async () => {
    engine.connections = [connection(1, { provider: "incoming" })];
    const user = show();
    await open(user, "Setup", "Open Team, Incoming webhook");
    await user.selectOptions(answeringBot(), "Second");
    expect(
      screen.getByText(/events still waiting are dropped/u),
    ).not.toHaveTextContent(/memory|profile/u);
    await user.click(screen.getByRole("button", { name: "Switch bot" }));
    await waitFor(() => {
      expect(engine.connections[0]?.config).toEqual(
        api.newConfig("incoming", "Team", 2),
      );
    });
    await user.click(screen.getByRole("tab", { name: "Events" }));
    expect(
      screen.queryByRole("button", { name: "Memory and profile" }),
    ).toBeNull();
  });

  it("keeps the bot an outgoing webhook belongs to", async () => {
    engine.connections = [connection(1, { provider: "outgoing" })];
    const user = show();
    const form = await openAdd(user);
    expect(form.queryByText(/can’t be changed later/u)).toBeNull();
    await user.click(form.getByRole("button", { name: "Outgoing webhook" }));
    expect(form.getByText(/can’t be changed later/u)).toBeVisible();
    await user.click(form.getByRole("button", { name: "Cancel" }));

    await open(user, "Setup", "Open Team, Outgoing webhook");
    expect(screen.getByText("Belongs to")).toBeVisible();
    expect(
      screen.queryByRole("combobox", { name: "Answering bot" }),
    ).toBeNull();
  });

  it("shows a refused change until it is undone", async () => {
    engine.connections = [connection(1)];
    const user = show();
    await open(user, "Setup");
    const name = screen.getByRole("textbox", { name: "Name" });
    engine.refuse = "invalid";
    await user.clear(name);
    await user.type(name, "Renamed{Enter}");
    expect(await screen.findByRole("alert")).toHaveTextContent("Not saved");
    expect(name).toHaveValue("Renamed");
    await user.click(screen.getByRole("button", { name: "Undo change" }));
    expect(name).toHaveValue("Team");
    expect(screen.queryByRole("alert")).toBeNull();
    expect(engine.changes).toHaveLength(1);
  });

  /** Renames a channel another device renamed first; its reload is held. */
  async function conflict() {
    const stored = connection(1);
    engine.connections = [stored];
    const user = show();
    await open(user, "Setup");
    const name = screen.getByRole("textbox", { name: "Name" });
    await user.clear(name);
    await user.type(name, "Mine");
    const read = holdReads();
    const reads = engine.reads;
    engine.connections = [
      { ...stored, revision: 5, config: { ...stored.config, name: "Theirs" } },
    ];
    await user.keyboard("{Enter}");
    await waitFor(() => {
      expect(engine.changes).toHaveLength(1);
      expect(engine.reads).toBeGreaterThan(reads);
    });
    return { user, name, read };
  }
  const REPLACED = /changed on another device first/u;

  it("shows a conflicted change until the newer one is loaded", async () => {
    const { name, read } = await conflict();
    expect(name).toHaveValue("Mine");
    expect(screen.getByRole("switch", { name: "Mine on" })).toBeVisible();
    expect(screen.queryByText(REPLACED)).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();

    read.release();
    expect(await screen.findByText(REPLACED)).toBeVisible();
    expect(name).toHaveValue("Theirs");
    expect(screen.queryByText("Saving…")).toBeNull();
    expect(engine.changes).toHaveLength(1);
  });

  it("keeps a conflicted change as not saved when the reload fails", async () => {
    const { user, name, read } = await conflict();
    read.fail();
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "the newest settings could not be loaded",
    );
    expect(name).toHaveValue("Mine");
    expect(screen.queryByText("Saving…")).toBeNull();
    expect(screen.queryByText(REPLACED)).toBeNull();

    // Another try only loads: the change is never sent again.
    engine.holdRead = null;
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByText(REPLACED)).toBeVisible();
    expect(name).toHaveValue("Theirs");
    expect(screen.queryByRole("alert")).toBeNull();
    expect(engine.changes).toHaveLength(1);
  });

  it("says how to revive a channel whose device is gone, then removes it", async () => {
    engine.connections = [connection(1, {}, { status: "disabled" })];
    const user = show();
    expect(await screen.findByText("Not running")).toBeInTheDocument();
    await open(user, "Setup");
    expect(screen.getByText(/no longer paired/u)).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Remove channel" }));
    // The safe choice holds the focus, so Enter keeps the channel.
    await user.keyboard("{Enter}");
    expect(engine.changes).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Remove channel" }));
    await user.click(screen.getByRole("button", { name: "Remove" }));
    expect(await screen.findByText("No channels yet.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Add channel" })).toHaveFocus();
  });

  it("opens a ready channel on its answers, and moves between tabs by keyboard", async () => {
    engine.connections = [ready()];
    const user = show();
    await open(user);
    const tab = (name: string) => screen.getByRole("tab", { name });
    expect(tab("Answers")).toHaveAttribute("aria-selected", "true");
    expect(
      screen.getByRole("switch", { name: "Answer automatically" }),
    ).toBeVisible();
    expect(screen.queryByRole("textbox", { name: "User IDs" })).toBeNull();

    await user.click(tab("Answers"));
    await user.keyboard("{ArrowRight}");
    expect(tab("Access")).toHaveFocus();
    expect(screen.getByRole("tabpanel", { name: "Access" })).toBeVisible();
    // An ID typed but not added yet survives a look at another tab.
    await user.type(screen.getByRole("textbox", { name: "User IDs" }), "123");
    await user.click(tab("Setup"));
    await user.keyboard("{ArrowRight}{ArrowRight}");
    expect(screen.getByRole("textbox", { name: "User IDs" })).toHaveValue(
      "123",
    );
  });

  it("leads from tab to tab until the channel works", async () => {
    engine.connections = [ready({ users: [], rules: api.defaultRules() })];
    const user = show();
    await open(user, "Setup");
    await user.click(screen.getByRole("button", { name: "Add people" }));
    expect(screen.getByRole("tab", { name: "Access" })).toHaveFocus();
    // On its own tab the step needs no button.
    expect(screen.queryByRole("button", { name: "Add people" })).toBeNull();
    await user.type(
      screen.getByRole("textbox", { name: "User IDs" }),
      `${USER}{Enter}`,
    );

    await user.click(screen.getByRole("button", { name: "Set answers" }));
    expect(screen.getByText(/does not answer yet/u)).toBeInTheDocument();
    await user.click(
      screen.getByRole("switch", { name: "Answer automatically" }),
    );
    expect(screen.queryByText(/does not answer yet/u)).toBeNull();
    await waitFor(() => {
      expect(engine.connections[0]?.config).toMatchObject({
        users: [USER],
        rules: { receive_only: false },
      });
    });
  });

  it("sums each channel up in the list", async () => {
    engine.connections = [
      ready({ rooms: [ROOM, OTHER_ROOM] }),
      connection(2, { name: "New" }),
      connection(3, { name: "Posts", provider: "outgoing" }),
    ];
    show();
    expect(
      await screen.findByRole("button", { name: "Open Team, Discord" }),
    ).toHaveAccessibleDescription(
      "Discord · Helper · Answers mentions · 2 channels. Connected",
    );
    expect(
      screen.getByRole("button", { name: "Open New, Discord" }),
    ).toHaveAccessibleDescription(
      "Discord · Helper · Open to no one yet. Connected",
    );
    expect(
      screen.getByRole("button", { name: "Open Posts, Outgoing webhook" }),
    ).toHaveAccessibleDescription("Outgoing webhook · No bot can post yet. On");
  });

  it("returns to the opened row in the list", async () => {
    engine.connections = [
      connection(1),
      connection(2, { name: "Other", provider: "outgoing" }),
    ];
    const user = show();
    await open(user, "Bots", "Open Other, Outgoing webhook");
    expect(screen.getAllByRole("checkbox", { name: "Send" })).toHaveLength(2);
    // A webhook is only sent to: no people, rules, or reactions.
    expect(screen.queryByRole("textbox", { name: "User IDs" })).toBeNull();
    expect(screen.queryByRole("checkbox", { name: "React" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "All channels" }));
    expect(
      screen.getByRole("button", { name: "Open Other, Outgoing webhook" }),
    ).toHaveFocus();
  });
});
