import { create } from "@bufbuild/protobuf";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { openOverHttp, openSecurely, SECURE_ORIGINS } from "../../test/origin";
import { openOptions, pickOption } from "../../test/select";
import type { Bot } from "../connection";
import { RateRow } from "./ChannelRows";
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
const OTHER_USER = "300000000000000002";
const ROLE = "400000000000000001";
/** The platform's own ID of the bot in `connection`. */
const IDENTITY = "100000000000000001";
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
    identity: api.isChat(provider) ? IDENTITY : "",
    status: "connected",
    config: { ...api.closedConfig(provider, "Team", 1), ...change },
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
      grants: [{ ...api.noGrant(2), send: true, history: true }],
      overrides: {
        [ROOM]: {
          ...api.defaultRules(),
          keywords: ["help"],
          platform_history: true,
        },
      },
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
  function show(bots = BOTS) {
    render(
      <ChannelsPage engineKey={KEY} bots={bots} revision={0n} botId={2} />,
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

  it("adds a bot open to all as it stands", async () => {
    const user = show();
    const form = await openAdd(user);
    for (const name of [
      "All channels",
      "Everyone",
      "Mentions and replies",
      "Direct messages",
      "Read platform history",
      "Use memory",
      "Use your profile",
      "Use app tools",
    ]) {
      expect(form.getByRole("checkbox", { name })).toBeChecked();
    }
    expect(
      form.getByRole("button", { name: "On its own" }),
    ).toHaveAccessibleDescription("Send, React, Read history");

    await user.type(form.getByRole("textbox", { name: "Name" }), "Team");
    await paste(user, form.getByLabelText("Bot token"), "fake-token");
    await user.click(form.getByRole("button", { name: "Add channel" }));
    // Nothing is left to do: it opens on its answers.
    expect(await screen.findByRole("tab", { name: "Answers" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(engine.changes).toEqual([
      {
        op: "save",
        config: api.newConfig("discord", "Team", 2),
        secrets: { token: "fake-token", app_token: "" },
      },
    ]);
  });

  it("adds a Slack bot with only the access and grants chosen", async () => {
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

    expect(form.getByRole("checkbox", { name: "Use memory" })).toBeChecked();
    expect(
      form.getByRole("checkbox", { name: "Use your profile" }),
    ).toBeChecked();
    await paste(user, form.getByLabelText("App-level token"), APP_TOKEN);
    for (const name of ["All channels", "Everyone", "Mentions and replies"]) {
      await user.click(form.getByRole("checkbox", { name }));
    }
    await user.click(form.getByRole("button", { name: "On its own" }));
    expect(form.queryByRole("checkbox", { name: "Read recent" })).toBeNull();
    const own = form.getByRole("group", {
      name: "What Second can do on its own",
    });
    await user.click(within(own).getByRole("checkbox", { name: "React" }));
    await user.click(form.getByRole("button", { name: "Add channel" }));

    // The new channel opens where the next step is.
    expect(
      await screen.findByText(/No one can use this channel yet/u),
    ).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Member IDs" })).toBeVisible();
    const base = api.newConfig("slack", "Design", 2);
    expect(engine.changes).toEqual([
      {
        op: "save",
        config: {
          ...base,
          all_rooms: false,
          all_users: false,
          rules: { ...base.rules, mention: false, replied: false, dm: true },
          grants: [{ ...api.noGrant(2), send: true, history: true }],
        },
        secrets: { token: BOT_TOKEN, app_token: APP_TOKEN },
      },
    ]);
  });

  it.each(["discord", "slack"] as const)(
    "lets people opt out of memory and profile before adding %s",
    async (provider) => {
      const user = show();
      const form = await openAdd(user);
      if (provider === "slack") {
        await user.click(form.getByRole("button", { name: "Slack" }));
      }
      expect(form.getByRole("checkbox", { name: "Use memory" })).toBeChecked();
      expect(
        form.getByRole("checkbox", { name: "Use your profile" }),
      ).toBeChecked();
      await user.click(form.getByRole("checkbox", { name: "Use app tools" }));
      await user.click(form.getByRole("checkbox", { name: "Use memory" }));
      await user.type(form.getByRole("textbox", { name: "Name" }), "Team");
      await paste(user, form.getByLabelText("Bot token"), BOT_TOKEN);
      if (provider === "slack") {
        await paste(user, form.getByLabelText("App-level token"), APP_TOKEN);
      }
      await user.click(
        form.getByRole("checkbox", { name: "Use your profile" }),
      );
      await user.click(form.getByRole("button", { name: "Add channel" }));
      await waitFor(() => {
        expect(engine.changes).toHaveLength(1);
      });
      const config = engine.changes[0]?.config;
      expect(config?.rules).toMatchObject({
        ...api.OPEN_ANSWER_DEFAULTS,
        app_tools: false,
        memory: false,
        user_profile: false,
      });
      expect(config?.provider).toBe(provider);
    },
  );

  it.each([
    {
      off: ["Read platform history"],
      platform_history: false,
      own: { send: true, react: true, history: true },
    },
    {
      off: ["Read history"],
      platform_history: true,
      own: { send: true, react: true, history: false },
    },
    {
      off: ["Read platform history", "Send", "React", "Read history"],
      platform_history: false,
      own: null,
    },
  ])(
    "adds a bot with $off turned off, also once another bot is chosen",
    async ({ off, platform_history, own }) => {
      const user = show();
      const form = await openAdd(user);
      await user.click(form.getByRole("button", { name: "On its own" }));
      for (const name of off) {
        await user.click(form.getByRole("checkbox", { name }));
      }
      await pickOption(
        user,
        form.getByRole("combobox", { name: "Answering bot" }),
        "Helper",
      );
      await user.type(form.getByRole("textbox", { name: "Name" }), "Team");
      await paste(user, form.getByLabelText("Bot token"), "fake-token");
      await user.click(form.getByRole("button", { name: "Add channel" }));
      await waitFor(() => {
        expect(engine.changes).toHaveLength(1);
      });
      const base = api.newConfig("discord", "Team", 1);
      expect(engine.changes[0]?.config).toEqual({
        ...base,
        rules: { ...base.rules, platform_history },
        // Only the bot chosen last is granted anything.
        grants: own === null ? [] : [{ bot: 1, ...own }],
      });
    },
  );

  it("starts over with the history choices of another kind", async () => {
    const user = show();
    const form = await openAdd(user);
    const own = () => form.getByRole("button", { name: "On its own" });
    await user.click(own());
    for (const name of [
      "Read platform history",
      "Send",
      "React",
      "Read history",
    ]) {
      await user.click(form.getByRole("checkbox", { name }));
    }
    expect(own()).toHaveAccessibleDescription("Nothing");

    await user.click(form.getByRole("button", { name: "Outgoing webhook" }));
    expect(own()).toHaveAccessibleDescription("Send");
    expect(
      form.queryByRole("checkbox", { name: "Read platform history" }),
    ).toBeNull();

    await user.click(form.getByRole("button", { name: "Slack" }));
    expect(own()).toHaveAccessibleDescription("Send, React, Read history");
    expect(
      form.getByRole("checkbox", { name: "Read platform history" }),
    ).toBeChecked();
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

  const saved = () => engine.connections[0]?.config;

  it("keeps the allowed and the blocked lists apart", async () => {
    engine.connections = [ready({ roles: [ROLE] })];
    const user = show();
    await open(user, "Access");
    await user.click(screen.getByRole("switch", { name: "Everyone" }));
    // Whoever was allowed is not blocked now.
    const blocked = screen.getByRole("button", { name: "Blocked people" });
    expect(blocked).toHaveAccessibleDescription("None");
    expect(screen.queryByRole("textbox", { name: "User IDs" })).toBeNull();

    await user.click(blocked);
    await user.type(
      screen.getByRole("textbox", { name: "Blocked user IDs" }),
      `${OTHER_USER}{Enter}`,
    );
    await waitFor(() => {
      expect(saved()).toMatchObject({
        all_users: true,
        users: [USER],
        roles: [ROLE],
        blocked_users: [OTHER_USER],
        blocked_roles: [],
        // Letting everyone in opens no other channel.
        all_rooms: false,
      });
    });

    await user.click(screen.getByRole("switch", { name: "Everyone" }));
    expect(
      screen.getByRole("button", { name: `Remove user ${USER}` }),
    ).toBeVisible();
    expect(screen.queryByText(OTHER_USER)).toBeNull();
    await waitFor(() => {
      expect(saved()).toMatchObject({
        all_users: false,
        users: [USER],
        blocked_users: [OTHER_USER],
      });
    });
  });

  it("says that a blocked role does not count in direct messages", async () => {
    engine.connections = [
      ready({ all_users: true, rules: { ...ready().config.rules, dm: true } }),
    ];
    const user = show();
    await open(user, "Access");
    expect(screen.queryByText(/Blocked roles do not count/u)).toBeNull();
    await user.click(screen.getByRole("button", { name: "Blocked people" }));
    await user.type(
      screen.getByRole("textbox", { name: "Blocked role IDs" }),
      `<@&${ROLE}>{Enter}`,
    );
    expect(screen.getByText(/Blocked roles do not count/u)).toBeVisible();
    await waitFor(() => {
      expect(saved()?.blocked_roles).toEqual([ROLE]);
    });
  });

  it("asks before going back to the list removes a channel's own rules", async () => {
    const own = { ...ready().config.rules, keywords: ["help"] };
    engine.connections = [
      ready({ all_rooms: true, overrides: { [ROOM]: own, [OTHER_ROOM]: own } }),
    ];
    const user = show();
    await open(user, "Access");
    const all = screen.getByRole("switch", { name: "All channels" });
    await user.click(all);
    expect(screen.getByText(/own rules of 1 channel not/u)).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Keep all" }));
    expect(all).toHaveFocus();
    expect(all).toBeChecked();
    expect(engine.changes).toEqual([]);

    await user.click(all);
    await user.click(screen.getByRole("button", { name: "Use the list" }));
    expect(all).not.toBeChecked();
    await waitFor(() => {
      expect(saved()).toMatchObject({ all_rooms: false, rooms: [ROOM] });
    });
    expect(saved()?.overrides).toEqual({ [ROOM]: own });
  });

  it("blocks a channel and drops the rules it had of its own", async () => {
    engine.connections = [
      ready({ all_rooms: true, overrides: { [ROOM]: ready().config.rules } }),
    ];
    const user = show();
    await open(user, "Access");
    await user.click(screen.getByRole("button", { name: "Blocked channels" }));
    await user.type(
      screen.getByRole("textbox", { name: "Blocked channel IDs" }),
      `<#${ROOM}>{Enter}`,
    );
    await waitFor(() => {
      expect(saved()).toMatchObject({
        all_rooms: true,
        rooms: [ROOM],
        blocked_rooms: [ROOM],
      });
    });
    expect(saved()?.overrides).toEqual({});
    await user.click(
      screen.getByRole("button", { name: `Unblock channel ${ROOM}` }),
    );
    await waitFor(() => {
      expect(saved()?.blocked_rooms).toEqual([]);
    });
  });

  const limit = (name: string) => screen.getByRole("textbox", { name });
  /** Types `text` in place of what the field holds, and leaves it. */
  const enter = async (user: UserEvent, field: HTMLElement, text: string) => {
    await user.clear(field);
    if (text !== "") await user.type(field, text);
    await user.tab();
  };

  it("limits each person apart from the whole channel", async () => {
    engine.connections = [ready({ user_rate_minutes: 3 })];
    const user = show();
    await open(user, "Access");
    const person = screen.getByRole("combobox", { name: "Per person" });
    const total = screen.getByRole("combobox", { name: "In total" });
    expect(person.textContent).toBe("No limit");
    expect(total.textContent).toBe("No limit");
    expect(screen.queryByRole("textbox", { name: /minutes/u })).toBeNull();

    await pickOption(user, person, "Limited");
    await waitFor(() => {
      expect(saved()).toMatchObject({ user_rate: 5, user_rate_minutes: 3 });
    });
    await pickOption(user, total, "Limited");
    expect(limit("In total: messages")).toHaveValue("20");
    expect(limit("In total: minutes")).toHaveValue("1");
    await enter(user, limit("In total: messages"), "30");
    await user.clear(limit("In total: minutes"));
    await user.type(limit("In total: minutes"), "10{Enter}");
    await waitFor(() => {
      expect(saved()).toMatchObject({
        rate: 30,
        rate_minutes: 10,
        user_rate: 5,
        user_rate_minutes: 3,
      });
    });

    await pickOption(user, total, "No limit");
    expect(
      screen.queryByRole("textbox", { name: "In total: messages" }),
    ).toBeNull();
    await waitFor(() => {
      expect(saved()).toMatchObject({ rate: 0, rate_minutes: 10 });
    });
  });

  it("saves no limit out of range, and Escape brings the last one back", async () => {
    engine.connections = [ready({ rate: 20, rate_minutes: 5 })];
    const user = show();
    await open(user, "Access");
    const messages = limit("In total: messages");
    const minutes = limit("In total: minutes");
    for (const [field, value, bad, most] of [
      [messages, "20", ["0", "1001", "", "1.5"], "1000"],
      [minutes, "5", ["0", "1441", ""], "1440"],
    ] as const) {
      for (const text of bad) {
        await enter(user, field, text);
        expect(screen.getByRole("alert"), text).toHaveTextContent(
          `Enter a whole number from 1 to ${most}.`,
        );
        expect(field).toBeInvalid();
        expect(field).toHaveValue(text);
      }
      await user.type(field, "7{Escape}");
      expect(field).toHaveValue(value);
      expect(screen.queryByRole("alert")).toBeNull();
    }
    expect(engine.changes).toEqual([]);
  });

  it("follows a limit changed on another device, but not over one being typed", () => {
    const row = (rate: number, minutes: number) => (
      <RateRow
        label="Limit"
        rate={rate}
        minutes={minutes}
        start={20}
        onChange={() => undefined}
      />
    );
    const { rerender } = render(row(20, 1));
    const messages = limit("Limit: messages");
    const minutes = limit("Limit: minutes");
    fireEvent.change(messages, { target: { value: "3" } });
    fireEvent.change(minutes, { target: { value: "0" } });
    fireEvent.blur(minutes);
    expect(screen.getByRole("alert")).toBeVisible();
    rerender(row(40, 60));
    expect(messages).toHaveValue("3");
    // What was refused gives way to what holds now.
    expect(minutes).toHaveValue("60");
    expect(screen.queryByRole("alert")).toBeNull();
    fireEvent.keyDown(messages, { key: "Escape" });
    expect(messages).toHaveValue("40");
  });

  it("limits an incoming webhook in its setup", async () => {
    engine.connections = [connection(1, { provider: "incoming" })];
    const user = show();
    await open(user, "Setup", "Open Team, Incoming webhook");
    await pickOption(
      user,
      screen.getByRole("combobox", { name: "Limit" }),
      "Limited",
    );
    await enter(user, limit("Limit: minutes"), "60");
    await waitFor(() => {
      expect(saved()).toMatchObject({
        rate: 20,
        rate_minutes: 60,
        user_rate: 0,
      });
    });
  });

  it("shows the default sharing options in memory and profile", async () => {
    const { rules } = api.newConfig("discord", "Team", 1);
    engine.connections = [ready({ rules })];
    const user = show();
    await open(user, "Answers");
    await user.click(
      screen.getByRole("button", { name: "Memory and profile" }),
    );
    for (const name of [
      "Use app tools",
      "Use the bot’s memory",
      "Use your profile",
      "Also in channels",
    ]) {
      expect(screen.getByRole("switch", { name })).toBeChecked();
    }
  });

  describe("the permissions of one bot", () => {
    const SENDING = ["Upload files", "Send rich messages"];
    const SOURCES = [
      "Read files from nodes",
      "Use chat images and screenshots",
      "Fetch public HTTPS files",
      "Upload text or base64 files",
    ];
    const READING = [
      "Read attachments",
      "Get message links",
      "Read channel details",
    ];
    const ANSWERING = [
      "Edit messages",
      "Delete messages",
      "Pin messages",
      "Unpin messages",
      "Platform API",
    ];
    const GRANTS = ["Send", "React", "Read history"];
    const ALL = [...GRANTS, ...SENDING, ...SOURCES, ...READING, ...ANSWERING];

    const allowed = (name: string) => screen.getByRole("switch", { name });
    /** Which of the actions show as allowed now. */
    const allowedOf = (names: readonly string[]) =>
      names.filter(
        (name) => allowed(name).getAttribute("aria-checked") === "true",
      );
    const chooser = () => screen.getByRole("combobox", { name: "Bot" });
    const advanced = () =>
      screen.getByRole("button", { name: "Advanced rules" });

    it("shows one bot at a time, the answering one first, and grants only to it", async () => {
      const other = { bot: 9, send: true, react: true, history: true };
      engine.connections = [connection(1, { owner: 2, grants: [other] })];
      const user = show();
      await open(user, "Bots");
      expect(chooser()).toHaveTextContent("Second");
      expect(screen.getByText("Answers here")).toBeVisible();
      const options = await openOptions(user, chooser());
      expect(options.map(({ textContent }) => textContent)).toEqual([
        "Helper",
        "Second",
      ]);
      await pickOption(user, chooser(), "Helper");
      expect(screen.getByText("Another bot answers here")).toBeVisible();

      expect(allowed("Read history")).not.toBeChecked();
      await user.click(allowed("Read history"));
      expect(allowed("Read history")).toBeChecked();
      await waitFor(() => {
        expect(saved()?.grants).toEqual([
          other,
          { ...api.noGrant(1), history: true },
        ]);
      });
      // A saved change does not lead back to the answering bot.
      expect(chooser()).toHaveTextContent("Helper");
      await user.click(allowed("Read history"));
      await waitFor(() => {
        expect(saved()?.grants).toEqual([other]);
      });
    });

    it("offers no choice of bot when there is only one", async () => {
      engine.connections = [connection(1)];
      const user = show(BOTS.slice(0, 1));
      await open(user, "Bots");
      const section = within(
        screen.getByRole("region", { name: "Bot permissions" }),
      );
      expect(section.getByText("Helper")).toBeVisible();
      expect(section.queryByRole("combobox", { name: "Bot" })).toBeNull();
      expect(section.getByRole("switch", { name: "Send" })).toBeEnabled();
    });

    it.each([
      {
        what: "the answering bot",
        bot: "Second",
        grant: api.noGrant(1),
        on: [...SENDING, ...SOURCES, ...READING, ...ANSWERING],
      },
      { what: "another bot", bot: "Helper", grant: api.noGrant(1), on: [] },
      {
        what: "another bot that may send",
        bot: "Helper",
        grant: { ...api.noGrant(1), send: true },
        on: ["Send", ...SENDING, ...SOURCES],
      },
      {
        what: "another bot that may read history",
        bot: "Helper",
        grant: { ...api.noGrant(1), history: true },
        on: ["Read history", ...READING],
      },
    ])(
      "shows what $what may do without any rule",
      async ({ bot, grant, on }) => {
        engine.connections = [
          connection(1, {
            owner: 2,
            all_rooms: true,
            grants: [grant],
          }),
        ];
        const user = show();
        await open(user, "Bots");
        await pickOption(user, chooser(), bot);
        expect(allowedOf(ALL)).toEqual(on);
        expect(screen.queryByRole("button", { name: /^Reset / })).toBeNull();
        expect(advanced()).toHaveAccessibleDescription("None");
        expect(engine.changes).toEqual([]);
      },
    );

    it("lets the narrowest rule win, and resets one without touching the rest", async () => {
      engine.connections = [
        connection(1, {
          owner: 2,
          grants: [{ ...api.noGrant(1), history: true }],
          permissions: {
            "1": {
              "*": false,
              "messages.*": true,
              "messages.delete": false,
              "api.*": true,
            },
            "2": { "files.upload": true },
          },
        }),
      ];
      const user = show();
      await open(user, "Bots");
      await pickOption(user, chooser(), "Helper");
      expect(allowed("Edit messages")).toBeChecked();
      expect(allowed("Delete messages")).not.toBeChecked();
      expect(allowed("Platform API")).toBeChecked();
      // The rule for everything also wins over what a grant brings.
      expect(allowed("Read history")).toBeChecked();
      expect(allowed("Read attachments")).not.toBeChecked();
      // Only a rule for exactly this action can be reset here.
      expect(
        screen.queryByRole("button", { name: "Reset Edit messages" }),
      ).toBeNull();

      await user.click(
        screen.getByRole("button", { name: "Reset Delete messages" }),
      );
      expect(allowed("Delete messages")).toBeChecked();
      expect(
        screen.queryByRole("button", { name: "Reset Delete messages" }),
      ).toBeNull();
      await waitFor(() => {
        expect(saved()?.permissions).toEqual({
          "1": { "*": false, "messages.*": true, "api.*": true },
          "2": { "files.upload": true },
        });
      });
    });

    it("keeps a rule that equals the default until it is reset", async () => {
      engine.connections = [connection(1)];
      const user = show();
      await open(user, "Bots");
      await user.click(allowed("Edit messages"));
      await waitFor(() => {
        expect(saved()?.permissions).toEqual({
          "1": { "messages.edit": false },
        });
      });
      await user.click(allowed("Edit messages"));
      await waitFor(() => {
        expect(saved()?.permissions).toEqual({
          "1": { "messages.edit": true },
        });
      });
      await user.click(
        screen.getByRole("button", { name: "Reset Edit messages" }),
      );
      expect(allowed("Edit messages")).toBeChecked();
      await waitFor(() => {
        expect(saved()?.permissions).toBeUndefined();
      });
    });

    it("offers file sources only while files may be uploaded, and keeps their rules", async () => {
      engine.connections = [
        connection(1, {
          permissions: {
            "1": { "files.upload": false, "files.source.url": true },
          },
        }),
      ];
      const user = show();
      await open(user, "Bots");
      const expectNoSource = () => {
        for (const name of SOURCES) {
          expect(allowed(name), name).toBeDisabled();
          expect(allowed(name), name).not.toBeChecked();
        }
      };
      expectNoSource();

      await user.click(allowed("Upload files"));
      for (const name of SOURCES) expect(allowed(name), name).toBeEnabled();
      expect(allowedOf(SOURCES)).toEqual(SOURCES);
      await user.click(allowed("Read files from nodes"));
      await user.click(allowed("Upload files"));
      expectNoSource();
      await waitFor(() => {
        expect(saved()?.permissions).toEqual({
          "1": {
            "files.upload": false,
            "files.source.url": true,
            "files.source.node": false,
          },
        });
      });

      await user.click(allowed("Upload files"));
      expect(allowedOf(SOURCES)).toEqual(
        SOURCES.filter((name) => name !== "Read files from nodes"),
      );
    });

    it("allows the platform API apart from narrower rules, and says when it cannot be used", async () => {
      const blocks = { "api.chat.delete": false, "api.users.list": false };
      engine.connections = [
        connection(1, { permissions: { "2": blocks } }),
        connection(2, { name: "Open", all_rooms: true }),
      ];
      const user = show();
      await open(user, "Bots");
      await pickOption(user, chooser(), "Second");
      const unusable = /must allow all channels and block none/u;
      expect(screen.getByText(unusable)).toBeVisible();
      expect(allowed("Platform API")).not.toBeChecked();
      await user.click(allowed("Platform API"));
      expect(allowed("Platform API")).toBeChecked();
      await waitFor(() => {
        expect(saved()?.permissions).toEqual({
          "2": { ...blocks, "api.*": true },
        });
      });
      await user.click(
        screen.getByRole("button", { name: "Reset Platform API" }),
      );
      expect(allowed("Platform API")).not.toBeChecked();
      await waitFor(() => {
        expect(saved()?.permissions).toEqual({ "2": blocks });
      });

      await user.click(screen.getByRole("button", { name: "All channels" }));
      await open(user, "Bots", "Open Open, Discord");
      expect(allowed("Platform API")).toBeChecked();
      expect(screen.queryByText(unusable)).toBeNull();
    });

    it("adds, changes, and removes any rule in the advanced list", async () => {
      const others = { "api.*": false };
      engine.connections = [
        connection(1, {
          permissions: { "1": others, "2": { "messages.edit": true } },
        }),
      ];
      const user = show();
      await open(user, "Bots");
      await pickOption(user, chooser(), "Second");
      expect(advanced()).toHaveAttribute("aria-expanded", "false");
      expect(advanced()).toHaveAccessibleDescription("1 rule");
      expect(
        screen.queryByRole("textbox", { name: "Permission key" }),
      ).toBeNull();
      await user.click(advanced());
      const key = screen.getByRole("textbox", { name: "Permission key" });
      const add = async (node: string, rule: "Allow" | "Deny") => {
        await user.type(key, node);
        await pickOption(
          user,
          screen.getByRole("combobox", { name: "Rule" }),
          rule,
        );
        await user.click(screen.getByRole("button", { name: "Add rule" }));
        expect(key).toHaveValue("");
      };
      const ruleFor = (node: string) =>
        screen.getByRole("combobox", { name: `Rule for ${node}` });

      await add("api.chat.postmessage", "Deny");
      await add("messages.*", "Allow");
      expect(advanced()).toHaveAccessibleDescription("3 rules");
      // A rule for a group of actions shows on their switches.
      expect(allowed("Delete messages")).toBeChecked();
      expect(ruleFor("api.chat.postmessage")).toHaveTextContent("Deny");
      await pickOption(user, ruleFor("api.chat.postmessage"), "Allow");
      // An action with a switch of its own is listed, too.
      await pickOption(user, ruleFor("messages.edit"), "Deny");
      expect(allowed("Edit messages")).not.toBeChecked();
      await waitFor(() => {
        expect(saved()?.permissions).toEqual({
          "1": others,
          "2": {
            "messages.edit": false,
            "api.chat.postmessage": true,
            "messages.*": true,
          },
        });
      });

      await user.click(
        screen.getByRole("button", { name: "Remove messages.*" }),
      );
      expect(allowed("Delete messages")).not.toBeChecked();
      await user.click(
        screen.getByRole("button", { name: "Remove messages.edit" }),
      );
      await waitFor(() => {
        expect(saved()?.permissions).toEqual({
          "1": others,
          "2": { "api.chat.postmessage": true },
        });
      });
    });

    it("reports an invalid permission key without saving it, and carries none to another bot", async () => {
      engine.connections = [connection(1)];
      const user = show();
      await open(user, "Bots");
      await user.click(advanced());
      const key = () => screen.getByRole("textbox", { name: "Permission key" });
      for (const bad of ["api.bad-name", "api.*.list", "API.list", "api."]) {
        await user.clear(key());
        expect(screen.queryByRole("alert")).toBeNull();
        await user.type(key(), `${bad}{Enter}`);
        expect(screen.getByRole("alert"), bad).toHaveTextContent(
          "Use lowercase dot-separated letters, digits, or underscores",
        );
        expect(key()).toHaveValue(bad);
      }

      await pickOption(user, chooser(), "Second");
      expect(screen.queryByRole("alert")).toBeNull();
      await user.click(advanced());
      expect(key()).toHaveValue("");
      expect(engine.changes).toEqual([]);
    });

    it("keeps a refused permission while another bot is shown, and tries it again", async () => {
      engine.connections = [
        connection(1, { permissions: { "2": { "messages.pin": true } } }),
      ];
      const user = show();
      await open(user, "Bots");
      engine.refuse = "invalid";
      await user.click(allowed("Edit messages"));
      expect(await screen.findByRole("alert")).toHaveTextContent("Not saved");
      expect(allowed("Edit messages")).not.toBeChecked();
      expect(saved()?.permissions).toEqual({ "2": { "messages.pin": true } });

      await pickOption(user, chooser(), "Second");
      expect(screen.getByRole("alert")).toHaveTextContent("Not saved");
      expect(allowed("Pin messages")).toBeChecked();
      await user.click(screen.getByRole("button", { name: "Try again" }));
      await waitFor(() => {
        expect(saved()?.permissions).toEqual({
          "1": { "messages.edit": false },
          "2": { "messages.pin": true },
        });
      });
      expect(screen.queryByRole("alert")).toBeNull();
    });
  });

  const answeringBot = () =>
    screen.getByRole("combobox", { name: "Answering bot" });

  it("switches the answering bot once confirmed, keeping memory and profile but not history", async () => {
    const shared = {
      ...api.defaultRules(),
      receive_only: false,
      platform_history: true,
      memory: true,
      user_profile: true,
    };
    const stored = ready({
      grants: [
        { bot: 1, send: true, react: true, history: true },
        { ...api.noGrant(2), send: true },
      ],
      rules: shared,
      overrides: { [ROOM]: { ...shared, keywords: ["help"] } },
      instructions: "Be brief.",
    });
    engine.connections = [stored];
    const user = show();
    await open(user, "Setup");
    expect(answeringBot().textContent).toBe("Helper");
    await pickOption(user, answeringBot(), "Second");
    expect(screen.getByText(/Earlier conversations.*dropped/u)).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Keep" }));
    expect(answeringBot().textContent).toBe("Helper");
    expect(answeringBot()).toHaveFocus();
    expect(engine.changes).toEqual([]);

    await pickOption(user, answeringBot(), "Second");
    await user.click(screen.getByRole("button", { name: "Switch bot" }));
    const kept = { ...shared, platform_history: false };
    await waitFor(() => {
      expect(engine.changes).toEqual([
        {
          op: "save",
          id: stored.id,
          revision: 1,
          config: {
            ...stored.config,
            owner: 2,
            rules: kept,
            overrides: { [ROOM]: { ...kept, keywords: ["help"] } },
          },
        },
      ]);
    });
    expect(answeringBot().textContent).toBe("Second");
    expect(screen.queryByRole("button", { name: "Switch bot" })).toBeNull();
  });

  it("closes an open list of bots before Escape answers the question", async () => {
    engine.connections = [ready()];
    const user = show();
    await open(user, "Setup");
    await pickOption(user, answeringBot(), "Second");
    await openOptions(user, answeringBot());
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(screen.getByRole("button", { name: "Switch bot" })).toBeVisible();
    expect(answeringBot().textContent).toBe("Second");

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("button", { name: "Switch bot" })).toBeNull();
    expect(answeringBot().textContent).toBe("Helper");
    expect(answeringBot()).toHaveFocus();
    expect(engine.changes).toEqual([]);
  });

  it("switches the bot of an incoming webhook, which has no memory to share", async () => {
    engine.connections = [connection(1, { provider: "incoming" })];
    const user = show();
    await open(user, "Setup", "Open Team, Incoming webhook");
    await pickOption(user, answeringBot(), "Second");
    expect(
      screen.getByText(/Events still waiting are dropped/u),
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
      "the channels changed on another device",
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
      connection(4, {
        ...api.newConfig("slack", "Open", 2),
        blocked_rooms: ["C0EXAMPLE1"],
        blocked_users: ["U0EXAMPLE1"],
        // Not in use while everyone is let in.
        users: ["U0EXAMPLE2"],
      }),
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
    expect(
      screen.getByRole("button", { name: "Open Open, Slack" }),
    ).toHaveAccessibleDescription(
      "Slack · Second · Answers mentions · Everyone in all channels, 2 blocked. Connected",
    );
  });

  it("returns to the opened row in the list", async () => {
    engine.connections = [
      connection(1),
      connection(2, { name: "Other", provider: "outgoing" }),
    ];
    const user = show();
    await open(user, "Bots", "Open Other, Outgoing webhook");
    expect(screen.getAllByRole("checkbox", { name: "Send" })).toHaveLength(2);
    // A webhook is only sent to: no people, rules, reactions, or permissions.
    expect(screen.queryByRole("textbox", { name: "User IDs" })).toBeNull();
    expect(screen.queryByRole("checkbox", { name: "React" })).toBeNull();
    expect(screen.queryByRole("combobox", { name: "Bot" })).toBeNull();
    expect(screen.queryByRole("switch", { name: "Upload files" })).toBeNull();
    const second = within(screen.getByRole("group", { name: "Second" }));
    await user.click(second.getByRole("checkbox", { name: "Send" }));
    await waitFor(() => {
      expect(engine.connections[1]?.config.grants).toEqual([
        { ...api.noGrant(2), send: true },
      ]);
    });
    await user.click(screen.getByRole("button", { name: "All channels" }));
    expect(
      screen.getByRole("button", { name: "Open Other, Outgoing webhook" }),
    ).toHaveFocus();
  });
});
