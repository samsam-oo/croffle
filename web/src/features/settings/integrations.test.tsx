import { create } from "@bufbuild/protobuf";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { openOverHttp, openSecurely, SECURE_ORIGINS } from "../../test/origin";
import { openOptions, pickOption } from "../../test/select";
import type { Bot } from "../connection";
import { BotIntegrations } from "./BotIntegrations";
import * as api from "./integrations";
import { IntegrationsPage } from "./IntegrationsPage";
import { POLL_MS } from "./McpPage";
import { settingsRevisions } from "./revisions";

/** Not real keys; the first only proves which device a request is from. */
const KEY = "fake-device-key-for-tests-only";
const API_KEY = "ak_fake-project-key-for-tests";
const USER_KEY = "uak_fake-user-key-for-tests";
const OTHER_USER_KEY = "uak_fake-other-user-key-for-tests";
const LINK = "https://connect.composio.dev/link/fake-link";

const HOME = "1".repeat(32);
const ACME = "2".repeat(32);
/** The profile a user key adds. */
const MINE = "3".repeat(32);

const STUDIO = { id: "org_fakeStudio", name: "Studio" };
const FAMILY = { id: "org_fakeFamily", name: "Family" };
const CLUB = { id: "org_fakeClub", name: "Club" };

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
  /** Why the engine refuses to add it, or null when it can be added. */
  reason: string | null;
  /** Malformed, so the engine leaves it out of its page. */
  hidden: boolean;
}

type Body = Record<string, unknown>;

/** An in-memory engine for `/api/integrations`. */
const engine = {
  enabled: true,
  profiles: [] as { id: string; name: string; provider: string }[],
  accounts: [] as StoredAccount[],
  /** The organizations each user key is a member of. */
  organizations: new Map<string, readonly api.Organization[]>(),
  /** What the projects already hold. */
  existing: [] as StoredConnection[],
  /** How many of them one page holds. */
  page: 50,
  /** Where every page after the first says to go on, if not the next one. */
  repeat: null as string | null,
  /** What the next polls answer; the last one repeats. */
  polls: [] as Body[],
  disconnected: { revoked: true, deleted: true },
  /** The sign-in page the next start answers. */
  link: LINK,
  /** Refusals by op, or by `op:cursor` for a later page, each used once. */
  refuse: new Map<string, { status: number; error: string }>(),
  /** Settled before an op, or the page `op:cursor`, is answered. */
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
    reason: null,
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
  const step =
    typeof body["cursor"] === "string" ? `${op}:${body["cursor"]}` : op;
  await engine.hold.get(step);
  const refused = engine.refuse.get(step);
  if (refused !== undefined) {
    engine.refuse.delete(step);
    return json(refused.status, { error: refused.error });
  }
  const found = engine.accounts.find((entry) => entry.id === body["id"]);
  switch (op) {
    case "add_profile": {
      const key = String(body["api_key"]);
      const personal = key.startsWith("uak_");
      const id = personal ? MINE : HOME;
      if (personal) {
        const member = engine.organizations.get(key) ?? [];
        const chosen = body["org_id"];
        if (chosen === undefined && member.length > 1) {
          return json(200, { organizations: member });
        }
        if (
          member.length === 0 ||
          (chosen !== undefined && !member.some((org) => org.id === chosen))
        ) {
          return json(400, { error: "invalid" });
        }
      } else if ("org_id" in body) {
        return json(400, { error: "invalid" });
      }
      engine.profiles.push({
        id,
        name: String(body["name"]),
        provider: personal ? "composio_personal" : "composio",
      });
      return json(200, { id });
    }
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
      const next = end < held.length ? String(end) : null;
      return json(200, {
        accounts: held
          .slice(from, end)
          .filter((entry) => !entry.hidden)
          .map(({ id, app, identity, alias, owner, reason }) => ({
            id,
            app,
            identity,
            alias,
            needs_user_id: owner !== null,
            ...(reason === null ? {} : { reason }),
          })),
        next_cursor: from > 0 ? (engine.repeat ?? next) : next,
      });
    }
    case "import": {
      const chosen = engine.existing.find(
        (entry) =>
          entry.reason === null &&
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
      chosen.reason = "added";
      return json(200, { id: stored.id });
    }
    case "start":
      return json(200, { attempt: "fake-attempt", url: engine.link });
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

/** From the page to the start of signing in to an app. */
async function start(user: UserEvent, app: string) {
  await user.click(await screen.findByRole("button", { name: "Connect app" }));
  await user.click(await screen.findByRole("button", { name: app }));
}

/** From the page to the sign-in link of an app. */
async function pick(user: UserEvent, app: string) {
  await start(user, app);
  return screen.findByRole("link", { name: `Sign in to ${app}` });
}

/**
 * Shows the page in the native app; the returned mock is its native side,
 * which opens every page asked for, or refuses with `refusal`.
 */
function openInApp(refusal?: string) {
  const native = vi.fn<(command: string, args?: unknown) => Promise<unknown>>();
  if (refusal === undefined) native.mockResolvedValue(null);
  else native.mockRejectedValue(refusal);
  vi.stubGlobal("isTauri", true);
  mockIPC(native);
  return native;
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
  engine.organizations = new Map([[USER_KEY, [STUDIO]]]);
  engine.existing = [];
  engine.page = 50;
  engine.repeat = null;
  engine.polls = [PENDING];
  engine.disconnected = { revoked: true, deleted: true };
  engine.link = LINK;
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
  clearMocks();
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
    await expect(
      answer({ ...good, reason: "disabled" }),
    ).resolves.toMatchObject({ accounts: [{ reason: "disabled" }] });
    // An app that can never be connected is only shown, never offered.
    for (const app of ["composio_search", "a".repeat(65), "a".repeat(128)]) {
      await expect(
        answer({ ...good, app, reason: "unavailable" }),
      ).resolves.toMatchObject({ accounts: [{ app, reason: "unavailable" }] });
      await expect(answer({ ...good, app })).rejects.toMatchObject({
        code: "invalid",
      });
    }
    for (const bad of [
      { id: "ca/1" },
      { app: "Gmail" },
      { app: "Gmail", reason: "unavailable" },
      { app: "a".repeat(129), reason: "unavailable" },
      { identity: undefined },
      // Whether an ID must be typed is never guessed.
      { needs_user_id: undefined },
      // Nor does a reason nobody knows make it one that can be added.
      { reason: "revoked" },
      { reason: null },
    ]) {
      await expect(answer({ ...good, ...bad })).rejects.toMatchObject({
        code: "invalid",
      });
    }
  });

  it("refuses a malformed organization choice instead of offering it", async () => {
    const answer = (reply: object) => {
      vi.stubGlobal(
        "fetch",
        vi.fn(() => Promise.resolve(json(200, reply))),
      );
      return api.addProfile(KEY, "Mine", USER_KEY);
    };
    await expect(answer({ id: MINE })).resolves.toEqual({ id: MINE });
    // Composio's organization IDs do not all start with "org_".
    const other = { id: "ok_fakeFamily", name: "Family" };
    await expect(answer({ organizations: [STUDIO, other] })).resolves.toEqual({
      organizations: [STUDIO, other],
    });
    for (const bad of [
      {},
      { id: MINE, organizations: [STUDIO, FAMILY] },
      // One organization is no choice: the engine takes it by itself.
      { organizations: [] },
      { organizations: [STUDIO] },
      { organizations: [STUDIO, STUDIO] },
      { organizations: [STUDIO, { id: "org_foo/bar", name: "Family" }] },
      { organizations: [STUDIO, { id: FAMILY.id }] },
    ]) {
      await expect(answer(bad)).rejects.toMatchObject({ code: "invalid" });
    }
  });

  it("links only to Composio's own https sign-in pages", async () => {
    for (const url of [
      "javascript:alert(1)",
      "http://connect.composio.dev/link/x",
      "https://connect.composio.dev.example.com/link/x",
      "https://notcomposio.dev/link/x",
      "https://composio.dev/link/x",
      "https://docs.composio.dev/link/x",
      "https://user:pass@connect.composio.dev/link/x",
      "https://connect.composio.dev:8443/link/x",
      "https://connect.composio.dev/",
      "https://connect.composio.dev/link/",
      "https://connect.composio.dev/link/../x",
      "https://connect.composio.dev/other/link/x",
      "https://connect.composio.dev/link/x#part",
      "https://connect.composio.dev/link/x#",
    ]) {
      engine.link = url;
      await expect(
        api.startConnect(KEY, HOME, "gmail", null),
        url,
      ).rejects.toMatchObject({ code: "invalid" });
    }
    for (const url of [
      LINK,
      "https://app.composio.dev/link/x",
      "https://connect.composio.dev/link/x?from=croffle",
    ]) {
      engine.link = url;
      await expect(
        api.startConnect(KEY, HOME, "gmail", null),
      ).resolves.toMatchObject({ url });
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

    const field = await screen.findByLabelText("API key");
    expect(field).toHaveAttribute("type", "password");
    expect(
      screen.getByRole("link", { name: "Get a key from Composio" }),
    ).toHaveAttribute("href", api.COMPOSIO_KEYS_URL);
    expect(
      screen.getByRole("link", { name: "How to get a user API key" }),
    ).toHaveAttribute(
      "href",
      expect.stringMatching(/^https:\/\/docs\.composio\.dev\//u),
    );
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
    expect(added).toHaveTextContent("dana@example.com · via Composio 1");
    expect(screen.getByRole("list", { name: "App accounts" })).toContainElement(
      added,
    );
    expect(sent("finish")).toEqual([
      { op: "finish", attempt: "fake-attempt", label: "Work", bot_ids: [2] },
    ]);
    expect(sent("cancel")).toEqual([]);
    // Neither the key nor the sign-in page stays anywhere in the browser.
    expect(document.body.innerHTML).not.toContain(API_KEY);
    expect(document.body.innerHTML).not.toContain(LINK);
    expect(localStorage.length + sessionStorage.length).toBe(0);
  });

  it("asks for a missing key and explains one Composio refuses", async () => {
    engine.profiles = [];
    const user = setup();
    render(<Page />);
    const field = await screen.findByLabelText("API key");

    await user.type(field, "{Enter}");
    expect(screen.getByRole("alert")).toHaveTextContent("Paste an API key.");
    expect(engine.sent).toEqual([]);

    engine.refuse.set("add_profile", { status: 400, error: "invalid" });
    await paste(user, field, API_KEY);
    await user.keyboard("{Enter}");
    expect(
      await screen.findByText(/Composio refused this key/u),
    ).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it.each([
    ["a browser", () => undefined],
    ["the app", () => openInApp()],
  ])("takes no key without the engine's key in %s", async (_place, open) => {
    openOverHttp();
    open();
    engine.profiles = [];
    engine.enabled = false;
    const { rerender } = render(<Page />);
    expect(
      await screen.findByText(/Integrations are off/u),
    ).toBeInTheDocument();
    expect(screen.queryByLabelText("API key")).toBeNull();
    expect(screen.queryByRole("note")).toBeNull();

    engine.profiles = [{ id: HOME, name: "Home", provider: "composio" }];
    engine.accounts = [account(1, "Work", { status: "reconnect" })];
    rerender(<Page revision={1n} />);
    const names = [
      "Connect app",
      "View connections for Home",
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
    const provider = screen.getByRole("region", { name: "App provider" });
    const form = await within(provider).findByRole("form", {
      name: "Connect Composio",
    });
    expect(screen.getByRole("region", { name: "Apps" })).toHaveTextContent(
      /App provider/u,
    );
    expect(within(form).getByRole("note")).toHaveTextContent(/\bHTTP\b/u);
    await paste(user, within(form).getByLabelText("API key"), API_KEY);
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
    await paste(user, dialog.getByLabelText("API key"), API_KEY);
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
    expect(await screen.findByLabelText("API key")).toBeVisible();
    expect(screen.queryByRole("note")).toBeNull();

    engine.profiles = [{ id: HOME, name: "Home", provider: "composio" }];
    engine.accounts = [account(1, "Work")];
    rerender(<Page revision={1n} />);
    await user.click(
      await screen.findByRole("button", { name: "Replace key of Home" }),
    );
    const dialog = within(await screen.findByRole("dialog"));
    expect(dialog.getByLabelText("API key")).toBeVisible();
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

describe("in the native app", () => {
  const SIGN_IN = "Sign in to Gmail";
  const PROJECT_GUIDE = "Get a key from Composio";
  const USER_GUIDE = "How to get a user API key";

  /** The only thing the native side is ever asked: to open `url`. */
  function opening(url: string) {
    return ["open_composio", { url }];
  }

  it("opens the page about a key only when it is asked for", async () => {
    engine.profiles = [];
    const native = openInApp();
    const user = setup();
    render(<Page />);
    await user.click(
      await screen.findByRole("button", { name: PROJECT_GUIDE }),
    );
    expect(native.mock.calls).toEqual([opening(api.COMPOSIO_KEYS_URL)]);
    await user.click(screen.getByRole("button", { name: USER_GUIDE }));
    expect(native.mock.calls).toEqual([
      opening(api.COMPOSIO_KEYS_URL),
      opening(api.COMPOSIO_USER_KEY_URL),
    ]);
    expect(engine.sent).toEqual([]);
  });

  it.each([
    ["project", API_KEY, HOME],
    ["For You", USER_KEY, MINE],
  ])(
    "uses the connections of a pasted %s key without another page",
    async (_kind, key, profileId) => {
      openOverHttp();
      engine.profiles = [];
      engine.existing = [
        connection("ca_work", {
          profile_id: profileId,
          identity: "dana@example.com",
        }),
      ];
      const native = openInApp();
      const user = setup();
      render(<Page />);
      const form = within(
        await screen.findByRole("form", { name: "Connect Composio" }),
      );
      expect(form.getByRole("note")).toHaveTextContent(/\bHTTP\b/u);
      await paste(user, form.getByLabelText("API key"), key);
      await user.keyboard("{Enter}");

      await user.click(
        await screen.findByRole("button", { name: "Gmail dana@example.com" }),
      );
      await user.click(screen.getByRole("checkbox", { name: "Helper" }));
      await user.click(screen.getByRole("button", { name: "Add account" }));
      const added = await row("Gmail · Account 1");
      expect(sent("add_profile")).toMatchObject([{ api_key: key }]);
      expect(sent("import")).toMatchObject([
        { profile_id: profileId, id: "ca_work", bot_ids: [1, 2] },
      ]);

      // Its bots can be changed later, and the connections seen again.
      await user.click(
        within(added).getByRole("button", {
          name: "2 bots, Access for Gmail · Account 1",
        }),
      );
      await user.click(within(added).getByRole("checkbox", { name: "Second" }));
      await waitFor(() => {
        expect(engine.accounts[0]?.bot_ids).toEqual([1]);
      });
      await user.click(
        screen.getByRole("button", {
          name: "View connections for Composio 1",
        }),
      );
      expect(
        await screen.findByRole("list", { name: "Existing connections" }),
      ).toHaveTextContent("dana@example.com");
      expect(native).not.toHaveBeenCalled();
    },
  );

  it.each([
    ["project", "composio", API_KEY, PROJECT_GUIDE, api.COMPOSIO_KEYS_URL],
    [
      "For You",
      "composio_personal",
      USER_KEY,
      USER_GUIDE,
      api.COMPOSIO_USER_KEY_URL,
    ],
  ])(
    "replaces a %s key, with the page about it in reach",
    async (_kind, provider, key, guide, url) => {
      engine.profiles = [{ id: HOME, name: "Home", provider }];
      engine.accounts = [account(1, "Work")];
      const native = openInApp();
      const user = setup();
      render(<Page />);
      await user.click(
        await screen.findByRole("button", { name: "Replace key of Home" }),
      );
      const dialog = within(await screen.findByRole("dialog"));
      await user.click(dialog.getByRole("button", { name: guide }));
      expect(native.mock.calls).toEqual([opening(url)]);

      await paste(user, dialog.getByLabelText("API key"), key);
      await user.keyboard("{Enter}");
      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      expect(sent("replace_key")).toEqual([
        { op: "replace_key", id: HOME, api_key: key },
      ]);
    },
  );

  it("signs in to an app in the system browser and goes on by itself", async () => {
    const native = openInApp();
    const open = vi.spyOn(window, "open").mockReturnValue(null);
    const user = setup();
    render(<Page />);
    await start(user, "Gmail");
    const button = await screen.findByRole("button", { name: SIGN_IN });
    await poll();
    expect(native).not.toHaveBeenCalled();
    expect(document.body.innerHTML).not.toContain(LINK);

    await user.click(button);
    expect(native.mock.calls).toEqual([opening(LINK)]);
    expect(open).not.toHaveBeenCalled();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(document.body.innerHTML).not.toContain(LINK);

    await poll();
    engine.polls = [ready("dana@example.com")];
    await poll();
    await user.click(
      await screen.findByRole("button", { name: "Add account" }),
    );
    expect(await row("Gmail · Account 1")).toHaveTextContent(
      "dana@example.com",
    );
    expect(sent("finish")).toMatchObject([
      { attempt: "fake-attempt", bot_ids: [2] },
    ]);
    expect(sent("cancel")).toEqual([]);
    expect(native).toHaveBeenCalledOnce();
  });

  it("reconnects an account in the system browser", async () => {
    engine.accounts = [account(1, "Work", { status: "reconnect" })];
    const native = openInApp();
    const user = setup();
    render(<Page />);
    await user.click(
      await screen.findByRole("button", { name: "Reconnect Gmail · Work" }),
    );
    const button = await screen.findByRole("button", { name: SIGN_IN });
    expect(native).not.toHaveBeenCalled();
    await user.click(button);
    expect(native.mock.calls).toEqual([opening(LINK)]);
    expect(sent("start")).toMatchObject([{ reconnect_id: account(1, "").id }]);

    engine.polls = [ready("work@example.com", true)];
    await poll();
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(engine.accounts).toMatchObject([
      { id: account(1, "").id, status: "connected", bot_ids: [1] },
    ]);
  });

  it.each([
    [
      "is too old to open pages",
      () => openInApp("Command open_composio not found"),
    ],
    ["finds no browser", () => openInApp("unavailable")],
    [
      "cannot be asked",
      () => {
        vi.stubGlobal("isTauri", true);
      },
    ],
  ])(
    "shows the link on request when the app %s, and still signs in",
    async (_reason, open) => {
      openOverHttp();
      open();
      const user = setup();
      render(<Page />);
      await start(user, "Gmail");
      await user.click(await screen.findByRole("button", { name: SIGN_IN }));

      // Failing to open it neither shows the link nor ends the sign-in.
      expect(await screen.findByRole("alert")).toBeVisible();
      expect(screen.queryByRole("textbox")).toBeNull();
      expect(document.body.innerHTML).not.toContain(LINK);
      const polls = sent("poll").length;
      await poll();
      expect(sent("poll").length).toBeGreaterThan(polls);

      await user.click(
        screen.getByRole("button", { name: `Show link: ${SIGN_IN}` }),
      );
      const link = screen.getByRole<HTMLTextAreaElement>("textbox", {
        name: `Link: ${SIGN_IN}`,
      });
      expect(link).toHaveValue(LINK);
      expect(link).toHaveAttribute("readonly");
      // Ready to copy by hand: plain HTTP has no clipboard to write to.
      expect(link).toHaveFocus();
      expect(link.value.slice(link.selectionStart, link.selectionEnd)).toBe(
        LINK,
      );

      engine.polls = [ready("dana@example.com")];
      await poll();
      await user.click(
        await screen.findByRole("button", { name: "Add account" }),
      );
      expect(await row("Gmail · Account 1")).toBeInTheDocument();
      expect(sent("start")).toHaveLength(1);
      expect(sent("cancel")).toEqual([]);
      expect(document.body.innerHTML).not.toContain(LINK);
    },
  );

  it("still takes a key when the page about it does not open", async () => {
    openOverHttp();
    engine.profiles = [];
    openInApp("Command open_composio not found");
    const user = setup();
    render(<Page />);
    const field = await screen.findByLabelText("API key");
    await paste(user, field, API_KEY);
    await user.click(screen.getByRole("button", { name: PROJECT_GUIDE }));
    await screen.findByRole("alert");
    await user.click(
      screen.getByRole("button", { name: `Show link: ${PROJECT_GUIDE}` }),
    );
    expect(
      screen.getByRole("textbox", { name: `Link: ${PROJECT_GUIDE}` }),
    ).toHaveValue(api.COMPOSIO_KEYS_URL);

    expect(field).toHaveValue(API_KEY);
    await user.click(screen.getByRole("button", { name: "Connect Composio" }));
    expect(
      await screen.findByRole("dialog", { name: "Connect an app" }),
    ).toBeInTheDocument();
    expect(sent("add_profile")).toMatchObject([{ api_key: API_KEY }]);
  });

  it("offers the link also when nothing seems to have opened", async () => {
    const native = openInApp();
    native.mockRejectedValueOnce("unavailable");
    const user = setup();
    render(<Page />);
    await start(user, "Gmail");
    const button = await screen.findByRole("button", { name: SIGN_IN });
    const reveal = { name: `Show link: ${SIGN_IN}` };
    expect(screen.queryByRole("button", reveal)).toBeNull();
    await user.click(button);
    await screen.findByRole("alert");

    // Another try may work, or only say that it did.
    await user.click(screen.getByRole("button", { name: SIGN_IN }));
    await waitFor(() => {
      expect(screen.queryByRole("alert")).toBeNull();
    });
    expect(native.mock.calls).toEqual([opening(LINK), opening(LINK)]);
    expect(document.body.innerHTML).not.toContain(LINK);
    await user.click(screen.getByRole("button", reveal));
    expect(
      screen.getByRole("textbox", { name: `Link: ${SIGN_IN}` }),
    ).toHaveValue(LINK);
  });

  it("keeps a link and its failure to their own sign-in", async () => {
    const native = openInApp();
    let fail: (reason: string) => void = () => undefined;
    native.mockReturnValueOnce(
      new Promise((_resolve, reject) => {
        fail = reject;
      }),
    );
    const user = setup();
    render(<Page />);
    await start(user, "Gmail");
    await user.click(await screen.findByRole("button", { name: SIGN_IN }));
    await user.click(
      screen.getByRole("button", { name: `Show link: ${SIGN_IN}` }),
    );
    expect(screen.getByRole("textbox")).toHaveValue(LINK);
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(document.body.innerHTML).not.toContain(LINK);

    engine.link = "https://app.composio.dev/link/fake-next-link";
    await start(user, "Gmail");
    const next = await screen.findByRole("button", { name: SIGN_IN });
    fail("unavailable");
    await poll();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.queryByRole("textbox")).toBeNull();
    expect(
      screen.queryByRole("button", { name: `Show link: ${SIGN_IN}` }),
    ).toBeNull();
    await user.click(next);
    expect(native.mock.calls).toEqual([opening(LINK), opening(engine.link)]);
  });

  it("offers no page that is not a Composio sign-in", async () => {
    engine.link = "https://connect.composio.dev.example.com/link/x";
    const native = openInApp();
    const user = setup();
    render(<Page />);
    await start(user, "Gmail");
    expect(await screen.findByRole("alert")).toBeVisible();
    expect(screen.queryByRole("button", { name: SIGN_IN })).toBeNull();
    expect(screen.queryByRole("textbox")).toBeNull();
    expect(document.body.innerHTML).not.toContain(engine.link);
    expect(native).not.toHaveBeenCalled();
  });
});

describe("Composio For You", () => {
  /** The user's own profile, as the engine stores it. */
  const mine = { id: MINE, name: "Mine", provider: "composio_personal" };

  /** The key field, filled in and sent. */
  async function submitKey(user: UserEvent, key: string) {
    await paste(user, await screen.findByLabelText("API key"), key);
    await user.keyboard("{Enter}");
  }

  it("leads from a project's expired connections to the user's own", async () => {
    engine.existing = [
      connection("ca_old_one", { alias: "croffle-one", reason: "expired" }),
      connection("ca_old_two", { alias: "croffle-two", reason: "expired" }),
      connection("ca_mine", {
        profile_id: MINE,
        identity: "dana@example.com",
      }),
    ];
    const user = setup();
    render(<Page />);
    await user.click(
      await screen.findByRole("button", { name: "Connect app" }),
    );
    for (const alias of ["croffle-one", "croffle-two"]) {
      expect(
        (await screen.findByText(alias)).closest("button"),
      ).toHaveTextContent("Expired");
    }

    await user.click(
      screen.getByRole("button", { name: "Add Composio For You" }),
    );
    const dialog = await screen.findByRole("dialog", { name: "Add provider" });
    const field = within(dialog).getByLabelText("API key");
    expect(field).toHaveAttribute("type", "password");
    await paste(
      user,
      within(dialog).getByRole("textbox", { name: "Provider name" }),
      "Mine",
    );
    await submitKey(user, ` ${USER_KEY} `);

    // The new profile's own connections are asked for, not the project's.
    const own = await screen.findByRole("button", {
      name: "Gmail dana@example.com",
    });
    expect(screen.queryByText("croffle-one")).toBeNull();
    expect(screen.getByRole("combobox", { name: "Provider" })).toHaveValue(
      MINE,
    );
    // With one organization there is nothing to choose.
    expect(sent("add_profile")).toEqual([
      {
        op: "add_profile",
        provider: "composio",
        name: "Mine",
        api_key: USER_KEY,
      },
    ]);
    expect(sent("existing").map((body) => body["profile_id"])).toEqual([
      HOME,
      MINE,
    ]);
    expect(document.body.innerHTML).not.toContain(USER_KEY);
    expect(localStorage.length + sessionStorage.length).toBe(0);

    // Neither the key nor picking a connection gives a bot anything yet.
    await user.click(own);
    expect(sent("import")).toEqual([]);
    expect(screen.queryByLabelText("Composio User ID")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Add account" }));
    expect(await row("Gmail · Account 1")).toHaveTextContent(
      "dana@example.com · via Mine (For You)",
    );
    expect(sent("import")).toEqual([
      {
        op: "import",
        profile_id: MINE,
        id: "ca_mine",
        app: "gmail",
        identity: "dana@example.com",
        label: "Account 1",
        bot_ids: [2],
      },
    ]);

    // The project stays, and the two are told apart.
    const providers = within(screen.getByRole("list", { name: "Providers" }));
    expect(
      providers.getByRole("group", { name: "Provider Mine" }),
    ).toHaveTextContent("Composio For You");
    expect(
      providers.getByRole("group", { name: "Provider Home" }),
    ).toHaveTextContent("Composio project");
  });

  it("is offered where a project has no connection, until it is there", async () => {
    const user = setup();
    const { rerender } = render(<Page />);
    await user.click(
      await screen.findByRole("button", { name: "Connect app" }),
    );
    await screen.findByRole("searchbox", { name: "App" });
    expect(
      screen.getByRole("button", { name: "Add Composio For You" }),
    ).toBeEnabled();

    // Another device adds it.
    engine.profiles.push(mine);
    rerender(<Page revision={1n} />);
    await waitFor(() => {
      expect(
        screen.queryByRole("button", { name: "Add Composio For You" }),
      ).toBeNull();
    });
  });

  it("stores nothing before one of several organizations is chosen", async () => {
    engine.profiles = [];
    engine.organizations.set(USER_KEY, [STUDIO, FAMILY]);
    engine.existing = [
      connection("ca_mine", { profile_id: MINE, identity: "dana@example.com" }),
    ];
    const user = setup();
    render(<Page />);
    await submitKey(user, USER_KEY);

    const choice = await screen.findByRole("combobox", {
      name: "Organization",
    });
    expect(choice).toHaveValue("");
    expect(choice).toHaveFocus();
    expect(
      (await openOptions(user, choice)).map((option) => option.textContent),
    ).toEqual(["Choose an organization", "Studio", "Family"]);
    await user.keyboard("{Escape}");
    expect(engine.profiles).toEqual([]);
    // The key waits in its field only, where it is not readable.
    expect(screen.getByLabelText("API key")).toHaveValue(USER_KEY);
    expect(screen.getByLabelText("API key")).toHaveAttribute(
      "type",
      "password",
    );
    expect(document.body).not.toHaveTextContent(USER_KEY);
    expect(localStorage.length + sessionStorage.length).toBe(0);

    // None is ever guessed.
    const add = screen.getByRole("button", { name: "Connect Composio" });
    await user.click(add);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Choose an organization.",
    );
    expect(sent("add_profile")).toHaveLength(1);

    await pickOption(user, choice, "Family");
    await user.click(add);
    expect(
      await screen.findByRole("button", { name: "Gmail dana@example.com" }),
    ).toBeInTheDocument();
    const request = {
      op: "add_profile",
      provider: "composio",
      name: "Composio 1",
      api_key: USER_KEY,
    };
    expect(sent("add_profile")).toEqual([
      request,
      { ...request, org_id: FAMILY.id },
    ]);
    expect(document.body.innerHTML).not.toContain(USER_KEY);
  });

  it("forgets the organizations of a key that was changed", async () => {
    engine.profiles = [];
    engine.organizations.set(USER_KEY, [STUDIO, FAMILY]);
    engine.organizations.set(OTHER_USER_KEY, [FAMILY, CLUB]);
    const user = setup();
    render(<Page />);
    await submitKey(user, USER_KEY);
    await pickOption(
      user,
      await screen.findByRole("combobox", { name: "Organization" }),
      "Family",
    );

    await paste(user, screen.getByLabelText("API key"), OTHER_USER_KEY);
    expect(screen.queryByRole("combobox", { name: "Organization" })).toBeNull();
    await user.keyboard("{Enter}");
    const choice = await screen.findByRole("combobox", {
      name: "Organization",
    });
    // Not even one that both keys reach stays chosen.
    expect(choice).toHaveValue("");
    expect(
      (await openOptions(user, choice)).map((option) => option.textContent),
    ).toEqual(["Choose an organization", "Family", "Club"]);
    await user.keyboard("{Escape}");
    await pickOption(user, choice, "Club");

    // A project key belongs to no chosen organization either.
    await submitKey(user, API_KEY);
    expect(
      await screen.findByRole("dialog", { name: "Connect an app" }),
    ).toBeInTheDocument();
    const request = {
      op: "add_profile",
      provider: "composio",
      name: "Composio 1",
    };
    expect(sent("add_profile")).toEqual([
      { ...request, api_key: USER_KEY },
      { ...request, api_key: OTHER_USER_KEY },
      { ...request, api_key: API_KEY },
    ]);
  });

  it("keeps the choice through an outage, not once it is refused", async () => {
    engine.profiles = [];
    engine.organizations.set(USER_KEY, [STUDIO, FAMILY]);
    const user = setup();
    render(<Page />);
    await submitKey(user, USER_KEY);
    await pickOption(
      user,
      await screen.findByRole("combobox", { name: "Organization" }),
      "Family",
    );
    const add = screen.getByRole("button", { name: "Connect Composio" });

    engine.refuse.set("add_profile", { status: 503, error: "unavailable" });
    await user.click(add);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      /could not be reached/u,
    );
    expect(screen.getByRole("combobox", { name: "Organization" })).toHaveValue(
      FAMILY.id,
    );

    // The user left Family meanwhile.
    engine.organizations.set(USER_KEY, [STUDIO, CLUB]);
    await user.click(add);
    await waitFor(() => {
      expect(
        screen.queryByRole("combobox", { name: "Organization" }),
      ).toBeNull();
    });
    expect(screen.getByRole("alert")).toBeVisible();
    expect(engine.profiles).toEqual([]);

    await user.click(add);
    const choice = await screen.findByRole("combobox", {
      name: "Organization",
    });
    expect(
      (await openOptions(user, choice)).map((option) => option.textContent),
    ).toEqual(["Choose an organization", "Studio", "Club"]);
  });

  it("replaces its key only with another user key", async () => {
    engine.profiles.push(mine);
    const user = setup();
    render(<Page />);
    // It needs no account to prove whose key it is; a project does.
    await user.click(
      await screen.findByRole("button", { name: "Replace key of Mine" }),
    );
    const dialog = within(await screen.findByRole("dialog"));
    expect(
      dialog.getByRole("link", { name: "How to get a user API key" }),
    ).toBeInTheDocument();
    expect(
      dialog.queryByRole("link", { name: "Get a key from Composio" }),
    ).toBeNull();
    await submitKey(user, API_KEY);
    expect(dialog.getByRole("alert")).toHaveTextContent(
      /uses Composio For You/u,
    );
    expect(sent("replace_key")).toEqual([]);

    engine.refuse.set("replace_key", { status: 409, error: "conflict" });
    await submitKey(user, OTHER_USER_KEY);
    expect(
      await dialog.findByText(/The old key stays in use/u),
    ).toBeInTheDocument();
    await user.click(dialog.getByRole("button", { name: "Replace key" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    const request = {
      op: "replace_key",
      id: MINE,
      api_key: OTHER_USER_KEY,
    };
    expect(sent("replace_key")).toEqual([request, request]);
    expect(document.body.innerHTML).not.toContain(OTHER_USER_KEY);
    expect(
      screen.queryByRole("button", { name: "Replace key of Home" }),
    ).toBeNull();
  });

  it("never takes a user key for a project's profile", async () => {
    engine.accounts = [account(1, "Work")];
    const user = setup();
    render(<Page />);
    await user.click(
      await screen.findByRole("button", { name: "Replace key of Home" }),
    );
    await submitKey(user, USER_KEY);
    expect(screen.getByRole("alert")).toHaveTextContent(
      /this provider uses a project API key/u,
    );
    expect(sent("replace_key")).toEqual([]);
  });
});

describe("existing connections", () => {
  /** The listed connection that shows `text`. */
  async function listed(text: string) {
    const list = await screen.findByRole("list", {
      name: "Existing connections",
    });
    const entry = (await within(list).findByText(text)).closest("li");
    if (entry === null) throw new Error(`${text} is not listed`);
    return entry;
  }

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
    await paste(user, await screen.findByLabelText("API key"), API_KEY);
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
      "dana@example.com · via Composio 1",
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
    await user.click(form.getByRole("checkbox", { name: "All" }));
    await user.click(form.getByRole("button", { name: "Add account" }));
    expect(await row("Gmail · Account 1")).toHaveTextContent("All bots");

    form = await choose(user, "Gmail two@example.com");
    await user.click(form.getByRole("checkbox", { name: "Second" }));
    await user.click(form.getByRole("button", { name: "Add account" }));
    expect(await row("Gmail · Account 2")).toHaveTextContent("No bots");

    // Both stay listed, but neither can be added twice.
    await user.click(screen.getByRole("button", { name: "Connect app" }));
    for (const identity of ["one@example.com", "two@example.com"]) {
      const used = await listed(identity);
      expect(used).toHaveTextContent("Already added");
      expect(within(used).getByRole("button")).toBeDisabled();
    }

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

  it("lists every page by itself, past empty ones, as they arrive", async () => {
    engine.page = 1;
    // More empty pages in a row than anyone would click through.
    engine.existing = [
      ...Array.from({ length: 7 }, (_, index) =>
        connection(`ca_hidden_${String(index)}`, { hidden: true }),
      ),
      connection("ca_work", { identity: "dana@example.com" }),
      connection("ca_code", { app: "github", identity: "dana" }),
    ];
    const release = hold("existing:8");
    const user = setup();
    render(<Page />);
    await user.click(
      await screen.findByRole("button", { name: "Connect app" }),
    );
    const first = await screen.findByRole("button", {
      name: "Gmail dana@example.com",
    });
    expect(first).toBeEnabled();
    expect(screen.queryByRole("searchbox", { name: "App" })).toBeNull();
    expect(screen.queryByRole("button", { name: "GitHub dana" })).toBeNull();

    release();
    expect(
      await screen.findByRole("button", { name: "GitHub dana" }),
    ).toBeInTheDocument();
    expect(first).toBeInTheDocument();
    expect(sent("existing")).toHaveLength(9);
  });

  it.each([
    // Goes on from the page that failed.
    { status: 503, error: "unavailable", retried: ["1", "2"] },
    // A cursor that is refused is never sent again; the first page is.
    { status: 400, error: "invalid", retried: [undefined, "1", "2"] },
  ])("keeps what it listed when a later page is $error", async (refusal) => {
    const { status, error, retried } = refusal;
    engine.page = 1;
    engine.existing = [
      connection("ca_one", { identity: "one@example.com" }),
      connection("ca_two", { identity: "two@example.com" }),
      connection("ca_three", { identity: "three@example.com" }),
    ];
    engine.refuse.set("existing:1", { status, error });
    const user = setup();
    render(<Page />);
    await user.click(
      await screen.findByRole("button", { name: "Connect app" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      /Some connections may be missing/u,
    );
    const first = screen.getByRole("button", { name: "Gmail one@example.com" });
    expect(first).toBeEnabled();

    await user.click(screen.getByRole("button", { name: "Try again" }));
    for (const name of ["Gmail two@example.com", "Gmail three@example.com"]) {
      expect(await screen.findByRole("button", { name })).toBeEnabled();
    }
    expect(first).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(sent("existing").map((body) => body["cursor"])).toEqual([
      undefined,
      "1",
      ...retried,
    ]);
  });

  it("stops when a page comes again and starts over on request", async () => {
    engine.page = 1;
    engine.repeat = "1";
    engine.existing = [
      connection("ca_one", { identity: "one@example.com" }),
      connection("ca_two", { identity: "two@example.com" }),
      connection("ca_three", { identity: "three@example.com" }),
    ];
    const user = setup();
    render(<Page />);
    await user.click(
      await screen.findByRole("button", { name: "Connect app" }),
    );
    await screen.findByRole("button", { name: "Gmail two@example.com" });
    expect(await screen.findByRole("alert")).toBeInTheDocument();
    await settled();
    expect(sent("existing").map((body) => body["cursor"])).toEqual([
      undefined,
      "1",
    ]);

    engine.repeat = null;
    await user.click(screen.getByRole("button", { name: "Try again" }));
    await screen.findByRole("button", { name: "Gmail three@example.com" });
    expect(screen.queryByRole("alert")).toBeNull();
    // The pages read twice add nothing twice.
    expect(
      within(
        screen.getByRole("list", { name: "Existing connections" }),
      ).getAllByRole("listitem"),
    ).toHaveLength(3);
  });

  it("shows why a connection cannot be added and offers no way to", async () => {
    const reasons = [
      ["added", "Already added"],
      ["disabled", "Disabled"],
      ["expired", "Expired"],
      ["pending", "Pending"],
      ["failed", "Failed"],
      ["unavailable", "Unavailable"],
    ] as const;
    engine.existing = reasons.map(([reason]) =>
      connection(`ca_${reason}`, {
        identity: `${reason}@example.com`,
        reason,
        // Typing a User ID would not help either.
        owner: "user-7",
      }),
    );
    const user = setup();
    render(<Page />);
    await user.click(
      await screen.findByRole("button", { name: "Connect app" }),
    );
    for (const [reason, text] of reasons) {
      const entry = await listed(`${reason}@example.com`);
      expect(entry).toHaveTextContent("Gmail");
      expect(within(entry).getByText(text)).toBeVisible();
      expect(within(entry).getByRole("button")).toBeDisabled();
      await user.click(within(entry).getByText(text));
    }
    // They are no reason to start with a new sign-in, which stays in reach.
    expect(screen.queryByRole("searchbox", { name: "App" })).toBeNull();
    expect(screen.getByRole("button", { name: "Connect new" })).toBeEnabled();
    expect(screen.queryByRole("form", { name: "New account" })).toBeNull();
    expect(sent("import")).toEqual([]);
  });

  it("adds nothing that was turned off after it was listed", async () => {
    const work = connection("ca_work", { identity: "dana@example.com" });
    engine.existing = [work];
    const user = setup();
    render(<Page />);
    const form = await choose(user, "Gmail dana@example.com");

    work.reason = "disabled";
    await user.click(form.getByRole("button", { name: "Add account" }));
    expect(
      await screen.findByText(/something changed meanwhile/u),
    ).toBeInTheDocument();
    expect(engine.accounts).toEqual([]);

    await user.click(form.getByRole("button", { name: "Back" }));
    const entry = await listed("dana@example.com");
    expect(entry).toHaveTextContent("Disabled");
    expect(within(entry).getByRole("button")).toBeDisabled();
  });

  it("opens the connections of the profile whose button was used", async () => {
    engine.profiles.push({ id: ACME, name: "Acme", provider: "composio" });
    engine.existing = [
      connection("ca_home", { identity: "home@example.com" }),
      connection("ca_acme", { identity: "acme@example.com", profile_id: ACME }),
    ];
    const user = setup();
    render(<Page />);
    const acme = await screen.findByRole("group", { name: "Provider Acme" });
    await user.click(
      within(acme).getByRole("button", { name: "View connections for Acme" }),
    );
    await user.click(
      await screen.findByRole("button", { name: "Gmail acme@example.com" }),
    );
    await user.click(screen.getByRole("button", { name: "Add account" }));
    expect(await row("Gmail · Account 1")).toHaveTextContent(
      "acme@example.com · via Acme",
    );
    expect(sent("import")).toMatchObject([{ profile_id: ACME, id: "ca_acme" }]);

    // The next one starts from its own profile, not from the last one.
    const home = screen.getByRole("group", { name: "Provider Home" });
    await user.click(
      within(home).getByRole("button", { name: "View connections for Home" }),
    );
    expect(
      await screen.findByRole("button", { name: "Gmail home@example.com" }),
    ).toBeInTheDocument();
    expect(sent("existing").map((body) => body["profile_id"])).toEqual([
      ACME,
      HOME,
    ]);
  });

  it("only shows them while no further account fits", async () => {
    engine.page = 1;
    engine.profiles.push({ id: ACME, name: "Acme", provider: "composio" });
    engine.accounts = Array.from({ length: api.MAX_ACCOUNTS }, (_, index) =>
      account(index + 1, `Account ${String(index + 1)}`),
    );
    engine.existing = [
      connection("ca_one", { identity: "one@example.com" }),
      connection("ca_two", { identity: "two@example.com", owner: "user-7" }),
    ];
    const user = setup();
    render(<Page />);
    const connect = await screen.findByRole("button", { name: "Connect app" });
    await waitFor(() => {
      expect(connect).toHaveAttribute("aria-disabled", "true");
    });
    await user.click(connect);
    expect(screen.queryByRole("dialog")).toBeNull();

    await user.click(
      screen.getByRole("button", { name: "View connections for Home" }),
    );
    const dialog = await screen.findByRole("dialog");
    expect(dialog).toHaveAccessibleDescription(
      /All 64 app accounts are in use/u,
    );
    for (const name of ["Gmail one@example.com", "Gmail two@example.com"]) {
      const entry = await within(dialog).findByRole("button", { name });
      expect(entry).toBeDisabled();
      await user.click(entry);
    }
    expect(screen.queryByRole("form", { name: "New account" })).toBeNull();
    expect(
      within(dialog).queryByRole("button", { name: "Connect new" }),
    ).toBeNull();

    // Without any there is no way around the limit by a new sign-in either.
    await pickOption(
      user,
      within(dialog).getByRole("combobox", { name: "Provider" }),
      "Acme",
    );
    expect(
      await within(dialog).findByText("No connections in this project."),
    ).toBeInTheDocument();
    expect(within(dialog).queryByRole("searchbox", { name: "App" })).toBeNull();
    for (const op of ["import", "start", "apps"]) {
      expect(sent(op)).toEqual([]);
    }
  });

  it("drops the later pages of a profile that is no longer chosen", async () => {
    engine.page = 1;
    engine.profiles.push({ id: ACME, name: "Acme", provider: "composio" });
    engine.existing = [
      connection("ca_one", { identity: "one@example.com" }),
      connection("ca_two", { identity: "two@example.com" }),
      connection("ca_three", { identity: "three@example.com" }),
      connection("ca_acme", { identity: "acme@example.com", profile_id: ACME }),
    ];
    const release = hold("existing:1");
    const user = setup();
    render(<Page />);
    await user.click(
      await screen.findByRole("button", { name: "Connect app" }),
    );
    await screen.findByRole("button", { name: "Gmail one@example.com" });
    await waitFor(() => {
      expect(sent("existing")).toHaveLength(2);
    });

    await pickOption(
      user,
      screen.getByRole("combobox", { name: "Provider" }),
      "Acme",
    );
    await screen.findByRole("button", { name: "Gmail acme@example.com" });
    release();
    await settled();
    expect(
      within(
        screen.getByRole("list", { name: "Existing connections" }),
      ).getAllByRole("listitem"),
    ).toHaveLength(1);
    // Nor does the old list go on in the background.
    expect(sent("existing").map((body) => body["profile_id"])).toEqual([
      HOME,
      HOME,
      ACME,
    ]);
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
      await screen.findByText(/No connections in this project/u),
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
    const profile = screen.getByRole("combobox", { name: "Provider" });
    await pickOption(user, profile, "Acme");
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
    await pickOption(user, profile, "Home");
    expect(
      screen.queryByRole("button", { name: "Gmail acme@example.com" }),
    ).toBeNull();
    releaseAgain();
    await screen.findByRole("button", { name: "Gmail home@example.com" });

    await pickOption(user, profile, "Acme");
    await user.click(
      await screen.findByRole("button", { name: "Gmail acme@example.com" }),
    );
    await user.click(screen.getByRole("button", { name: "Add account" }));
    expect(await row("Gmail · Account 1")).toHaveTextContent(
      "acme@example.com · via Acme",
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
        screen.queryByRole("group", { name: "Provider Home", hidden: true }),
      ).toBeNull();
    });
    await user.click(form.getByRole("button", { name: "Add account" }));
    expect(
      await screen.findByText(/This provider was removed/u),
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
    await pickOption(
      user,
      screen.getByRole("combobox", { name: "Provider" }),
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
    const access = within(work).getByRole("button", {
      name: "1 bot, Access for Gmail · Work",
    });
    expect(access).not.toHaveAccessibleDescription();
    await user.click(access);
    const release = hold("assign");
    await user.click(within(work).getByRole("checkbox", { name: "Second" }));
    expect(access).toHaveAccessibleName("2 bots, Access for Gmail · Work");
    await user.click(within(work).getByRole("checkbox", { name: "Helper" }));
    expect(access).toHaveAccessibleName("1 bot, Access for Gmail · Work");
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

    const box = (name: string) => within(work).getByRole("checkbox", { name });
    /** Clicks `name`, which alone saves the bots `botIds`. */
    const saves = async (name: string, botIds: number[] | null) => {
      const before = sent("assign").length;
      await user.click(box(name));
      await waitFor(() => {
        expect(engine.accounts[0]?.bot_ids).toEqual(botIds);
      });
      expect(await within(work).findByText("Saved.")).toBeInTheDocument();
      expect(sent("assign")).toHaveLength(before + 1);
    };
    // All needs no second step, and the focus stays on it.
    await saves("All", null);
    expect(access).toHaveAccessibleName(
      "All bots, including new ones, Access for Gmail · Work",
    );
    for (const name of ["All", "Helper", "Second"]) {
      expect(box(name)).toBeChecked();
    }
    expect(box("All")).toHaveFocus();

    // Every bot checked one by one still leaves out the ones created later.
    await saves("Helper", [2]);
    expect(box("All")).not.toBeChecked();
    await saves("Helper", [1, 2]);
    expect(box("All")).not.toBeChecked();

    await saves("All", null);
    await saves("All", []);
    for (const name of ["All", "Helper", "Second"]) {
      expect(box(name)).not.toBeChecked();
    }
  });

  it("saves fewer bots chosen while All is still saving, also when All fails", async () => {
    engine.accounts = [account(1, "Work")];
    const user = setup();
    render(<Page />);
    const work = within(await row("Gmail · Work"));
    const access = work.getByRole("button", {
      name: "1 bot, Access for Gmail · Work",
    });
    await user.click(access);
    const box = (name: string) => work.getByRole("checkbox", { name });
    engine.refuse.set("assign", { status: 409, error: "conflict" });
    const release = hold("assign");
    await user.click(box("All"));
    await user.click(box("Helper"));
    expect(sent("assign")).toHaveLength(1);
    release();

    // The failure is of a choice that no longer counts.
    expect(await work.findByText("Saved.")).toBeInTheDocument();
    expect(work.queryByRole("alert")).toBeNull();
    expect(sent("assign").map((body) => body["bot_ids"])).toEqual([null, [2]]);
    expect(engine.accounts[0]?.bot_ids).toEqual([2]);
    expect(access).toHaveAccessibleName("1 bot, Access for Gmail · Work");
    expect(box("All")).not.toBeChecked();
    expect(box("Helper")).not.toBeChecked();
    expect(box("Second")).toBeChecked();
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
      within(held).queryByRole("button", {
        name: /Access for Gmail · Work$/u,
      }),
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
      work.getByRole("button", { name: "1 bot, Access for Gmail · Work" }),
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
      await screen.findByRole("button", { name: "Remove provider Home" }),
    );
    const question = screen.getByRole("group", { name: /^Remove Home\?/u });
    expect(question).toHaveTextContent("Gmail · Work");
    expect(question).not.toHaveTextContent("Team");
    await user.click(
      within(question).getByRole("button", { name: "Remove provider" }),
    );
    await waitFor(() => {
      expect(screen.queryByRole("group", { name: "Provider Home" })).toBeNull();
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
    await paste(user, screen.getByLabelText("API key"), API_KEY);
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
    expect(await screen.findByText("No app accounts yet.")).toBeInTheDocument();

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

/** Presses Back; the browser answers later with `popstate`. */
async function goBack() {
  await act(async () => {
    const arrived = new Promise((resolve) => {
      window.addEventListener("popstate", resolve, { once: true });
    });
    window.history.back();
    await arrived;
  });
}

describe("connected accounts by address", () => {
  it("opens an account's label, changes nothing, and follows Back", async () => {
    engine.accounts = [account(1, "Work"), account(2, "Personal")];
    const address = `/settings/integrations/${account(2, "").id}`;
    window.history.replaceState(null, "", `${address}/edit`);
    const user = setup();
    render(<Page />);
    const personal = within(await row("Gmail · Personal"));
    const field = () => personal.getByRole("textbox", { name: "Label" });
    expect(field()).toHaveValue("Personal");

    // How to disconnect is asked in its place, and never in the address.
    await user.click(
      personal.getByRole("button", { name: "Disconnect Gmail · Personal" }),
    );
    expect(personal.queryByRole("textbox", { name: "Label" })).toBeNull();
    expect(window.location.pathname).toBe(`${address}/edit`);
    await user.click(personal.getByRole("button", { name: "Keep" }));
    expect(field()).toBeInTheDocument();

    const access = personal.getByRole("button", {
      name: "1 bot, Access for Gmail · Personal",
    });
    await user.click(access);
    expect(access).toHaveAttribute("aria-expanded", "true");
    expect(window.location.pathname).toBe(`${address}/access`);
    await goBack();
    expect(field()).toBeInTheDocument();
    expect(engine.sent).toEqual([]);

    await user.clear(field());
    await user.type(field(), "Home{Enter}");
    expect(await row("Gmail · Home")).toBeInTheDocument();
    expect(window.location.pathname).toBe("/settings/integrations");
  });

  it("keeps an address without details until the accounts are known", async () => {
    engine.accounts = [account(1, "Work", { status: "revocation_failed" })];
    engine.down = true;
    const path = `/settings/integrations/${account(1, "").id}/access`;
    window.history.replaceState(null, "", path);
    const user = setup();
    render(<Page />);
    const retry = await screen.findByRole("button", { name: "Try again" });
    expect(window.location.pathname).toBe(path);

    engine.down = false;
    await user.click(retry);
    expect(await row("Gmail · Work")).toBeInTheDocument();
    await waitFor(() => {
      expect(window.location.pathname).toBe("/settings/integrations");
    });
    expect(engine.sent).toEqual([]);
  });
});

describe("connected accounts on phones", () => {
  const LIST = "/settings/integrations";

  /** A phone-sized viewport: no `min-width` query matches. */
  function stubPhone() {
    vi.stubGlobal("matchMedia", (media: string) => ({
      matches: false,
      media,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }));
  }

  function openList() {
    window.history.replaceState(null, "", LIST);
    render(<Page />);
  }

  /** The one button of a listed account, once it says `text`. */
  function phoneRow(name: string, text = "") {
    return screen.findByRole("button", {
      name: new RegExp(`^${name}, .*${text}`, "u"),
    });
  }

  function sheetOf(name: string) {
    return screen.findByRole("dialog", { name });
  }

  async function expectNoSheet(name: string) {
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name })).toBeNull();
    });
  }

  /** Waits until no sheet or dialog is left over the list. */
  async function expectList() {
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(window.location.pathname).toBe(LIST);
    });
  }

  /** Closes the sheet of `name`; the browser may answer that later. */
  async function closeSheet(user: UserEvent, name: string) {
    await user.click(
      within(await sheetOf(name)).getByRole("button", { name: "Close" }),
    );
    await expectList();
  }

  /** Chooses `action`, such as "Forget", from the menu of an account's sheet. */
  async function choose(user: UserEvent, action: string, name: string) {
    const sheet = within(await sheetOf(name));
    await user.click(sheet.getByRole("button", { name: "More actions" }));
    await user.click(
      sheet.getByRole("menuitem", { name: `${action} ${name}` }),
    );
  }

  it("lists each account as one button that names it, its identity, and its problem", async () => {
    stubPhone();
    engine.accounts = [
      account(1, "Work"),
      account(2, "Old", { bot_ids: null, status: "reconnect" }),
    ];
    openList();
    for (const [name, texts] of [
      ["Gmail · Work", ["work@example.com", "1 bot"]],
      ["Gmail · Old", ["old@example.com", "All bots", "Reconnect needed"]],
    ] as const) {
      const entry = within(await row(name));
      expect(entry.getAllByRole("button")).toHaveLength(1);
      expect(
        entry.getByRole("button", {
          name: (shown) =>
            [name, ...texts].every((text) => shown.includes(text)),
        }),
      ).toBeEnabled();
    }
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("gives every bot an account at once and shows a failed save again in the list", async () => {
    stubPhone();
    engine.accounts = [account(1, "Work")];
    const user = setup();
    openList();
    await user.click(await phoneRow("Gmail · Work", "1 bot"));
    const sheet = within(await sheetOf("Gmail · Work"));
    engine.refuse.set("assign", { status: 409, error: "conflict" });
    await user.click(sheet.getByRole("checkbox", { name: "All" }));
    const failure = "Something changed first. Try again.";
    expect(await sheet.findByRole("alert")).toHaveTextContent(failure);
    expect(sent("assign")).toEqual([
      { op: "assign", id: account(1, "").id, bot_ids: null },
    ]);
    expect(sheet.getByRole("checkbox", { name: "All" })).not.toBeChecked();
    expect(sheet.getByRole("checkbox", { name: "Helper" })).toBeChecked();
    expect(sheet.getByRole("checkbox", { name: "Second" })).not.toBeChecked();
    expect(engine.accounts[0]?.bot_ids).toEqual([1]);

    await closeSheet(user, "Gmail · Work");
    expect(
      within(await row("Gmail · Work")).getByRole("alert"),
    ).toHaveTextContent(failure);
    const opener = await phoneRow("Gmail · Work", "1 bot");
    await waitFor(() => {
      expect(opener).toHaveFocus();
    });
  });

  it("refuses a taken label in the sheet, then returns to the renamed account", async () => {
    stubPhone();
    engine.accounts = [account(1, "Work"), account(2, "Personal")];
    const user = setup();
    openList();
    await user.click(await phoneRow("Gmail · Work"));
    const sheet = within(await sheetOf("Gmail · Work"));
    await user.click(sheet.getByRole("button", { name: "Edit" }));
    const field = sheet.getByRole("textbox", { name: "Label" });
    // The keyboard would cover the sheet before it is asked for.
    expect(field).not.toHaveFocus();
    await user.clear(field);
    await user.type(field, "personal");
    await user.click(sheet.getByRole("button", { name: "Save label" }));
    expect(sheet.getByRole("alert")).toHaveTextContent(
      "already has this label",
    );
    expect(sent("rename")).toEqual([]);

    await user.clear(field);
    await user.type(field, "Home{Enter}");
    const renamed = await phoneRow("Gmail · Home");
    await expectList();
    await waitFor(() => {
      expect(renamed).toHaveFocus();
    });
    expect(sent("rename")).toEqual([
      { op: "rename", id: account(1, "").id, label: "Home" },
    ]);
  });

  it("keeps the sheet opened since when a new label is saved late", async () => {
    stubPhone();
    engine.accounts = [account(1, "Work"), account(2, "Personal")];
    const personal = `${LIST}/${account(2, "").id}/access`;
    const user = setup();
    openList();
    await user.click(await phoneRow("Gmail · Work"));
    const sheet = within(await sheetOf("Gmail · Work"));
    await user.click(sheet.getByRole("button", { name: "Edit" }));
    const release = hold("rename");
    const field = sheet.getByRole("textbox", { name: "Label" });
    await user.clear(field);
    await user.type(field, "Home{Enter}");
    await goBack();
    await expectNoSheet("Gmail · Work");
    await user.click(await phoneRow("Gmail · Personal"));
    expect(window.location.pathname).toBe(personal);

    release();
    // The sheet hides the list from assistive technology.
    expect(
      await screen.findByRole("group", {
        name: "Account Gmail · Home",
        hidden: true,
      }),
    ).toBeInTheDocument();
    expect(await sheetOf("Gmail · Personal")).toBeInTheDocument();
    expect(window.location.pathname).toBe(personal);
    await closeSheet(user, "Gmail · Personal");
  });

  it("returns from a canceled reconnect to the sheet and from a finished one to the list", async () => {
    stubPhone();
    engine.accounts = [account(1, "Work", { status: "reconnect" })];
    const user = setup();
    openList();
    await user.click(await phoneRow("Gmail · Work", "Reconnect needed"));
    expect(window.location.pathname).toBe(`${LIST}/${account(1, "").id}/edit`);
    const reconnect = async () => {
      await user.click(
        within(await sheetOf("Gmail · Work")).getByRole("button", {
          name: "Reconnect Gmail · Work",
        }),
      );
      await screen.findByRole("link", { name: "Sign in to Gmail" });
    };
    await reconnect();
    // One window at a time.
    await expectNoSheet("Gmail · Work");
    await user.click(screen.getByRole("button", { name: "Close" }));
    await reconnect();
    expect(sent("start")).toHaveLength(2);
    expect(sent("finish")).toEqual([]);

    engine.polls = [ready("work@example.com", true)];
    await poll();
    expect(
      await screen.findByText(/Composio still holds the earlier sign-in/u),
    ).toBeInTheDocument();
    await expectList();
    const renewed = await phoneRow("Gmail · Work");
    await waitFor(() => {
      expect(renewed).not.toHaveAccessibleName(/Reconnect needed/u);
      expect(renewed).toHaveFocus();
    });
  });

  it("offers an account Composio kept only to be revoked again or forgotten", async () => {
    stubPhone();
    engine.accounts = [account(1, "Work", { status: "revocation_failed" })];
    const user = setup();
    openList();
    await user.click(
      await phoneRow("Gmail · Work", "Still connected at Composio"),
    );
    expect(window.location.pathname).toBe(
      `${LIST}/${account(1, "").id}/access`,
    );
    const sheet = within(await sheetOf("Gmail · Work"));
    expect(
      sheet.getByRole("button", { name: "Try again to revoke Gmail · Work" }),
    ).toBeEnabled();
    expect(sheet.queryByRole("button", { name: "Bot access" })).toBeNull();
    expect(sheet.queryByRole("checkbox")).toBeNull();

    await choose(user, "Forget", "Gmail · Work");
    await user.click(sheet.getByRole("button", { name: "Keep" }));
    expect(sheet.getByRole("button", { name: "More actions" })).toHaveFocus();
    expect(sent("disconnect")).toEqual([]);
    await choose(user, "Forget", "Gmail · Work");
    await user.click(
      sheet.getByRole("button", { name: "Remove from croffle" }),
    );
    expect(await screen.findByText("No app accounts yet.")).toBeInTheDocument();
    await expectList();
    // The row that opened the sheet is gone.
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Connect app" })).toHaveFocus();
    });
    expect(sent("disconnect")).toEqual([
      { op: "disconnect", id: account(1, "").id, revoke: false },
    ]);
  });

  it("keeps a failed revocation in the sheet, then in the list", async () => {
    stubPhone();
    engine.accounts = [account(1, "Work")];
    engine.disconnected = { revoked: false, deleted: false };
    const user = setup();
    openList();
    await user.click(await phoneRow("Gmail · Work"));
    const sheet = within(await sheetOf("Gmail · Work"));
    await choose(user, "Disconnect", "Gmail · Work");
    expect(sent("disconnect")).toEqual([]);
    await user.click(
      sheet.getByRole("button", { name: "Remove and revoke access" }),
    );

    const failure = "Composio did not revoke or delete the sign-in. Try again.";
    expect(await sheet.findByRole("alert")).toHaveTextContent(failure);
    expect(
      sheet.getByRole("button", { name: "Try again to revoke Gmail · Work" }),
    ).toBeInTheDocument();
    // No bot can use it, so there is no access to choose.
    expect(sheet.queryByRole("button", { name: "Bot access" })).toBeNull();

    await closeSheet(user, "Gmail · Work");
    expect(
      await phoneRow("Gmail · Work", "Still connected at Composio"),
    ).toBeInTheDocument();
    expect(
      within(await row("Gmail · Work")).getByRole("alert"),
    ).toHaveTextContent(failure);
    expect(sent("disconnect")).toHaveLength(1);
  });

  it("says in the list that a bot asks first and settles it in the sheet", async () => {
    stubPhone();
    engine.accounts = [account(1, "Personal", { confirm_bot_ids: [1, 99] })];
    const user = setup();
    openList();
    // A bot that no longer exists does not count.
    await user.click(await phoneRow("Gmail · Personal", "1 bot asks first"));
    const sheet = within(await sheetOf("Gmail · Personal"));
    await user.click(
      sheet.getByRole("button", { name: "Use Personal without asking" }),
    );
    await waitFor(() => {
      expect(
        screen.queryByRole("button", { name: "Use Personal without asking" }),
      ).toBeNull();
    });
    expect(sent("confirm")).toEqual([
      { op: "confirm", id: account(1, "").id, bot_id: 1 },
    ]);
    await closeSheet(user, "Gmail · Personal");
    expect(await phoneRow("Gmail · Personal")).not.toHaveAccessibleName(
      /asks first/u,
    );
  });
});

describe("a bot's connected accounts", () => {
  it("lists only what this bot can use and follows changes", async () => {
    engine.profiles.push({
      id: MINE,
      name: "Mine",
      provider: "composio_personal",
    });
    engine.accounts = [
      account(1, "Work", { bot_ids: [2] }),
      account(2, "Personal", {
        profile_id: MINE,
        bot_ids: null,
        status: "reconnect",
      }),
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
      "Gmail · Workwork@example.com · via Home",
      "Gmail · Personalpersonal@example.com · via Mine (For You)Reconnect needed",
    ]);

    engine.accounts = [
      account(2, "Personal", { bot_ids: null, confirm_bot_ids: [2] }),
    ];
    rerender(<BotIntegrations engineKey={KEY} revision={1n} botId={2} />);
    await waitFor(() => {
      expect(names()).toEqual([
        "Gmail · Personalpersonal@example.com · via HomeAsks before use",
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
