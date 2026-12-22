import { create } from "@bufbuild/protobuf";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { openOverHttp, openSecurely, SECURE_ORIGINS } from "../../test/origin";
import type { Bot } from "../connection";
import { BotIntegrations } from "./BotIntegrations";
import * as api from "./integrations";
import { IntegrationsPage } from "./IntegrationsPage";
import { POLL_MS } from "./McpPage";
import { settingsRevisions } from "./revisions";

/** Not real keys; the first only proves which device a request is from. */
const KEY = "fake-device-key-for-tests-only";
const API_KEY = "ak_fake-project-key-for-tests";
const LINK = "https://connect.composio.dev/link/fake-link";

const HOME = "1".repeat(32);
const ACME = "2".repeat(32);

const BOTS: readonly Bot[] = [
  { id: 1, name: "Helper", sessionId: 11n },
  { id: 2, name: "Second", sessionId: 12n },
];

interface StoredAccount {
  id: string;
  profile_id: string;
  app: string;
  label: string;
  identity: string | null;
  status: string;
  bot_ids: number[] | null;
  confirm_bot_ids: number[];
  imported?: boolean;
}

/** A connection the Composio project already has. */
interface StoredConnection {
  id: string;
  profile_id: string;
  app: string;
  identity: string | null;
  alias: string | null;
  /** The Composio User ID to type first, or null when none is needed. */
  owner: string | null;
  /** The engine leaves it out of its page: unusable, or already added. */
  hidden: boolean;
}

type Body = Record<string, unknown>;

/** An in-memory engine for `/api/integrations`. */
const engine = {
  enabled: true,
  profiles: [] as { id: string; name: string; provider: string }[],
  accounts: [] as StoredAccount[],
  /** What the projects already hold. */
  existing: [] as StoredConnection[],
  /** How many of them one page holds. */
  page: 50,
  /** What the next polls answer; the last one repeats. */
  polls: [] as Body[],
  disconnected: { revoked: true, deleted: true },
  /** Refusals by op, each used once. */
  refuse: new Map<string, { status: number; error: string }>(),
  /** Settled before an op is answered. */
  hold: new Map<string, Promise<void>>(),
  sent: [] as Body[],
  down: false,
};

function json(status: number, value: unknown): Response {
  return new Response(JSON.stringify(value), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function account(
  number: number,
  label: string,
  fields: Partial<StoredAccount> = {},
): StoredAccount {
  return {
    id: `app_${number.toString(16).padStart(32, "0")}`,
    profile_id: HOME,
    app: "gmail",
    label,
    identity: `${label.toLowerCase()}@example.com`,
    status: "connected",
    bot_ids: [1],
    confirm_bot_ids: [],
    ...fields,
  };
}

function connection(
  id: string,
  fields: Partial<StoredConnection> = {},
): StoredConnection {
  return {
    id,
    profile_id: HOME,
    app: "gmail",
    identity: null,
    alias: null,
    owner: null,
    hidden: false,
    ...fields,
  };
}

async function handle(path: string, init: RequestInit): Promise<Response> {
  if (new Headers(init.headers).get("Authorization") !== `Bearer ${KEY}`) {
    return json(401, { error: "unauthorized" });
  }
  if (path !== "/api/integrations") return json(404, { error: "not_found" });
  if (init.method === "GET") {
    return engine.down
      ? json(503, { error: "unavailable" })
      : json(200, {
          enabled: engine.enabled,
          profiles: engine.profiles,
          accounts: engine.accounts,
        });
  }
  const body = JSON.parse(init.body as string) as Body;
  engine.sent.push(body);
  const op = String(body["op"]);
  await engine.hold.get(op);
  const refused = engine.refuse.get(op);
  if (refused !== undefined) {
    engine.refuse.delete(op);
    return json(refused.status, { error: refused.error });
  }
  const found = engine.accounts.find((entry) => entry.id === body["id"]);
  switch (op) {
    case "add_profile":
      engine.profiles.push({
        id: HOME,
        name: String(body["name"]),
        provider: "composio",
      });
      return json(200, { id: HOME });
    case "remove_profile":
      engine.profiles = engine.profiles.filter(
        (entry) => entry.id !== body["id"],
      );
      engine.accounts = engine.accounts.filter(
        (entry) => entry.profile_id !== body["id"],
      );
      return json(200, { ok: true });
    case "apps": {
      const search = String(body["search"]).toLowerCase();
      return json(200, {
        apps: [
          { slug: "gmail", name: "Gmail" },
          { slug: "github", name: "GitHub" },
        ].filter((app) => app.name.toLowerCase().includes(search)),
        next_cursor: null,
      });
    }
    case "existing": {
      const from = Number(body["cursor"] ?? 0);
      const held = engine.existing.filter(
        (entry) => entry.profile_id === body["profile_id"],
      );
      const end = from + engine.page;
      return json(200, {
        accounts: held
          .slice(from, end)
          .filter((entry) => !entry.hidden)
          .map(({ id, app, identity, alias, owner }) => ({
            id,
            app,
            identity,
            alias,
            needs_user_id: owner !== null,
          })),
        next_cursor: end < held.length ? String(end) : null,
      });
    }
    case "import": {
      const chosen = engine.existing.find(
        (entry) =>
          !entry.hidden &&
          entry.id === body["id"] &&
          entry.profile_id === body["profile_id"],
      );
      if (chosen === undefined) return json(409, { error: "conflict" });
      // Leaving the bots out must never mean "all bots".
      if (
        !("bot_ids" in body) ||
        (chosen.owner !== null && body["user_id"] !== chosen.owner)
      ) {
        return json(400, { error: "invalid" });
      }
      const number = 100 + engine.accounts.length;
      const stored = account(number, String(body["label"]), {
        profile_id: chosen.profile_id,
        app: chosen.app,
        identity: chosen.identity,
        bot_ids: body["bot_ids"] as number[] | null,
        imported: true,
      });
      engine.accounts.push(stored);
      chosen.hidden = true;
      return json(200, { id: stored.id });
    }
    case "start":
      return json(200, { attempt: "fake-attempt", url: LINK });
    case "poll": {
      const next =
        engine.polls.length > 1 ? engine.polls.shift() : engine.polls[0];
      return json(200, next);
    }
    case "finish": {
      const id = account(9, "").id;
      const renewed = engine.polls[0]?.["same_account"] === true;
      if (renewed) {
        engine.accounts = engine.accounts.map((entry) => ({
          ...entry,
          status: "connected",
        }));
      } else {
        engine.accounts.push(
          account(9, String(body["label"]), {
            identity: engine.polls[0]?.["identity"] as string | null,
            bot_ids: body["bot_ids"] as number[] | null,
          }),
        );
      }
      return json(200, { id, old_connection_kept: renewed });
    }
    case "assign":
      if (found !== undefined) found.bot_ids = body["bot_ids"] as number[];
      return json(200, { ok: true });
    case "rename":
      if (found !== undefined) found.label = String(body["label"]);
      return json(200, { ok: true });
    case "confirm":
      if (found !== undefined) found.confirm_bot_ids = [];
      return json(200, { ok: true });
    case "disconnect":
      if (body["revoke"] === false || engine.disconnected.deleted) {
        engine.accounts = engine.accounts.filter((entry) => entry !== found);
      } else if (found !== undefined) {
        found.status = "revocation_failed";
        found.bot_ids = [];
      }
      return json(
        200,
        body["revoke"] === false
          ? { revoked: false, deleted: false }
          : engine.disconnected,
      );
    default:
      return json(200, { ok: true });
  }
}

/** The requests sent for `op`, in order. */
function sent(op: string): Body[] {
  return engine.sent.filter((body) => body["op"] === op);
}

function ready(identity: string | null, same = false): Body {
  return { status: "ready", identity, same_account: same };
}

const PENDING: Body = {
  status: "pending",
  identity: null,
  same_account: false,
};

function Page({ revision = 0n }: { readonly revision?: bigint }) {
  return (
    <IntegrationsPage
      engineKey={KEY}
      bots={BOTS}
      revision={revision}
      botId={2}
    />
  );
}

function row(name: string) {
  return screen.findByRole("group", { name: `Account ${name}` });
}

/** From the page to the sign-in link of an app. */
async function pick(user: UserEvent, app: string) {
  await user.click(await screen.findByRole("button", { name: "Connect app" }));
  await user.click(await screen.findByRole("button", { name: app }));
  return screen.findByRole("link", { name: `Sign in to ${app}` });
}

/** Lets the next check of the sign-in run. */
async function poll() {
  await act(() => vi.advanceTimersByTimeAsync(POLL_MS));
}

/** Holds the answers to `op` back until the returned function is called. */
function hold(op: string): () => void {
  let release: () => void = () => undefined;
  engine.hold.set(
    op,
    new Promise<void>((resolve) => {
      release = resolve;
    }),
  );
  return release;
}

/** Lets every request sent so far be answered and shown. */
async function settled() {
  await act(async () => {
    await Promise.all(
      vi.mocked(fetch).mock.results.map((result) => result.value as unknown),
    );
    await vi.advanceTimersByTimeAsync(POLL_MS);
  });
}

/** Fills a field as people do with keys and IDs. */
async function paste(user: UserEvent, field: HTMLElement, text: string) {
  await user.clear(field);
  await user.paste(text);
}

beforeEach(() => {
  engine.enabled = true;
  engine.profiles = [{ id: HOME, name: "Home", provider: "composio" }];
  engine.accounts = [];
  engine.existing = [];
  engine.page = 50;
  engine.polls = [PENDING];
  engine.disconnected = { revoked: true, deleted: true };
  engine.refuse = new Map();
  engine.hold = new Map();
  engine.sent = [];
  engine.down = false;
  vi.useFakeTimers({ shouldAdvanceTime: true });
  vi.stubGlobal(
    "fetch",
    vi.fn((path: string, init: RequestInit) => handle(path, init)),
  );
});

afterEach(() => {
  vi.useRealTimers();
});

function setup() {
  return userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
}

describe("integrations API", () => {
  it("refuses a malformed account instead of guessing its access", async () => {
    engine.accounts = [account(1, "Work", { bot_ids: null })];
    const good = await api.getIntegrations(KEY);
    expect(good.accounts[0]?.botIds).toBeNull();

    for (const bad of [
      { bot_ids: undefined },
      { bot_ids: [0] },
      { status: "active" },
      { id: "1".repeat(32) },
      { identity: undefined },
      { confirm_bot_ids: undefined },
      { imported: "yes" },
    ]) {
      engine.accounts = [
        { ...account(1, "Work"), ...bad } as unknown as StoredAccount,
      ];
      await expect(api.getIntegrations(KEY)).rejects.toMatchObject({
        code: "invalid",
      });
    }
  });

  it("refuses a malformed existing connection instead of offering it", async () => {
    const good = {
      id: "ca_Work-1",
      app: "gmail",
      identity: null,
      alias: null,
      needs_user_id: false,
    };
    const answer = (entry: object) => {
      vi.stubGlobal(
        "fetch",
        vi.fn(() =>
          Promise.resolve(json(200, { accounts: [entry], next_cursor: null })),
        ),
      );
      return api.getExisting(KEY, HOME, null);
    };
    await expect(answer(good)).resolves.toEqual({
      accounts: [good],
      next_cursor: null,
    });
    for (const bad of [
      { id: "ca/1" },
      { app: "Gmail" },
      { identity: undefined },
      // Whether an ID must be typed is never guessed.
      { needs_user_id: undefined },
    ]) {
      await expect(answer({ ...good, ...bad })).rejects.toMatchObject({
        code: "invalid",
      });
    }
  });

  it("links only to Composio's own https pages", async () => {
    for (const url of [
      "javascript:alert(1)",
      "http://connect.composio.dev/link/x",
      "https://connect.composio.dev.example.com/link/x",
      "https://notcomposio.dev/link/x",
      "https://user:pass@connect.composio.dev/link/x",
      "https://connect.composio.dev:8443/link/x",
    ]) {
      vi.stubGlobal(
        "fetch",
        vi.fn(() => Promise.resolve(json(200, { attempt: "a", url }))),
      );
      await expect(
        api.startConnect(KEY, HOME, "gmail", null),
      ).rejects.toMatchObject({ code: "invalid" });
    }
  });

  it("follows integration changes, not the chat's account choices", () => {
    const event = (cursor: bigint, text: string) =>
      create(EventSchema, {
        cursor,
        kind: "settings_changed",
        text,
        actorId: 1n,
      });
    expect(
      settingsRevisions([
        event(1n, "integrations"),
        event(2n, "integration_choices"),
        event(3n, "mcp"),
      ]).integrations,
    ).toBe(1n);
  });

  it("names apps the way people know them", () => {
    expect(api.appName("gmail")).toBe("Gmail");
    expect(api.appName("github")).toBe("GitHub");
    expect(api.appName("active_campaign")).toBe("Active Campaign");
    expect(api.appName("constructor")).toBe("Constructor");
  });
});

describe("connecting", () => {
  it("goes from a pasted key to an account of the chat's bot", async () => {
    engine.profiles = [];
    const user = setup();
    render(<Page />);

    const field = await screen.findByLabelText("Project API key");
    expect(field).toHaveAttribute("type", "password");
    expect(
      screen.getByRole("link", { name: "Get a key from Composio" }),
    ).toHaveAttribute("href", api.COMPOSIO_KEYS_URL);
    expect(screen.getByText(/Composio is a cloud service/u)).toBeVisible();
    await paste(user, field, ` ${API_KEY} `);
    await user.keyboard("{Enter}");

    // Straight on to the app, with nothing else to press.
    const dialog = await screen.findByRole("dialog", {
      name: "Connect an app",
    });
    expect(sent("add_profile")).toEqual([
      {
        op: "add_profile",
        provider: "composio",
        name: "Composio 1",
        api_key: API_KEY,
      },
    ]);
    await within(dialog).findByRole("button", { name: "GitHub" });
    await user.type(
      within(dialog).getByRole("searchbox", { name: "App" }),
      "gma",
    );
    await waitFor(() => {
      expect(screen.queryByRole("button", { name: "GitHub" })).toBeNull();
    });
    await user.click(within(dialog).getByRole("button", { name: "Gmail" }));

    const link = await screen.findByRole("link", { name: "Sign in to Gmail" });
    expect(link).toHaveAttribute("href", LINK);
    expect(link).toHaveAttribute("target", "_blank");
    expect(link).toHaveAttribute("rel", "noopener noreferrer");

    engine.polls = [ready("dana@example.com")];
    await poll();
    expect(
      await screen.findByText("Connected as dana@example.com"),
    ).toBeInTheDocument();
    expect(sent("finish")).toEqual([]);
    expect(screen.getByRole("checkbox", { name: "Second" })).toBeChecked();
    expect(screen.getByRole("checkbox", { name: "Helper" })).not.toBeChecked();
    await user.clear(screen.getByRole("textbox", { name: "Label" }));
    await user.type(
      screen.getByRole("textbox", { name: "Label" }),
      "Work{Enter}",
    );

    const added = await row("Gmail · Work");
    expect(added).toHaveTextContent("dana@example.com · Composio 1");
    expect(sent("finish")).toEqual([
      { op: "finish", attempt: "fake-attempt", label: "Work", bot_ids: [2] },
    ]);
    expect(sent("cancel")).toEqual([]);
    // Neither the key nor the sign-in page stays anywhere in the browser.
    expect(document.body.innerHTML).not.toContain(API_KEY);
    expect(document.body.innerHTML).not.toContain(LINK);
    expect(localStorage.length + sessionStorage.length).toBe(0);
  });

  it("does not send a user key and explains a key Composio refuses", async () => {
    engine.profiles = [];
    const user = setup();
    render(<Page />);
    const field = await screen.findByLabelText("Project API key");

    await user.type(field, "uak_fake-user-key{Enter}");
    expect(screen.getByRole("alert")).toHaveTextContent("This is a user key");
    expect(engine.sent).toEqual([]);

    engine.refuse.set("add_profile", { status: 400, error: "invalid" });
    await paste(user, field, API_KEY);
    await user.keyboard("{Enter}");
    expect(
      await screen.findByText(/Composio refused this key/u),
    ).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("takes no key and starts no sign-in without the engine's key", async () => {
    openOverHttp();
    engine.profiles = [];
    engine.enabled = false;
    const { rerender } = render(<Page />);
    expect(
      await screen.findByText(/Integrations are off/u),
    ).toBeInTheDocument();
    expect(screen.queryByLabelText("Project API key")).toBeNull();
    expect(screen.queryByRole("note")).toBeNull();

    engine.profiles = [{ id: HOME, name: "Home", provider: "composio" }];
    engine.accounts = [account(1, "Work", { status: "reconnect" })];
    rerender(<Page revision={1n} />);
    const names = [
      "Connect app",
      "Replace key of Home",
      "Reconnect Gmail · Work",
    ];
    for (const name of names) {
      expect(await screen.findByRole("button", { name })).toBeDisabled();
    }

    engine.enabled = true;
    rerender(<Page revision={2n} />);
    for (const name of names) {
      await waitFor(() => {
        expect(screen.getByRole("button", { name })).toBeEnabled();
      });
    }
  });

  it("adds a key over plain HTTP with a warning only, then signs in", async () => {
    openOverHttp();
    engine.profiles = [];
    const user = setup();
    render(<Page />);
    const form = await screen.findByRole("form", { name: "Connect Composio" });
    expect(within(form).getByRole("note")).toHaveTextContent(/\bHTTP\b/u);
    await paste(user, within(form).getByLabelText("Project API key"), API_KEY);
    await user.keyboard("{Enter}");

    // The key is stored without another question.
    await user.click(await screen.findByRole("button", { name: "Gmail" }));
    expect(
      await screen.findByRole("link", { name: "Sign in to Gmail" }),
    ).toHaveAttribute("href", LINK);
    expect(sent("add_profile")).toEqual([
      {
        op: "add_profile",
        provider: "composio",
        name: "Composio 1",
        api_key: API_KEY,
      },
    ]);
    // Nothing secret is entered here any more.
    expect(screen.queryByRole("note")).toBeNull();
  });

  it("replaces a key over plain HTTP with a warning only, then reconnects", async () => {
    openOverHttp();
    engine.accounts = [account(1, "Work", { status: "reconnect" })];
    const user = setup();
    render(<Page />);
    await user.click(
      await screen.findByRole("button", { name: "Replace key of Home" }),
    );
    const dialog = within(await screen.findByRole("dialog"));
    expect(dialog.getByRole("note")).toHaveTextContent(/\bHTTP\b/u);
    await paste(user, dialog.getByLabelText("Project API key"), API_KEY);
    await user.keyboard("{Enter}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(sent("replace_key")).toEqual([
      { op: "replace_key", id: HOME, api_key: API_KEY },
    ]);
    expect(screen.queryByRole("note")).toBeNull();

    await user.click(
      await screen.findByRole("button", { name: "Reconnect Gmail · Work" }),
    );
    expect(
      await screen.findByRole("link", { name: "Sign in to Gmail" }),
    ).toHaveAttribute("href", LINK);
  });

  it.each(SECURE_ORIGINS)("gives no warning on %s", async (origin) => {
    openSecurely(origin);
    engine.profiles = [];
    const user = setup();
    const { rerender } = render(<Page />);
    expect(await screen.findByLabelText("Project API key")).toBeVisible();
    expect(screen.queryByRole("note")).toBeNull();

    engine.profiles = [{ id: HOME, name: "Home", provider: "composio" }];
    engine.accounts = [account(1, "Work")];
    rerender(<Page revision={1n} />);
    await user.click(
      await screen.findByRole("button", { name: "Replace key of Home" }),
    );
    const dialog = within(await screen.findByRole("dialog"));
    expect(dialog.getByLabelText("Project API key")).toBeVisible();
    expect(dialog.queryByRole("note")).toBeNull();
  });

  it("drops the sign-in when the dialog closes, also while it starts", async () => {
    const user = setup();
    render(<Page />);
    await pick(user, "Gmail");
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(sent("cancel")).toEqual([
        { op: "cancel", attempt: "fake-attempt" },
      ]);
    });
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Connect app" })).toHaveFocus();
    });
    const polls = sent("poll").length;
    await poll();
    expect(sent("poll")).toHaveLength(polls);

    const release = hold("start");
    await user.click(screen.getByRole("button", { name: "Connect app" }));
    await user.click(await screen.findByRole("button", { name: "Gmail" }));
    await user.keyboard("{Escape}");
    expect(sent("cancel")).toHaveLength(1);
    release();
    await waitFor(() => {
      expect(sent("cancel")).toHaveLength(2);
    });
  });

  it("keeps waiting through an outage and keeps a sign-in whose label is refused", async () => {
    const user = setup();
    render(<Page />);
    await pick(user, "Gmail");

    engine.refuse.set("poll", { status: 503, error: "unavailable" });
    await poll();
    expect(
      screen.getByRole("link", { name: "Sign in to Gmail" }),
    ).toBeInTheDocument();
    engine.polls = [ready("dana@example.com")];
    await poll();

    engine.refuse.set("finish", { status: 409, error: "conflict" });
    await user.click(
      await screen.findByRole("button", { name: "Add account" }),
    );
    expect(
      await screen.findByText(/Another account has this label/u),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Add account" }));
    expect(await row("Gmail · Account 1")).toBeInTheDocument();
    expect(sent("start")).toHaveLength(1);
  });

  it("points out an identity that is already connected in the profile", async () => {
    engine.accounts = [account(1, "Work")];
    const user = setup();
    render(<Page />);
    await row("Gmail · Work");
    await pick(user, "Gmail");
    engine.polls = [ready("Work@example.com")];
    await poll();

    expect(
      await screen.findByText(/is already connected as Gmail · Work/u),
    ).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Add account" })).toBeNull();
    engine.polls = [PENDING];
    await user.click(
      screen.getByRole("button", { name: "Use another account" }),
    );
    expect(
      await screen.findByRole("link", { name: "Sign in to Gmail" }),
    ).toBeInTheDocument();
    expect(sent("finish")).toEqual([]);
  });

  it("reconnects the same account by itself and reports what Composio kept", async () => {
    engine.accounts = [account(1, "Work", { status: "reconnect" })];
    const user = setup();
    render(<Page />);
    const work = await row("Gmail · Work");
    expect(work).toHaveTextContent("Reconnect needed");
    await user.click(
      within(work).getByRole("button", { name: "Reconnect Gmail · Work" }),
    );
    await screen.findByRole("link", { name: "Sign in to Gmail" });
    expect(sent("start")).toEqual([
      {
        op: "start",
        profile_id: HOME,
        app: "gmail",
        reconnect_id: account(1, "").id,
      },
    ]);

    engine.polls = [ready("work@example.com", true)];
    await poll();
    expect(
      await screen.findByText(/Composio still holds the earlier sign-in/u),
    ).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).toBeNull();
    const renewed = await row("Gmail · Work");
    await waitFor(() => {
      expect(renewed).not.toHaveTextContent("Reconnect needed");
    });
  });

  it("makes a reconnect as someone else a new account without bots", async () => {
    engine.accounts = [account(1, "Work", { status: "reconnect" })];
    const user = setup();
    render(<Page />);
    await user.click(
      within(await row("Gmail · Work")).getByRole("button", {
        name: "Reconnect Gmail · Work",
      }),
    );
    await screen.findByRole("link", { name: "Sign in to Gmail" });
    engine.polls = [ready("other@example.com")];
    await poll();

    const form = await screen.findByRole("form", { name: "New account" });
    expect(screen.getByText(/new account without bots/u)).toBeInTheDocument();
    expect(within(form).queryByRole("checkbox")).toBeNull();
    // The label of the old account stays its own.
    const label = within(form).getByRole("textbox", { name: "Label" });
    await user.clear(label);
    await user.type(label, "work{Enter}");
    expect(within(form).getByRole("alert")).toHaveTextContent(
      "already has this label",
    );
    await user.clear(label);
    await user.type(label, "Other{Enter}");

    expect(await row("Gmail · Other")).toHaveTextContent("No bots");
    expect(await row("Gmail · Work")).toHaveTextContent("Reconnect needed");
    expect(sent("finish")).toEqual([
      { op: "finish", attempt: "fake-attempt", label: "Other", bot_ids: [] },
    ]);
  });
});

describe("existing connections", () => {
  /** Opens the dialog of the page and waits for a listed connection. */
  async function choose(user: UserEvent, name: string) {
    await user.click(
      await screen.findByRole("button", { name: "Connect app" }),
    );
    await user.click(await screen.findByRole("button", { name }));
    return within(await screen.findByRole("form", { name: "New account" }));
  }

  it("goes from the first key to one of them without a sign-in", async () => {
    engine.profiles = [];
    engine.existing = [
      connection("ca_work", { identity: "dana@example.com" }),
      connection("ca_code", { app: "github", alias: "calm_fox" }),
    ];
    const user = setup();
    render(<Page />);
    await paste(user, await screen.findByLabelText("Project API key"), API_KEY);
    await user.keyboard("{Enter}");

    const list = within(
      await screen.findByRole("list", { name: "Existing connections" }),
    );
    expect(
      list.getByRole("button", { name: "GitHub calm_fox" }),
    ).toBeInTheDocument();
    expect(screen.queryByRole("searchbox", { name: "App" })).toBeNull();
    await user.click(
      list.getByRole("button", { name: "Gmail dana@example.com" }),
    );

    // Choosing it adds nothing yet; its bots are the user's choice.
    const form = within(
      await screen.findByRole("form", { name: "New account" }),
    );
    expect(sent("import")).toEqual([]);
    expect(form.queryByLabelText("Composio User ID")).toBeNull();
    expect(form.getByRole("checkbox", { name: "Second" })).toBeChecked();
    expect(form.getByRole("checkbox", { name: "Helper" })).not.toBeChecked();
    await user.click(form.getByRole("checkbox", { name: "Second" }));
    await user.click(form.getByRole("checkbox", { name: "Helper" }));
    await paste(user, form.getByRole("textbox", { name: "Label" }), "Work");
    await user.click(form.getByRole("button", { name: "Add account" }));

    expect(await row("Gmail · Work")).toHaveTextContent(
      "dana@example.com · Composio 1",
    );
    expect(sent("import")).toEqual([
      {
        op: "import",
        profile_id: HOME,
        id: "ca_work",
        app: "gmail",
        identity: "dana@example.com",
        label: "Work",
        bot_ids: [1],
      },
    ]);
    for (const op of ["start", "finish", "cancel"]) {
      expect(sent(op)).toEqual([]);
    }
    expect(document.body.innerHTML).not.toContain(API_KEY);
  });

  it("adds several of a saved profile, each with its own access", async () => {
    engine.existing = [
      connection("ca_one", { identity: "one@example.com" }),
      connection("ca_two", { identity: "two@example.com" }),
    ];
    const user = setup();
    render(<Page />);

    let form = await choose(user, "Gmail one@example.com");
    await user.click(form.getByRole("button", { name: "All bots" }));
    await user.click(form.getByRole("button", { name: "Add account" }));
    expect(await row("Gmail · Account 1")).toHaveTextContent("All bots");

    form = await choose(user, "Gmail two@example.com");
    await user.click(form.getByRole("checkbox", { name: "Second" }));
    await user.click(form.getByRole("button", { name: "Add account" }));
    expect(await row("Gmail · Account 2")).toHaveTextContent("No bots");

    // No bots and all bots are never mixed up.
    expect(sent("import")).toMatchObject([
      { id: "ca_one", bot_ids: null },
      { id: "ca_two", bot_ids: [] },
    ]);
  });

  it("asks for the Composio User ID only where one is needed", async () => {
    engine.existing = [
      connection("ca_private", { alias: "calm_fox", owner: "user-7" }),
    ];
    const user = setup();
    render(<Page />);
    const form = await choose(user, "Gmail calm_fox");
    const add = form.getByRole("button", { name: "Add account" });

    await user.click(add);
    expect(
      await screen.findByText("Enter the Composio User ID."),
    ).toBeInTheDocument();
    expect(sent("import")).toEqual([]);

    const field = form.getByRole("textbox", { name: "Composio User ID" });
    await paste(user, field, "user-8");
    await user.click(add);
    expect(
      await screen.findByText(/did not confirm this User ID/u),
    ).toBeInTheDocument();
    expect(engine.accounts).toEqual([]);

    await paste(user, field, "user-7");
    await user.click(add);
    expect(await row("Gmail · Account 1")).toBeInTheDocument();
    expect(sent("import").map((body) => body["user_id"])).toEqual([
      "user-8",
      "user-7",
    ]);
    expect(document.body.innerHTML).not.toContain("user-7");
  });

  it("goes past pages without a usable one and loads more on request", async () => {
    engine.page = 1;
    engine.existing = [
      connection("ca_used", { identity: "used@example.com", hidden: true }),
      connection("ca_work", { identity: "dana@example.com" }),
      connection("ca_code", { app: "github", identity: "dana" }),
    ];
    const user = setup();
    render(<Page />);
    await user.click(
      await screen.findByRole("button", { name: "Connect app" }),
    );
    expect(
      await screen.findByRole("button", { name: "Gmail dana@example.com" }),
    ).toBeInTheDocument();
    expect(screen.queryByRole("searchbox", { name: "App" })).toBeNull();

    await user.click(screen.getByRole("button", { name: "More connections" }));
    expect(
      await screen.findByRole("button", { name: "GitHub dana" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Gmail dana@example.com" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "More connections" }),
    ).toBeNull();
  });

  it("offers a new sign-in without waiting for them", async () => {
    engine.existing = [connection("ca_work", { identity: "dana@example.com" })];
    const release = hold("existing");
    const user = setup();
    render(<Page />);
    await user.click(
      await screen.findByRole("button", { name: "Connect app" }),
    );
    await user.click(screen.getByRole("button", { name: "Connect new" }));
    await user.click(await screen.findByRole("button", { name: "Gmail" }));
    const link = await screen.findByRole("link", { name: "Sign in to Gmail" });

    // The late answer does not take the sign-in away.
    release();
    await settled();
    expect(link).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Gmail dana@example.com" }),
    ).toBeNull();
    expect(sent("start")).toHaveLength(1);
    expect(sent("import")).toEqual([]);
  });

  it("asks again after a failure, with a new sign-in still in reach", async () => {
    engine.existing = [connection("ca_work", { identity: "dana@example.com" })];
    engine.refuse.set("existing", { status: 503, error: "unavailable" });
    const user = setup();
    render(<Page />);
    await user.click(
      await screen.findByRole("button", { name: "Connect app" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      /could not be reached/u,
    );
    expect(screen.getByRole("button", { name: "Connect new" })).toBeEnabled();

    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(
      await screen.findByRole("button", { name: "Gmail dana@example.com" }),
    ).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("says so when there is none to choose", async () => {
    const user = setup();
    render(<Page />);
    await user.click(
      await screen.findByRole("button", { name: "Connect app" }),
    );
    await screen.findByRole("searchbox", { name: "App" });
    await user.click(screen.getByRole("button", { name: "Use existing" }));
    expect(
      await screen.findByText(/No other connections in this project/u),
    ).toBeInTheDocument();
  });

  it("never offers one profile's connections under another", async () => {
    engine.profiles.push({ id: ACME, name: "Acme", provider: "composio" });
    engine.existing = [
      connection("ca_home", { identity: "home@example.com" }),
      connection("ca_acme", { identity: "acme@example.com", profile_id: ACME }),
    ];
    const releaseHome = hold("existing");
    const user = setup();
    render(<Page />);
    await user.click(
      await screen.findByRole("button", { name: "Connect app" }),
    );
    await waitFor(() => {
      expect(sent("existing")).toHaveLength(1);
    });

    // Home answers only after Acme was chosen and answered.
    engine.hold.delete("existing");
    const profile = screen.getByRole("combobox", { name: "Profile" });
    await user.selectOptions(profile, "Acme");
    const acme = await screen.findByRole("button", {
      name: "Gmail acme@example.com",
    });
    releaseHome();
    await settled();
    expect(acme).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Gmail home@example.com" }),
    ).toBeNull();

    // A shown list goes at once, not when the next one arrives.
    const releaseAgain = hold("existing");
    await user.selectOptions(profile, "Home");
    expect(
      screen.queryByRole("button", { name: "Gmail acme@example.com" }),
    ).toBeNull();
    releaseAgain();
    await screen.findByRole("button", { name: "Gmail home@example.com" });

    await user.selectOptions(profile, "Acme");
    await user.click(
      await screen.findByRole("button", { name: "Gmail acme@example.com" }),
    );
    await user.click(screen.getByRole("button", { name: "Add account" }));
    expect(await row("Gmail · Account 1")).toHaveTextContent(
      "acme@example.com · Acme",
    );
    expect(sent("import")).toMatchObject([{ profile_id: ACME, id: "ca_acme" }]);
  });

  it("adds nothing through a profile that is gone by then", async () => {
    engine.profiles.push({ id: ACME, name: "Acme", provider: "composio" });
    engine.existing = [connection("ca_work", { identity: "dana@example.com" })];
    const user = setup();
    const { rerender } = render(<Page />);
    const form = await choose(user, "Gmail dana@example.com");

    engine.profiles = engine.profiles.filter((entry) => entry.id === ACME);
    rerender(<Page revision={1n} />);
    await waitFor(() => {
      // The page is hidden from assistive technology below the dialog.
      expect(
        screen.queryByRole("group", { name: "Profile Home", hidden: true }),
      ).toBeNull();
    });
    await user.click(form.getByRole("button", { name: "Add account" }));
    expect(
      await screen.findByText(/This profile was removed/u),
    ).toBeInTheDocument();
    expect(sent("import")).toEqual([]);
  });
});

describe("the app search", () => {
  it("keeps the listed apps through a new search, not another profile", async () => {
    engine.profiles.push({ id: ACME, name: "Acme", provider: "composio" });
    const user = setup();
    render(<Page />);
    await user.click(
      await screen.findByRole("button", { name: "Connect app" }),
    );
    const github = await screen.findByRole("button", { name: "GitHub" });

    let release = hold("apps");
    await user.type(screen.getByRole("searchbox", { name: "App" }), "git");
    await waitFor(() => {
      expect(sent("apps").at(-1)).toMatchObject({ search: "git" });
    });
    expect(github).toBeDisabled();
    expect(screen.getByRole("button", { name: "Gmail" })).toBeDisabled();
    release();
    await waitFor(() => {
      expect(screen.queryByRole("button", { name: "Gmail" })).toBeNull();
    });
    expect(github).toBeInTheDocument();

    release = hold("apps");
    await user.selectOptions(
      screen.getByRole("combobox", { name: "Profile" }),
      "Acme",
    );
    expect(github).not.toBeInTheDocument();
    release();
    expect(
      await screen.findByRole("button", { name: "GitHub" }),
    ).toBeInTheDocument();
  });
});

describe("connected accounts", () => {
  it("saves access of one account only, the newest choice last", async () => {
    engine.accounts = [account(1, "Work"), account(2, "Personal")];
    const user = setup();
    render(<Page />);
    const work = await row("Gmail · Work");
    await user.click(
      within(work).getByRole("button", { name: "Access for Gmail · Work" }),
    );
    const release = hold("assign");
    await user.click(within(work).getByRole("checkbox", { name: "Second" }));
    await user.click(within(work).getByRole("checkbox", { name: "Helper" }));
    release();

    await waitFor(() => {
      expect(sent("assign")).toEqual([
        { op: "assign", id: account(1, "").id, bot_ids: [1, 2] },
        { op: "assign", id: account(1, "").id, bot_ids: [2] },
      ]);
    });
    expect(await within(work).findByText("Saved.")).toBeInTheDocument();
    expect(
      within(work).getByRole("checkbox", { name: "Helper" }),
    ).not.toBeChecked();
    expect(engine.accounts[1]?.bot_ids).toEqual([1]);

    await user.click(within(work).getByRole("button", { name: "All bots" }));
    expect(sent("assign")).toHaveLength(2);
    await user.click(
      within(work).getByRole("button", { name: "Allow all bots" }),
    );
    await waitFor(() => {
      expect(engine.accounts[0]?.bot_ids).toBeNull();
    });
  });

  it("never shows a failed revocation as removed, and retries it", async () => {
    engine.accounts = [account(1, "Work")];
    engine.disconnected = { revoked: false, deleted: false };
    const user = setup();
    render(<Page />);
    await user.click(
      within(await row("Gmail · Work")).getByRole("button", {
        name: "Disconnect Gmail · Work",
      }),
    );
    expect(screen.getByRole("button", { name: "Keep" })).toHaveFocus();
    await user.click(
      screen.getByRole("button", { name: "Remove and revoke access" }),
    );

    const held = await row("Gmail · Work");
    expect(
      await within(held).findByText(/Still connected at Composio/u),
    ).toBeInTheDocument();
    expect(
      within(held).queryByRole("button", { name: "Access for Gmail · Work" }),
    ).toBeNull();

    // Deleted there, but the app may still trust Composio.
    engine.disconnected = { revoked: false, deleted: true };
    await user.click(
      within(held).getByRole("button", {
        name: "Try again to revoke Gmail · Work",
      }),
    );
    expect(
      await screen.findByText(/Gmail may still trust Composio/u),
    ).toBeInTheDocument();
    await waitFor(() => {
      expect(
        screen.queryByRole("group", { name: "Account Gmail · Work" }),
      ).toBeNull();
    });
    expect(sent("disconnect")).toEqual([
      { op: "disconnect", id: account(1, "").id, revoke: true },
      { op: "disconnect", id: account(1, "").id, revoke: true },
    ]);
  });

  it("removes an account from croffle alone without asking Composio", async () => {
    engine.accounts = [account(1, "Work"), account(2, "Personal")];
    const user = setup();
    render(<Page />);
    await user.click(
      within(await row("Gmail · Work")).getByRole("button", {
        name: "Disconnect Gmail · Work",
      }),
    );
    expect(
      screen.getByText(/Gmail still trusts Composio/u),
    ).toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: "Remove from croffle" }),
    );
    await waitFor(() => {
      expect(
        screen.queryByRole("group", { name: "Account Gmail · Work" }),
      ).toBeNull();
    });
    expect(await row("Gmail · Personal")).toBeInTheDocument();
    expect(sent("disconnect")).toEqual([
      { op: "disconnect", id: account(1, "").id, revoke: false },
    ]);
  });

  it("leaves an added connection's sign-in to Composio", async () => {
    engine.accounts = [
      account(1, "Work", { imported: true }),
      account(2, "Old", { imported: true, status: "reconnect" }),
    ];
    const user = setup();
    render(<Page />);

    // An ended sign-in is repaired there, never replaced from here.
    const old = within(await row("Gmail · Old"));
    expect(old.getByText(/Repair it in Composio/u)).toBeInTheDocument();
    expect(old.queryByRole("button", { name: /Reconnect/u })).toBeNull();

    // Label and bots are croffle's own.
    const work = within(await row("Gmail · Work"));
    await user.click(work.getByRole("button", { name: "Edit Gmail · Work" }));
    expect(work.getByRole("button", { name: "Save label" })).toBeEnabled();
    expect(work.queryByRole("button", { name: "Sign in again" })).toBeNull();
    await user.click(
      work.getByRole("button", { name: "Access for Gmail · Work" }),
    );
    await user.click(work.getByRole("checkbox", { name: "Second" }));
    expect(await work.findByText("Saved.")).toBeInTheDocument();
    expect(engine.accounts[0]?.bot_ids).toEqual([1, 2]);

    await user.click(work.getByRole("button", { name: "Remove Gmail · Work" }));
    expect(
      work.queryByRole("button", { name: "Remove and revoke access" }),
    ).toBeNull();
    await user.click(work.getByRole("button", { name: "Remove from croffle" }));
    await waitFor(() => {
      expect(
        screen.queryByRole("group", { name: "Account Gmail · Work" }),
      ).toBeNull();
    });
    expect(sent("disconnect")).toEqual([
      { op: "disconnect", id: account(1, "").id, revoke: false },
    ]);
    expect(sent("start")).toEqual([]);
  });

  it("asks per bot before the account that is left is used by itself", async () => {
    engine.accounts = [account(1, "Personal", { confirm_bot_ids: [1, 99] })];
    const user = setup();
    render(<Page />);
    // A bot that no longer exists is not asked about.
    await user.click(
      await screen.findByRole("button", {
        name: "Use Personal without asking",
      }),
    );
    await waitFor(() => {
      expect(
        screen.queryByRole("button", { name: "Use Personal without asking" }),
      ).toBeNull();
    });
    expect(sent("confirm")).toEqual([
      { op: "confirm", id: account(1, "").id, bot_id: 1 },
    ]);
  });

  it("names the accounts that stay at Composio before a profile goes", async () => {
    engine.profiles.push({ id: ACME, name: "Acme", provider: "composio" });
    engine.accounts = [
      account(1, "Work"),
      account(2, "Team", { profile_id: ACME }),
    ];
    const user = setup();
    render(<Page />);
    await user.click(
      await screen.findByRole("button", { name: "Remove profile Home" }),
    );
    const question = screen.getByRole("group", { name: /^Remove Home\?/u });
    expect(question).toHaveTextContent("Gmail · Work");
    expect(question).not.toHaveTextContent("Team");
    await user.click(
      within(question).getByRole("button", { name: "Remove profile" }),
    );
    await waitFor(() => {
      expect(screen.queryByRole("group", { name: "Profile Home" })).toBeNull();
    });
    expect(await row("Gmail · Team")).toBeInTheDocument();
  });

  it("keeps the old key when the new one is of another project", async () => {
    engine.accounts = [account(1, "Work")];
    const user = setup();
    render(<Page />);
    await user.click(
      await screen.findByRole("button", { name: "Replace key of Home" }),
    );
    engine.refuse.set("replace_key", { status: 409, error: "conflict" });
    await paste(user, screen.getByLabelText("Project API key"), API_KEY);
    await user.keyboard("{Enter}");
    expect(
      await screen.findByText(/The old key stays in use/u),
    ).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Replace key" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(sent("replace_key")).toHaveLength(2);
  });

  it("follows another device and keeps the last list through an outage", async () => {
    const user = setup();
    const { rerender } = render(<Page />);
    expect(
      await screen.findByText("No apps connected yet."),
    ).toBeInTheDocument();

    engine.accounts = [account(1, "Work")];
    rerender(<Page revision={3n} />);
    expect(await row("Gmail · Work")).toBeInTheDocument();

    engine.down = true;
    rerender(<Page revision={4n} />);
    expect(
      await screen.findByText(/Could not refresh the integrations/u),
    ).toBeInTheDocument();
    expect(await row("Gmail · Work")).toBeInTheDocument();

    engine.down = false;
    engine.accounts = [account(1, "Work"), account(2, "Personal")];
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(await row("Gmail · Personal")).toBeInTheDocument();
  });
});

describe("a bot's connected accounts", () => {
  it("lists only what this bot can use and follows changes", async () => {
    engine.accounts = [
      account(1, "Work", { bot_ids: [2] }),
      account(2, "Personal", { bot_ids: null, status: "reconnect" }),
      account(3, "Other", { bot_ids: [1] }),
      account(4, "Old", { bot_ids: null, status: "revocation_failed" }),
    ];
    const { rerender } = render(
      <BotIntegrations engineKey={KEY} revision={0n} botId={2} />,
    );
    const list = await screen.findByRole("list", {
      name: "Connected accounts",
    });
    const names = () =>
      within(list)
        .getAllByRole("listitem")
        .map((item) => item.textContent);
    expect(names()).toEqual([
      "Gmail · Workwork@example.com · Home",
      "Gmail · Personalpersonal@example.com · HomeReconnect needed",
    ]);

    engine.accounts = [
      account(2, "Personal", { bot_ids: null, confirm_bot_ids: [2] }),
    ];
    rerender(<BotIntegrations engineKey={KEY} revision={1n} botId={2} />);
    await waitFor(() => {
      expect(names()).toEqual([
        "Gmail · Personalpersonal@example.com · HomeAsks before use",
      ]);
    });
  });

  it("adds nothing to the page while no account is connected", async () => {
    const { container } = render(
      <BotIntegrations engineKey={KEY} revision={0n} botId={2} />,
    );
    await waitFor(() => {
      expect(fetch).toHaveBeenCalled();
    });
    await act(() => Promise.resolve());
    expect(container).toBeEmptyDOMElement();
  });
});
