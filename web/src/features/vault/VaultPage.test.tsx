import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent, {
  PointerEventsCheckLevel,
} from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { stubExits } from "../../test/exits";
import { openOverHttp, openSecurely, SECURE_ORIGINS } from "../../test/origin";
import { pressTwice } from "../../test/press";
import { openOptions, pickOption } from "../../test/select";
import { changed } from "../connection/changes";
import {
  vaultOverview,
  vaultRequest,
  type Browse,
  type CatalogEntry,
  type Change,
  type VaultOverview,
} from "./api";
import { VaultPage } from "./VaultPage";

const data: VaultOverview = {
  locked: false,
  epoch: 7,
  key_version: 2,
  protected_bots: [1, 9],
  provider_states: { external: "offline" },
  items: [
    {
      id: "login",
      name: "Account",
      origin: "https://example.com",
      fields: [
        { id: "username", kind: "text", label: "User" },
        { id: "password", kind: "password", label: "Password" },
      ],
      bots: [1],
      approval: "ask",
      desktop: false,
      provider: null,
      expires_at: null,
    },
  ],
  providers: [
    {
      id: "external",
      name: "Work",
      kind: "op",
      node: null,
      bots: [2],
      fields: [],
    },
  ],
  activity: [],
  available: [],
};

const connected: VaultOverview = {
  ...data,
  provider_states: { external: "untested" },
};

const dashlane: VaultOverview["available"][number] = {
  kind: "dcli",
  node: null,
  fields: [{ id: "token", kind: "api_key", label: "Service device keys" }],
};
const team = { ...dashlane, id: "team", name: "Team", bots: [1] };
const mixed: VaultOverview = {
  ...connected,
  providers: [...connected.providers, team],
  provider_states: { ...connected.provider_states, team: "untested" },
};
const teamVault = { id: "dashlane", label: "Dashlane" };
const dashboard = {
  id: "12345678-1234-4AAA-9BCD-0123456789AB",
  label: "Team dashboard",
};

const linkedItems = data.items.map((item) => ({
  ...item,
  provider: "external",
  bots: [2],
  approval: "auto" as const,
}));

const vault = "a".repeat(26);
const itemId = "b".repeat(26);
const provider = { op: "browse_provider", id: "external", epoch: 7 };
const engineering = { id: vault, label: "Engineering" };
const operations = { id: "c".repeat(26), label: "Operations" };
const cloud = {
  id: itemId,
  label: "Cloud console",
  username: "admin@example.com",
  version: 5,
  website_editable: true as const,
};
const staging = { id: "d".repeat(26), label: "Staging" };

const trustedSites = [
  {
    id: "trust-live",
    bot: 1,
    origin: "https://sso.example.org:8443",
    name: "Team · editor@example.com",
    source: "1Password",
  },
  {
    // Neither its bot nor its item remains, but the grant must stay visible.
    id: "trust-stale",
    bot: 9,
    origin: "https://login.example.net",
    name: "Former account",
    source: "https://example.com",
  },
];

function entries(...entries: { id: string; label: string }[]) {
  return Response.json({ entries });
}

function pendingResponse() {
  let finish!: (response: Response) => void;
  const pending = new Promise<Response>((resolve) => {
    finish = resolve;
  });
  return { pending, finish };
}

interface BrowseRequest {
  op: "browse_provider";
  id: string;
  browse: Browse;
}

function openVault(initial = data) {
  let current = initial;
  const changes: Change[] = [];
  const edit = vi.fn<(signal?: AbortSignal | null) => Promise<Response>>(() =>
    Promise.resolve(Response.json(current)),
  );
  const browse = vi.fn<
    (body: BrowseRequest, signal?: AbortSignal | null) => Promise<Response>
  >(() => Promise.resolve(Response.json({ entries: [] })));
  vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
    if (path !== "/api/vault")
      return Promise.resolve(new Response(null, { status: 404 }));
    if (typeof init.body === "string") {
      const change = JSON.parse(init.body) as Change | BrowseRequest;
      if (change.op === "browse_provider") return browse(change, init.signal);
      changes.push(change);
      if (change.op === "edit_provider_item") return edit(init.signal);
      if (
        change.op === "lock" ||
        change.op === "unlock" ||
        change.op === "rotate_key"
      ) {
        current = {
          ...current,
          locked: change.op === "lock",
          epoch: current.epoch + 1,
          key_version: current.key_version + Number(change.op === "rotate_key"),
        };
      }
    }
    return Promise.resolve(Response.json(current));
  });
  const user = userEvent.setup();
  const { unmount } = render(
    <VaultPage
      engineKey="test-device"
      bots={[
        { id: 1, name: "First", sessionId: 1n },
        { id: 2, name: "Second", sessionId: 2n },
      ]}
      nodes={[]}
    />,
  );
  return {
    changes,
    browse,
    user,
    edit,
    unmount,
    viewItems: async (name = "Work") => {
      await user.click(
        await screen.findByRole("button", { name: `View items for ${name}` }),
      );
    },
    setOverview: (next: VaultOverview) => {
      current = next;
    },
  };
}

async function editProviderItem(item: CatalogEntry = cloud) {
  const page = openVault(connected);
  page.browse
    .mockResolvedValueOnce(entries(engineering))
    .mockResolvedValueOnce(entries(item))
    .mockResolvedValueOnce(
      Response.json({
        entries: [
          { id: "username", label: "Username", kind: "text", editable: true },
          {
            id: "password",
            label: "Password",
            kind: "password",
            editable: true,
          },
          { id: "team/pin", label: "PIN", kind: "concealed", editable: true },
          { id: "contact", label: "Contact", kind: "email", editable: true },
          { id: "readonly", label: "Managed", kind: "text" },
          { id: "otp", label: "Security code", kind: "otp" },
        ],
      }),
    );
  await page.viewItems();
  await page.user.click(
    await screen.findByRole("button", { name: item.label }),
  );
  await page.user.click(
    await screen.findByRole("button", { name: "Edit item" }),
  );
  return {
    ...page,
    password: screen.getByLabelText("New Password"),
    confirm: screen.getByRole("checkbox", {
      name: "I verified this item has no passkey",
    }),
    save: screen.getByRole("button", { name: "Save to 1Password" }),
  };
}

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("Vault", () => {
  it.each([
    ["http://engine.example.com", "", RpcMethod.VAULT_GET],
    [
      "http://engine.example.com",
      "test-device",
      RpcMethod.NODES_LIST as typeof RpcMethod.VAULT_GET,
    ],
    ["ftp://engine.example.com", "test-device", RpcMethod.VAULT_GET],
  ] as const)(
    "blocks invalid requests at %s (%s, %s)",
    async (origin, key, method) => {
      openOverHttp(origin);
      const fetch = vi.fn();
      vi.stubGlobal("fetch", fetch);
      const request = vaultRequest(key, method);
      await expect(request).rejects.toMatchObject({ status: 403 });
      expect(fetch).not.toHaveBeenCalled();
    },
  );

  it.each(SECURE_ORIGINS)("omits the HTTP note on %s", async (origin) => {
    openSecurely(origin);
    const { user } = openVault();
    await user.click(await screen.findByRole("button", { name: "Add item" }));
    expect(screen.getByLabelText("Password")).toBeRequired();
    expect(screen.queryByRole("note")).toBeNull();
  });

  it("does not expose a server response or parser error in a thrown error", async () => {
    openSecurely(SECURE_ORIGINS[0]);
    vi.stubGlobal("fetch", () =>
      Promise.resolve(new Response("private diagnostic")),
    );
    await expect(
      vaultRequest("test-device", RpcMethod.VAULT_GET),
    ).rejects.toMatchObject({ message: "Vault request failed", status: 502 });
  });

  it("keeps an editor and what was typed on a press outside", async () => {
    const { user } = openVault({ ...data, items: [] });
    await user.click(await screen.findByRole("button", { name: "Add item" }));
    const name = screen.getByLabelText("Name");
    await user.type(name, "Example");
    const layer = document.querySelector('[data-slot="dialog-overlay"]');
    if (layer === null) throw new Error("no layer");
    // Its own style, which jsdom lacks, takes the press back from the body.
    await userEvent
      .setup({ pointerEventsCheck: PointerEventsCheckLevel.Never })
      .click(layer);
    expect(name).toBeVisible();
    expect(name).toHaveValue("Example");
  });

  it("starts an empty Vault with login fields and discards them when changing item type", async () => {
    const { user } = openVault({
      ...data,
      items: [],
      providers: [],
      provider_states: {},
    });
    await user.click(await screen.findByRole("button", { name: "Add item" }));
    const editor = within(screen.getByRole("dialog", { name: "Add item" }));
    expect(editor.getByLabelText("Username")).toBeRequired();
    const password = editor.getByLabelText("Password");
    await user.type(password, "discard");
    await pickOption(user, editor.getByLabelText("Item type"), "API key");
    expect(password).toHaveValue("");
    expect(editor.queryByLabelText("Username")).toBeNull();
    expect(editor.getByLabelText("API key")).toBeRequired();
  });

  it("locks from an open editor, discards drafts and binds unlock to the new epoch", async () => {
    const { user, changes } = openVault();
    expect(await screen.findByText("First · Bot 9")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Edit Account" }));
    const password = screen.getByLabelText("Password");
    await user.type(password, "discard");
    await pressTwice(
      user,
      within(screen.getByRole("dialog")).getByRole("button", {
        name: "Lock now",
      }),
    );
    expect(await screen.findByText(/^Locked\b/u)).toBeVisible();
    expect(password).toHaveValue("");
    expect(screen.queryByRole("button", { name: "Add item" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Edit Account" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Unlock" }));
    expect(changes).toEqual([{ op: "lock" }]);
    await user.click(screen.getByRole("button", { name: "Confirm unlock" }));
    expect(await screen.findByText(/^Unlocked\b/u)).toBeVisible();
    expect(changes[1]).toEqual({ op: "unlock", epoch: 8 });
  });

  it("leaves no value in the page once locked, without an exit", async () => {
    stubExits();
    const { user } = openVault();
    await screen.findByText("First · Bot 9");
    await user.click(screen.getByRole("button", { name: "Edit Account" }));
    const password = screen.getByLabelText("Password");
    await user.type(password, "discard");

    await pressTwice(
      user,
      within(screen.getByRole("dialog")).getByRole("button", {
        name: "Lock now",
      }),
    );

    expect(password).not.toBeInTheDocument();
    expect(password).toHaveValue("");
    expect(document.querySelector('[data-slot="dialog-overlay"]')).toBeNull();
  });

  it("drops drafts after another device locks and unlocks between checks", async () => {
    const { user, setOverview } = openVault();
    await screen.findByRole("button", { name: "Edit Account" });
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    fireEvent.click(screen.getByRole("button", { name: "Edit Account" }));
    const password = screen.getByLabelText("Password");
    fireEvent.change(password, { target: { value: "discard" } });
    setOverview({ ...data, epoch: data.epoch + 2 });
    await act(async () => {
      changed("test-device", [RpcMethod.VAULT_GET]);
      await vi.advanceTimersByTimeAsync(0);
    });
    vi.useRealTimers();
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(password).toHaveValue("");
    await user.click(screen.getByRole("button", { name: "Edit Account" }));
    expect(screen.getByLabelText("Password")).toHaveValue("");
  });

  it("allows deliberate revocation without opening an editor or unlocking", async () => {
    const { user, changes } = openVault({ ...data, locked: true });
    await user.click(
      await screen.findByRole("button", { name: "Delete Account" }),
    );
    expect(screen.queryByLabelText("Password")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Keep" }));
    expect(changes).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Delete Account" }));
    await user.click(screen.getByRole("button", { name: "Delete item" }));
    expect(changes).toEqual([{ op: "delete_item", id: "login" }]);
    expect(await screen.findByText(/^Locked\b/u)).toBeVisible();
  });

  it("lists live and stale site trust and revokes only the chosen entry while locked and offline", async () => {
    const { user, changes, setOverview } = openVault({
      ...data,
      locked: true,
      trusted_sites: trustedSites,
    });
    const section = within(
      await screen.findByRole("region", { name: "Trusted sites" }),
    );
    for (const text of [
      "Team · editor@example.com",
      "https://sso.example.org:8443",
      "1Password",
      "First",
      "Former account",
      "https://login.example.net",
      "https://example.com",
      "Bot 9",
    ])
      expect(section.getByText(text)).toBeVisible();
    setOverview({
      ...data,
      locked: true,
      trusted_sites: trustedSites.slice(0, 1),
    });
    await pressTwice(
      user,
      section.getByRole("button", {
        name: "Revoke Former account at https://login.example.net for Bot 9",
      }),
    );
    await waitFor(() => {
      expect(screen.queryByText("Former account")).toBeNull();
    });
    expect(screen.getByText("Team · editor@example.com")).toBeVisible();
    expect(screen.getByText(/^Locked\b/u)).toBeVisible();
    expect(changes).toEqual([{ op: "revoke_trusted_site", id: "trust-stale" }]);
  });

  it.each([data, { ...data, trusted_sites: [] }])(
    "shows no trusted sites for an older or empty overview (case %#)",
    async (overview) => {
      openVault(overview);
      const section = within(
        await screen.findByRole("region", { name: "Trusted sites" }),
      );
      expect(section.getByText("No trusted sites")).toBeVisible();
      expect(section.queryByRole("button")).toBeNull();
    },
  );

  it("doesn't claim that an unconfirmed revocation succeeded", async () => {
    const { user } = openVault({ ...data, trusted_sites: trustedSites });
    const revoke = await screen.findByRole("button", {
      name: /^Revoke Team/u,
    });
    vi.stubGlobal("fetch", () =>
      Promise.resolve(new Response("private diagnostic", { status: 503 })),
    );
    await pressTwice(user, revoke);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Revocation not confirmed. Refresh to check.",
    );
    expect(screen.queryByText("No trusted sites")).toBeNull();
    expect(document.body).not.toHaveTextContent("private diagnostic");
    vi.stubGlobal("fetch", () =>
      Promise.resolve(Response.json({ ...data, trusted_sites: trustedSites })),
    );
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(
      await screen.findByRole("button", { name: /^Revoke Team/u }),
    ).toBeEnabled();
  });

  it("warns before rotation and displays the new key version only after confirmation", async () => {
    const { user, changes } = openVault();
    await user.click(await screen.findByRole("button", { name: "Rotate key" }));
    expect(changes).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Confirm rotation" }));
    expect(await screen.findByText("Unlocked · Key v3")).toBeVisible();
    expect(changes).toEqual([{ op: "rotate_key", epoch: 7 }]);
  });

  it("connects a dedicated Dashlane account without accepting a raw password or granting implicit access", async () => {
    openOverHttp();
    const { user, changes } = openVault({
      ...data,
      providers: [],
      items: [],
      available: [{ kind: "op", node: null, fields: [] }, dashlane],
    });
    expect(
      await screen.findByRole("button", { name: "Connect 1Password" }),
    ).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "Connect Dashlane" }),
    ).toBeNull();
    await user.click(screen.getByRole("button", { name: "Add provider" }));
    const editor = within(screen.getByRole("dialog"));
    await user.click(editor.getByLabelText("Provider and location"));
    await user.click(editor.getByRole("option", { name: "Dashlane · Engine" }));
    expect(editor.getByLabelText("Provider and location")).toHaveTextContent(
      "Dashlane · Engine",
    );
    expect(editor.getByText(/dcli devices register/)).toBeVisible();
    expect(editor.getByRole("note")).toHaveTextContent(/\bHTTP\b/u);
    const keys = editor.getByLabelText("Service device keys");
    expect(keys).toHaveAttribute("type", "password");
    await user.type(editor.getByLabelText("Name"), team.name);
    await user.type(keys, "not-a-device-key");
    const add = editor.getByRole("button", { name: "Add provider" });
    await user.click(add);
    expect(editor.getByRole("alert")).toHaveTextContent(/dls_/);
    expect(changes).toEqual([]);
    await user.clear(keys);
    await user.type(keys, "dls_fake_example");
    await user.click(editor.getByRole("checkbox", { name: "First" }));
    await user.click(add);
    expect(changes).toEqual([
      {
        op: "save_provider",
        epoch: data.epoch,
        provider: { ...team, id: "" },
        values: { token: "dls_fake_example" },
      },
    ]);
    expect(keys).toHaveValue("");
  });

  it("offers only advertised connections and tests Dashlane without linking an item", async () => {
    const { user, setOverview, browse, changes } = openVault({
      ...data,
      providers: [],
      available: [dashlane],
    });
    expect(
      await screen.findByRole("button", { name: "Add provider" }),
    ).toBeVisible();
    expect(screen.queryByText(/Connect Dashlane|1Password/)).toBeNull();
    setOverview({ ...mixed, providers: [team], available: [dashlane] });
    await user.click(screen.getByRole("button", { name: "Refresh" }));
    const test = await screen.findByRole("button", { name: "Test connection" });
    expect(screen.queryByLabelText("Search Dashlane items")).toBeNull();
    expect(screen.queryByText(/Connect Dashlane|1Password/)).toBeNull();
    await user.click(test);
    expect(await screen.findByText("Connection successful")).toBeVisible();
    expect(browse.mock.calls.map(([body]) => body)).toEqual([
      { ...provider, id: team.id, browse: { action: "test" } },
    ]);
    await user.click(screen.getByRole("button", { name: "Add item" }));
    expect(screen.queryByLabelText("Source")).toBeNull();
    expect(changes).toEqual([]);
  });

  it("opens only the selected Dashlane catalog and reads fields without offering edits", async () => {
    const { user, browse, changes, viewItems } = openVault(mixed);
    browse.mockImplementation(({ id, browse }) => {
      if (browse.action === "vaults")
        return Promise.resolve(
          entries(id === team.id ? teamVault : engineering),
        );
      if (browse.action === "items")
        return Promise.resolve(entries(id === team.id ? dashboard : cloud));
      return Promise.resolve(
        Response.json({
          entries: [
            { id: "username", label: "Team email", kind: "email" },
            { id: "password", label: "Team password", kind: "password" },
            { id: "otp", label: "Team code", kind: "otp" },
          ],
        }),
      );
    });
    await screen.findByRole("button", { name: "View items for Work" });
    expect(browse).not.toHaveBeenCalled();
    await viewItems(team.name);
    const login = await screen.findByRole("button", { name: dashboard.label });
    await user.type(screen.getByLabelText("Search Dashlane items"), "BOARD");
    expect(login).toBeVisible();
    expect(screen.queryByRole("button", { name: cloud.label })).toBeNull();
    expect(browse.mock.calls.map(([body]) => body)).toEqual([
      { ...provider, id: team.id, browse: { action: "vaults" } },
      {
        ...provider,
        id: team.id,
        browse: { action: "items", vault: teamVault.id },
      },
    ]);
    await user.click(login);
    expect(await screen.findByText("Team email")).toBeVisible();
    expect(screen.getByText("Team password")).toBeVisible();
    expect(screen.getByText("Team code")).toBeVisible();
    expect(screen.queryByRole("button", { name: "Edit item" })).toBeNull();
    expect(browse.mock.calls.at(-1)?.[0]).toEqual({
      ...provider,
      id: team.id,
      browse: { action: "fields", vault: teamVault.id, item: dashboard.id },
    });
    expect(document.body).not.toHaveTextContent(dashboard.id);
    expect(changes).toEqual([]);
  });

  it("drops malformed Dashlane entries without hiding healthy 1Password results", async () => {
    const { browse, user, viewItems } = openVault(mixed);
    browse.mockImplementation(({ id, browse }) => {
      if (browse.action === "vaults")
        return Promise.resolve(
          entries(id === team.id ? teamVault : engineering),
        );
      return Promise.resolve(
        entries(id === team.id ? { ...dashboard, id: itemId } : cloud),
      );
    });
    await viewItems(team.name);
    expect(await screen.findByRole("alert")).toHaveTextContent(/Dashlane/);
    await user.click(screen.getByRole("button", { name: "Back to Vault" }));
    await viewItems();
    expect(
      await screen.findByRole("button", { name: cloud.label }),
    ).toBeVisible();
    expect(screen.queryByText(dashboard.label)).toBeNull();
  });

  it("tests a saved 1Password connection separately from live lookup", async () => {
    const { user, browse, changes } = openVault(connected);
    const test = await screen.findByRole("button", { name: "Test connection" });
    await user.click(test);
    expect(await screen.findByText(/Connection successful/)).toBeVisible();
    expect(browse.mock.calls.map(([body]) => body)).toEqual([
      { ...provider, browse: { action: "test" } },
    ]);
    browse.mockResolvedValueOnce(
      new Response("private error", { status: 503 }),
    );
    await user.click(screen.getByRole("button", { name: "Test connection" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      /Connection failed/,
    );
    expect(
      screen.queryByText(/private error|Connection successful/),
    ).toBeNull();
    expect(changes).toEqual([]);
  });

  it("filters by actual usernames, not the connection email, and expands fields on demand", async () => {
    const name = "owner@example.com";
    const { user, browse, changes, viewItems } = openVault({
      ...connected,
      providers: connected.providers.map((entry) => ({ ...entry, name })),
    });
    browse
      .mockResolvedValueOnce(entries(engineering, operations))
      .mockResolvedValueOnce(entries(cloud))
      .mockResolvedValueOnce(entries(staging))
      .mockResolvedValueOnce(
        Response.json({
          entries: [
            { id: "field1", label: "Account name", kind: "text" },
            { id: "field2", label: "Security code", kind: "otp" },
          ],
        }),
      );
    await viewItems(name);
    const consoleItem = await screen.findByRole("button", {
      name: cloud.label,
    });
    const other = await screen.findByRole("button", { name: staging.label });
    expect(consoleItem).toHaveTextContent(cloud.username);
    expect(consoleItem).toHaveTextContent(engineering.label);
    expect(consoleItem).not.toHaveTextContent(name);
    expect(other).toHaveTextContent(operations.label);
    expect(other).not.toHaveTextContent(name);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.queryByText("Account name")).toBeNull();
    const search = screen.getByLabelText("Search 1Password items");
    await user.type(search, name);
    expect(screen.queryByRole("button", { name: cloud.label })).toBeNull();
    expect(screen.queryByRole("button", { name: staging.label })).toBeNull();
    await user.clear(search);
    await user.type(search, "ADMIN");
    expect(screen.queryByRole("button", { name: staging.label })).toBeNull();
    const match = screen.getByRole("button", { name: cloud.label });
    expect(match).toBeVisible();
    expect(browse.mock.calls.map(([body]) => body)).toEqual([
      { ...provider, browse: { action: "vaults" } },
      { ...provider, browse: { action: "items", vault } },
      { ...provider, browse: { action: "items", vault: operations.id } },
    ]);

    await user.click(match);
    expect(await screen.findByText("Account name")).toBeVisible();
    expect(screen.getByText("Security code")).toBeVisible();
    const code = within(screen.getByTitle("One-time password"));
    expect(code.getByRole("term")).toHaveTextContent("Security code");
    expect(code.getByRole("definition")).toHaveTextContent("One-time password");
    expect(screen.queryByText(/field1|field2|op:\/\//)).toBeNull();
    expect(screen.queryByRole("checkbox")).toBeNull();
    expect(screen.queryByLabelText("Website origin")).toBeNull();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.queryByText("Ask each time")).toBeNull();
    expect(screen.queryByText("Use selected fields")).toBeNull();
    expect(browse.mock.calls[3]?.[0]).toEqual({
      ...provider,
      browse: { action: "fields", vault, item: itemId },
    });
    await user.click(match);
    expect(screen.queryByText("Account name")).toBeNull();
    expect(changes).toEqual([]);
  });

  it("keeps a genuine login username even when it matches the connection name", async () => {
    const { browse, viewItems } = openVault({
      ...connected,
      providers: connected.providers.map((entry) => ({
        ...entry,
        name: cloud.username,
      })),
    });
    browse
      .mockResolvedValueOnce(entries(engineering))
      .mockResolvedValueOnce(entries(cloud, staging));
    await viewItems(cloud.username);
    expect(
      await screen.findByRole("button", { name: cloud.label }),
    ).toHaveTextContent(cloud.username);
    expect(
      screen.getByRole("button", { name: staging.label }),
    ).not.toHaveTextContent(cloud.username);
  });

  it.each([
    { username: "private\ntext" },
    { password: "unexpected value" },
    { version: Number.MAX_SAFE_INTEGER + 1 },
  ])(
    "rejects unsafe 1Password item metadata without displaying it (case %#)",
    async (extra) => {
      const { browse, viewItems } = openVault(connected);
      browse
        .mockResolvedValueOnce(entries(engineering))
        .mockResolvedValueOnce(entries({ ...cloud, ...extra }));
      await viewItems();
      expect(await screen.findByRole("alert")).toBeVisible();
      expect(document.body).not.toHaveTextContent(
        /Cloud console|private text|unexpected value/,
      );
    },
  );

  it("keeps identical vault and item IDs scoped to their connection", async () => {
    const { user, browse, viewItems } = openVault({
      ...connected,
      providers: [
        ...connected.providers,
        ...connected.providers.map((entry) => ({
          ...entry,
          id: "other",
          name: "Other",
        })),
      ],
      provider_states: { ...connected.provider_states, other: "ready" },
    });
    browse.mockImplementation(({ id, browse }) => {
      if (browse.action === "vaults")
        return Promise.resolve(entries(engineering));
      if (browse.action === "items")
        return Promise.resolve(
          entries(id === "other" ? { ...cloud, label: "Payroll" } : cloud),
        );
      return Promise.resolve(
        Response.json({
          entries: [{ id: "login", label: `${id} login`, kind: "text" }],
        }),
      );
    });
    await viewItems();
    expect(
      await screen.findByRole("button", { name: cloud.label }),
    ).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Back to Vault" }));
    await viewItems("Other");
    await user.click(await screen.findByRole("button", { name: "Payroll" }));
    expect(screen.queryByText(cloud.label)).toBeNull();
    expect(await screen.findByText("other login")).toBeVisible();
    expect(screen.queryByText("external login")).toBeNull();
  });

  it("requires passkey verification and writes only explicit changes to the original revision", async () => {
    openOverHttp();
    const { user, password, confirm, save, changes, browse } =
      await editProviderItem();
    expect(screen.getByRole("note")).toHaveTextContent(/\bHTTP\b/u);
    expect(password).toHaveAttribute("type", "password");
    expect(password).toHaveValue("");
    const pin = screen.getByLabelText("New PIN");
    expect(pin).toHaveAttribute("type", "password");
    expect(screen.getByLabelText("New Contact")).toHaveValue("");
    expect(screen.queryByLabelText("New Managed")).toBeNull();
    expect(screen.queryByLabelText("New Security code")).toBeNull();
    const title = "Cloud account";
    const website = "https://login.example.com/account";
    await user.type(screen.getByLabelText("New title"), title);
    await user.type(screen.getByLabelText("New primary website"), website);
    await user.type(screen.getByLabelText("New Username"), "operator");
    await user.type(password, "example replacement");
    await user.type(pin, "example pin");
    expect(confirm).not.toBeChecked();
    expect(save).toBeDisabled();
    await user.click(save);
    expect(changes).toEqual([]);
    await user.click(confirm);
    browse
      .mockResolvedValueOnce(entries(engineering))
      .mockResolvedValueOnce(entries({ ...cloud, label: title }));
    await user.click(save);
    expect(changes).toEqual([
      {
        op: "edit_provider_item",
        id: provider.id,
        epoch: provider.epoch,
        edit: {
          vault,
          item: itemId,
          version: cloud.version,
          no_passkey: true,
          title,
          website,
          values: {
            username: "operator",
            password: "example replacement",
            "team/pin": "example pin",
          },
        },
      },
    ]);
    expect(await screen.findByRole("button", { name: title })).toBeVisible();
    expect(screen.queryByText(cloud.label)).toBeNull();
    expect(password).toHaveValue("");
    expect(pin).toHaveValue("");
  });

  it.each([
    ["http://192.168.0.10:8080/login", true],
    ["ftp://example.com", false],
    ["example.com", false],
    ["http://user@example.com", false],
  ])(
    "saves the primary website %s only if it is a web address",
    async (website, accepted) => {
      const { user, confirm, save, changes } = await editProviderItem();
      await user.type(screen.getByLabelText("New primary website"), website);
      await user.click(confirm);
      await user.click(save);
      expect(changes).toHaveLength(accepted ? 1 : 0);
      if (accepted) expect(changes[0]).toMatchObject({ edit: { website } });
    },
  );

  it("discards a cancelled draft and requires fresh verification even for the same item", async () => {
    const { user, password, confirm, changes } = await editProviderItem({
      ...staging,
      version: 2,
    });
    expect(screen.queryByLabelText("New primary website")).toBeNull();
    await user.type(password, "discard");
    await user.click(confirm);
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(password).toHaveValue("");
    await user.click(await screen.findByRole("button", { name: "Edit item" }));
    expect(screen.getByLabelText("New Password")).toHaveValue("");
    expect(
      screen.getByRole("checkbox", {
        name: "I verified this item has no passkey",
      }),
    ).not.toBeChecked();
    expect(changes).toEqual([]);
  });

  it.each([409, 503])(
    "clears replacements on an unconfirmed %i write without leaking diagnostics or retrying",
    async (status) => {
      const { user, password, confirm, save, edit, changes } =
        await editProviderItem();
      edit.mockResolvedValueOnce(
        new Response("private diagnostic", { status }),
      );
      await user.type(password, "discard");
      await user.click(confirm);
      await user.click(save);
      expect(await screen.findByRole("alert")).toHaveTextContent(
        /Check the item in 1Password/,
      );
      expect(document.body).not.toHaveTextContent(/private diagnostic|discard/);
      expect(password).toHaveValue("");
      expect(confirm).not.toBeChecked();
      expect(save).toBeDisabled();
      expect(changes).toHaveLength(1);
    },
  );

  it.each(["locking Vault", "leaving Settings"])(
    "aborts an in-flight item edit and wipes its draft when %s",
    async (action) => {
      const { user, password, confirm, save, edit, unmount, browse } =
        await editProviderItem();
      const { pending, finish } = pendingResponse();
      edit.mockReturnValueOnce(pending);
      await user.type(password, "discard");
      await user.click(confirm);
      await user.click(save);
      if (action === "locking Vault") {
        const editor = within(
          screen.getByRole("dialog", { name: "Edit item" }),
        );
        await pressTwice(
          user,
          editor.getByRole("button", { name: "Lock now" }),
        );
        expect(await screen.findByText(/^Locked\b/u)).toBeVisible();
      } else {
        unmount();
      }
      expect(password).toHaveValue("");
      expect(edit.mock.calls[0]?.[0]?.aborted).toBe(true);
      await act(async () => {
        finish(Response.json(connected));
        await pending;
      });
      expect(browse).toHaveBeenCalledTimes(3);
      expect(screen.queryByText(cloud.username)).toBeNull();
      if (action === "locking Vault")
        expect(screen.getByText(/^Locked\b/u)).toBeVisible();
    },
  );

  it("keeps legacy links revocable without letting their references, site or access be edited", async () => {
    const { user, changes } = openVault({ ...connected, items: linkedItems });
    expect(
      await screen.findByText("1 bot · Automatic via 1Password"),
    ).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Edit Account" }));
    for (const label of [
      "Password reference",
      "Password",
      "Website origin",
      "Source",
      "Approval",
    ])
      expect(screen.queryByLabelText(label)).toBeNull();
    expect(screen.queryByRole("checkbox", { name: "Second" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Delete" }));
    await user.click(screen.getByRole("button", { name: "Delete item" }));
    expect(changes).toEqual([{ op: "delete_item", id: "login" }]);
  });

  it.each([
    // The engine reports no grant for a link without a site until it is on.
    { origin: "", bots: [], approval: "ask" as const },
    { origin: "https://example.com", bots: [2], approval: "auto" as const },
  ])(
    "allows desktop typing for a 1Password link under the connection's grant (origin '$origin')",
    async (grant) => {
      const items = linkedItems.map((item) => ({ ...item, ...grant }));
      const { user, changes } = openVault({ ...connected, items });
      await user.click(
        await screen.findByRole("button", { name: "Edit Account" }),
      );
      const desktop = screen.getByRole("checkbox", {
        name: "Allow desktop typing",
      });
      expect(desktop).not.toBeChecked();
      const save = screen.getByRole("button", { name: "Save changes" });
      await user.click(save);
      expect(changes[0]).toEqual({
        op: "save_item",
        epoch: 7,
        item: items[0],
        values: {},
      });
      await user.click(screen.getByRole("button", { name: "Edit Account" }));
      await user.click(
        screen.getByRole("checkbox", { name: "Allow desktop typing" }),
      );
      await user.click(screen.getByRole("button", { name: "Save changes" }));
      expect(changes[1]).toEqual({
        op: "save_item",
        epoch: 7,
        item: { ...items[0], bots: [2], approval: "auto", desktop: true },
        values: {},
      });
    },
  );

  it("offers no desktop typing for a 1Password link when no bot has the connection", async () => {
    const { user, changes } = openVault({
      ...connected,
      providers: connected.providers.map((entry) => ({ ...entry, bots: [] })),
      items: linkedItems.map((item) => ({
        ...item,
        bots: [],
        approval: "ask" as const,
        desktop: true,
      })),
    });
    await user.click(
      await screen.findByRole("button", { name: "Edit Account" }),
    );
    expect(
      screen.queryByRole("checkbox", { name: "Allow desktop typing" }),
    ).toBeNull();
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(changes[0]).toMatchObject({
      item: { bots: [], approval: "ask", desktop: false },
    });
  });

  it("keeps healthy results on partial failure, redacts diagnostics and refreshes the live inventory", async () => {
    const { user, browse, changes, viewItems } = openVault(connected);
    browse
      .mockResolvedValueOnce(entries(engineering, operations))
      .mockResolvedValueOnce(new Response("private error", { status: 503 }))
      .mockResolvedValueOnce(entries(staging))
      .mockResolvedValueOnce(entries(engineering))
      .mockResolvedValueOnce(entries(cloud));
    await viewItems();
    expect(await screen.findByRole("alert")).toBeVisible();
    expect(
      await screen.findByRole("button", { name: staging.label }),
    ).toBeVisible();
    expect(screen.queryByText(/private error/)).toBeNull();
    await user.click(screen.getByRole("button", { name: "Refresh 1Password" }));
    expect(
      await screen.findByRole("button", { name: cloud.label }),
    ).toBeVisible();
    expect(screen.queryByRole("button", { name: staging.label })).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(changes).toEqual([]);
  });

  it("shows the items of a list that says it is not whole, and a note", async () => {
    const { browse, viewItems } = openVault(connected);
    browse
      .mockResolvedValueOnce(entries(engineering))
      .mockResolvedValueOnce(
        Response.json({ entries: [staging], partial: true }),
      );
    await viewItems();
    expect(
      await screen.findByRole("button", { name: staging.label }),
    ).toBeVisible();
    expect(
      await screen.findByText("Some 1Password items can't be shown."),
    ).toHaveRole("status");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("shows the items of the vaults it knows when the vault list is not whole, and a note", async () => {
    const { browse, viewItems } = openVault(connected);
    browse
      .mockResolvedValueOnce(
        Response.json({ entries: [engineering], partial: true }),
      )
      .mockResolvedValueOnce(entries(staging));
    await viewItems();
    expect(
      await screen.findByRole("button", { name: staging.label }),
    ).toBeVisible();
    expect(
      await screen.findByText("Some 1Password items can't be shown."),
    ).toHaveRole("status");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("shows only the failure when one vault fails and another is not whole", async () => {
    const { browse, viewItems } = openVault(connected);
    browse
      .mockResolvedValueOnce(entries(engineering, operations))
      .mockResolvedValueOnce(
        Response.json({ entries: [staging], partial: true }),
      )
      .mockResolvedValueOnce(new Response(null, { status: 503 }));
    await viewItems();
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not load all 1Password items.",
    );
    expect(
      await screen.findByRole("button", { name: staging.label }),
    ).toBeVisible();
    await waitFor(() => {
      expect(screen.queryByText("Loading…")).toBeNull();
    });
    expect(screen.queryByText(/can't be shown/)).toBeNull();
  });

  it("rejects unexpected field references without rendering the payload", async () => {
    const { user, browse, changes, viewItems } = openVault(connected);
    browse
      .mockResolvedValueOnce(entries(engineering))
      .mockResolvedValueOnce(entries(cloud))
      .mockResolvedValueOnce(
        Response.json({
          entries: [
            {
              id: "password",
              label: "Private label",
              kind: "password",
              reference: `op://${vault}/${itemId}/password`,
            },
          ],
        }),
      );
    await viewItems();
    await user.click(await screen.findByRole("button", { name: cloud.label }));
    expect(await screen.findByText("Could not load fields.")).toBeVisible();
    expect(screen.queryByText(/op:\/\/|Private label/)).toBeNull();
    expect(changes).toEqual([]);
  });

  it("does not show a late field result after closing its item", async () => {
    const { user, browse, viewItems } = openVault(connected);
    const { pending, finish } = pendingResponse();
    browse
      .mockResolvedValueOnce(entries(engineering))
      .mockResolvedValueOnce(entries(cloud, staging))
      .mockReturnValueOnce(pending)
      .mockResolvedValueOnce(
        Response.json({
          entries: [{ id: "login", label: "Current login", kind: "text" }],
        }),
      );
    await viewItems();
    const item = await screen.findByRole("button", { name: cloud.label });
    await user.click(item);
    await user.click(item);
    await user.click(screen.getByRole("button", { name: staging.label }));
    expect(await screen.findByText("Current login")).toBeVisible();
    expect(screen.queryByRole("button", { name: "Edit item" })).toBeNull();
    expect(browse.mock.calls[2]?.[1]?.aborted).toBe(true);
    await act(async () => {
      finish(
        Response.json({
          entries: [{ id: "login", label: "Stale login", kind: "text" }],
        }),
      );
      await pending;
    });
    expect(screen.queryByText("Stale login")).toBeNull();
    expect(screen.getByText("Current login")).toBeVisible();
  });

  it("aborts pending inventory on lock and ignores even a late successful response", async () => {
    const { user, browse, changes, viewItems } = openVault(connected);
    const { pending, finish } = pendingResponse();
    browse.mockReturnValueOnce(pending);
    await viewItems();
    await waitFor(() => {
      expect(browse).toHaveBeenCalledTimes(1);
    });
    await pressTwice(user, screen.getByRole("button", { name: "Lock now" }));
    expect(await screen.findByText(/^Locked\b/u)).toBeVisible();
    expect(browse.mock.calls[0]?.[1]?.aborted).toBe(true);
    await act(async () => {
      finish(Response.json({ entries: [{ id: vault, label: "Late vault" }] }));
      await pending;
    });
    expect(browse).toHaveBeenCalledTimes(1);
    expect(screen.queryByLabelText("Search 1Password items")).toBeNull();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(changes).toEqual([{ op: "lock" }]);
  });

  it.each([403, 409])(
    "discards live results and rechecks access on a %i field lookup",
    async (status) => {
      const { user, browse, setOverview, changes, viewItems } =
        openVault(connected);
      browse
        .mockResolvedValueOnce(entries(engineering))
        .mockResolvedValueOnce(entries(cloud))
        .mockResolvedValueOnce(new Response("private diagnostic", { status }));
      await viewItems();
      const item = await screen.findByRole("button", { name: cloud.label });
      setOverview(
        status === 403 ? data : { ...connected, locked: true, epoch: 8 },
      );
      await user.click(item);
      expect(
        await screen.findByText(status === 403 ? /Node offline/ : /^Locked\b/u),
      ).toBeVisible();
      expect(screen.queryByText(/Cloud console|private diagnostic/)).toBeNull();
      expect(changes).toEqual([]);
    },
  );

  it("keeps manual references and per-item grants for Bitwarden", async () => {
    const { user, browse } = openVault({
      ...connected,
      providers: data.providers.map((entry) => ({ ...entry, kind: "bw" })),
    });
    const edit = await screen.findByRole("button", { name: "Edit Account" });
    expect(
      screen.queryByRole("button", { name: "Test connection" }),
    ).toBeNull();
    expect(
      screen.queryByRole("button", { name: "Browse 1Password" }),
    ).toBeNull();
    await user.click(edit);
    await user.type(screen.getByLabelText("Password"), "discard");
    await pickOption(
      user,
      screen.getByLabelText("Source"),
      "Work · Bitwarden · Engine",
    );
    expect(screen.queryByDisplayValue("discard")).toBeNull();
    expect(screen.getByLabelText("Password reference")).toBeRequired();
    expect(screen.getByRole("checkbox", { name: "First" })).toBeDisabled();
    const second = screen.getByRole("checkbox", { name: "Second" });
    expect(second).not.toBeChecked();
    await user.click(second);
    const approval = screen.getByRole("combobox", { name: "Approval" });
    expect(approval).toBeVisible();
    expect(approval).toHaveTextContent("Ask each time");
    expect(
      screen.queryByRole("button", { name: "Browse 1Password" }),
    ).toBeNull();
    expect(browse).not.toHaveBeenCalled();
  });

  it("explains offline readers and prevents in-place credential replacement for linked items", async () => {
    openOverHttp();
    const { user, browse } = openVault({
      ...data,
      providers: data.providers.map((provider) => ({
        ...provider,
        fields: [{ id: "token", label: "Token", kind: "concealed" }],
      })),
      items: linkedItems,
    });
    expect(await screen.findByText(/Node offline/)).toBeVisible();
    expect(
      screen.getByRole("button", { name: "Test connection" }),
    ).toBeDisabled();
    expect(
      screen.getByRole("button", { name: "View items for Work" }),
    ).toBeDisabled();
    expect(browse).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Edit Work" }));
    expect(
      screen.getByText(/Delete .*links before replacing credentials/u),
    ).toBeVisible();
    expect(
      screen.queryByRole("checkbox", { name: "Replace all credentials" }),
    ).toBeNull();
    expect(screen.queryByLabelText("Token")).toBeNull();
    expect(screen.queryByRole("note")).toBeNull();
  });

  it.each(["One hour", "Until midnight"])(
    "limits %s to the selected bots and resets automatic use",
    async (preset) => {
      const now = new Date(2026, 11, 28, 23, 20);
      vi.useFakeTimers({ toFake: ["Date"] });
      vi.setSystemTime(now);
      const { user, changes } = openVault();
      await user.click(
        await screen.findByRole("button", { name: "Edit Account" }),
      );
      await user.click(screen.getByRole("checkbox", { name: "Second" }));
      await user.click(screen.getByRole("checkbox", { name: "First" }));
      const approval = screen.getByRole("combobox", { name: "Approval" });
      await pickOption(user, approval, "Allow automatic use");
      expect(approval).toHaveTextContent("Allow automatic use");
      await user.click(screen.getByRole("button", { name: preset }));
      expect(approval).toHaveTextContent("Ask each time");
      await user.click(screen.getByRole("button", { name: "Save changes" }));
      expect(changes[0]).toMatchObject({
        op: "save_item",
        item: {
          approval: "ask",
          bots: [2],
          expires_at:
            preset === "One hour"
              ? now.getTime() / 1000 + 3600
              : new Date(2026, 11, 29).getTime() / 1000,
        },
      });
    },
  );

  it("generates and saves a confirmed replacement over HTTP with one warning", async () => {
    openOverHttp();
    const { user, changes } = openVault();
    const edit = await screen.findByRole("button", { name: "Edit Account" });
    expect(screen.queryByRole("note")).toBeNull();
    await user.click(edit);
    expect(screen.getByRole("note")).toHaveTextContent(/\bHTTP\b/u);
    const password = screen.getByLabelText<HTMLInputElement>("Password");
    expect(password).toHaveValue("");
    await user.click(screen.getByRole("button", { name: "Generate password" }));
    expect(password.value).toHaveLength(24);
    const confirm = screen.getByRole("checkbox", {
      name: "Replace Password in Vault only",
    });
    await user.click(confirm);
    await user.click(screen.getByRole("button", { name: "Generate password" }));
    expect(confirm).not.toBeChecked();
    const replacement = password.value;
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Confirm each new password",
    );
    expect(changes).toEqual([]);
    await user.click(confirm);
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(changes).toEqual([
      {
        op: "save_item",
        epoch: 7,
        item: data.items[0],
        values: { password: replacement },
      },
    ]);
    expect(password).toHaveValue("");
  });

  it("omits untouched fields instead of replacing saved values with blanks", async () => {
    const { user, changes } = openVault();
    await user.click(
      await screen.findByRole("button", { name: "Edit Account" }),
    );
    await user.type(screen.getByLabelText("User"), "edited");
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await waitFor(() => {
      expect(changes).toEqual([
        {
          op: "save_item",
          epoch: 7,
          item: data.items[0],
          values: { username: "edited" },
        },
      ]);
    });
  });

  it("requires replacement values when an edit changes the site and never widens a path to a whole origin", async () => {
    const { user, changes } = openVault();
    await user.click(
      await screen.findByRole("button", { name: "Edit Account" }),
    );
    const previous = screen.getByLabelText("Password");
    await user.type(previous, "previous site");
    await user.click(screen.getByRole("button", { name: "Show Password" }));
    fireEvent.change(screen.getByLabelText("Website origin"), {
      target: { value: "https://example.com/private" },
    });
    expect(screen.getByLabelText("User")).toBeRequired();
    expect(screen.getByLabelText("Password")).toBeRequired();
    expect(previous).toHaveValue("");
    expect(screen.getByLabelText("Password")).toHaveValue("");
    expect(screen.getByLabelText("Password")).toHaveAttribute(
      "type",
      "password",
    );
    expect(screen.getByRole("checkbox", { name: "First" })).not.toBeChecked();
    await user.type(screen.getByLabelText("User"), "edited");
    await user.type(screen.getByLabelText("Password"), "sample");
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      /exact .*origin/,
    );
    expect(changes).toEqual([]);
  });

  it("saves an HTTP login site as it is, never as HTTPS", async () => {
    const { user, changes } = openVault();
    await user.click(await screen.findByRole("button", { name: "Add item" }));
    await user.type(screen.getByLabelText("Name"), "Example");
    await user.type(
      screen.getByLabelText("Website origin"),
      "http://example.com",
    );
    await user.type(screen.getByLabelText("Username"), "example");
    await user.type(screen.getByLabelText("Password"), "sample");
    const editor = within(screen.getByRole("dialog"));
    await user.click(editor.getByRole("button", { name: "Add item" }));
    expect(changes).toMatchObject([{ item: { origin: "http://example.com" } }]);
  });

  it("saves an explicitly selected automatic grant with a confirmed replacement", async () => {
    const { user, changes } = openVault();
    await user.click(
      await screen.findByRole("button", { name: "Edit Account" }),
    );
    await user.type(screen.getByLabelText("Password"), "replacement");
    await user.click(
      screen.getByRole("checkbox", { name: "Replace Password in Vault only" }),
    );
    await pickOption(
      user,
      screen.getByRole("combobox", { name: "Approval" }),
      "Allow automatic use",
    );
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    const item = { ...data.items[0], approval: "auto" };
    await waitFor(() => {
      expect(changes).toEqual([
        {
          op: "save_item",
          epoch: 7,
          item,
          values: { password: "replacement" },
        },
      ]);
    });
  });

  it("turns desktop typing on only by choice and drops it with automatic use", async () => {
    const { user, changes } = openVault();
    await user.click(
      await screen.findByRole("button", { name: "Edit Account" }),
    );
    const typing = () =>
      screen.queryByRole("checkbox", { name: "Allow desktop typing" });
    const allow = async () => {
      await pickOption(
        user,
        screen.getByRole("combobox", { name: "Approval" }),
        "Allow automatic use",
      );
      const box = screen.getByRole("checkbox", {
        name: "Allow desktop typing",
      });
      expect(box).not.toBeChecked();
      await user.click(box);
      expect(box).toBeChecked();
    };
    expect(typing()).toBeNull();
    await allow();
    await pickOption(
      user,
      screen.getByRole("combobox", { name: "Approval" }),
      "Ask each time",
    );
    expect(typing()).toBeNull();
    // Automatic use coming back must not bring the old choice with it.
    await allow();
    await user.click(screen.getByRole("checkbox", { name: "First" }));
    expect(typing()).toBeNull();
    await user.click(screen.getByRole("checkbox", { name: "First" }));
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(changes[0]).toMatchObject({
      item: { bots: [1], approval: "ask", desktop: false },
    });
    await user.click(
      await screen.findByRole("button", { name: "Edit Account" }),
    );
    await allow();
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(changes[1]).toEqual({
      op: "save_item",
      epoch: 7,
      item: { ...data.items[0], approval: "auto", desktop: true },
      values: {},
    });
  });

  it("gives bots an item without a website only for desktop typing and says why saving is blocked", async () => {
    const { user, changes } = openVault();
    await user.click(await screen.findByRole("button", { name: "Add item" }));
    const editor = within(screen.getByRole("dialog", { name: "Add item" }));
    await user.type(editor.getByLabelText("Name"), "Desk app");
    await user.type(editor.getByLabelText("Username"), "example");
    await user.type(editor.getByLabelText("Password"), "sample");
    await user.click(editor.getByRole("checkbox", { name: "Second" }));
    const add = editor.getByRole("button", { name: "Add item" });
    await user.click(add);
    expect(editor.getByRole("alert")).toHaveTextContent(
      /Without a website.*desktop typing/,
    );
    await pickOption(
      user,
      editor.getByRole("combobox", { name: "Approval" }),
      "Allow automatic use",
    );
    await user.click(add);
    expect(editor.getByRole("alert")).toBeVisible();
    expect(changes).toEqual([]);
    await user.click(
      editor.getByRole("checkbox", { name: "Allow desktop typing" }),
    );
    await user.click(add);
    expect(changes).toEqual([
      {
        op: "save_item",
        epoch: 7,
        item: {
          id: "",
          name: "Desk app",
          fields: [
            { id: "username", label: "Username", kind: "text" },
            { id: "password", label: "Password", kind: "password" },
          ],
          origin: "",
          provider: null,
          bots: [2],
          approval: "auto",
          desktop: true,
          expires_at: null,
        },
        values: { username: "example", password: "sample" },
      },
    ]);
  });

  it("saves an item without a website or bots as before", async () => {
    const { user, changes } = openVault({
      ...data,
      items: data.items.map((item) => ({ ...item, origin: "", bots: [] })),
    });
    expect(await screen.findByText("No bot access")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Edit Account" }));
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(changes[0]).toMatchObject({
      item: { origin: "", bots: [], approval: "ask", desktop: false },
    });
  });

  it("lists desktop typing in an item's permissions and its use in activity", async () => {
    openVault({
      ...data,
      items: data.items.map((item) => ({
        ...item,
        origin: "",
        approval: "auto",
        desktop: true,
      })),
      activity: [{ at: 1, bot: 1, origin: "desktop", outcome: "submitted" }],
    });
    expect(
      await screen.findByText("1 bot · Automatic · Desktop typing"),
    ).toBeVisible();
    const activity = within(
      screen.getByRole("region", { name: "Vault activity" }),
    );
    expect(activity.getByText("Desktop")).toBeVisible();
    expect(activity.getByText("Submitted")).toBeVisible();
  });

  it("saves only explicitly selected bots when expanding or revoking provider access", async () => {
    const { user, changes } = openVault();
    await user.click(await screen.findByRole("button", { name: "Edit Work" }));
    await user.click(screen.getByRole("checkbox", { name: "First" }));
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    const expanded = { ...data.providers[0], bots: [1, 2] };
    expect(changes).toEqual([
      { op: "save_provider", epoch: 7, provider: expanded, values: {} },
    ]);
    await user.click(await screen.findByRole("button", { name: "Edit Work" }));
    await user.click(screen.getByRole("checkbox", { name: "Second" }));
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(changes[1]).toEqual({
      op: "save_provider",
      epoch: 7,
      provider: { ...data.providers[0], bots: [] },
      values: {},
    });
  });

  it("adds a provider for every bot, later ones included", async () => {
    const { user, changes } = openVault({ ...data, available: [dashlane] });
    await user.click(
      await screen.findByRole("button", { name: "Add provider" }),
    );
    await user.type(screen.getByLabelText("Name"), team.name);
    await user.type(
      screen.getByLabelText("Service device keys"),
      "dls_fake_example",
    );
    const all = screen.getByRole("checkbox", { name: "All" });
    expect(all).not.toBeChecked();
    expect(all).toHaveAccessibleDescription("Includes future bots");
    await user.click(all);
    expect(screen.getByRole("checkbox", { name: "First" })).toBeChecked();
    expect(screen.getByRole("checkbox", { name: "Second" })).toBeChecked();
    const dialog = within(screen.getByRole("dialog"));
    await user.click(dialog.getByRole("button", { name: "Add provider" }));
    expect(changes).toEqual([
      {
        op: "save_provider",
        epoch: 7,
        provider: { ...team, id: "", bots: null },
        values: { token: "dls_fake_example" },
      },
    ]);
  });

  it("keeps All when a provider is renamed and names the others when one bot is cleared", async () => {
    const everyone = { ...data.providers[0], bots: null };
    const { user, changes } = openVault({
      ...data,
      providers: data.providers.map((entry) => ({ ...entry, bots: null })),
    });
    const open = async () => {
      await user.click(
        await screen.findByRole("button", { name: "Edit Work" }),
      );
      expect(screen.getByRole("checkbox", { name: "All" })).toBeChecked();
      expect(screen.getByRole("checkbox", { name: "First" })).toBeChecked();
      expect(screen.getByRole("checkbox", { name: "Second" })).toBeChecked();
    };
    await open();
    await user.type(screen.getByLabelText("Name"), " team");
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(changes[0]).toEqual({
      op: "save_provider",
      epoch: 7,
      provider: { ...everyone, name: "Work team" },
      values: {},
    });
    await open();
    await user.click(screen.getByRole("checkbox", { name: "First" }));
    expect(screen.getByRole("checkbox", { name: "All" })).not.toBeChecked();
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(changes[1]).toMatchObject({ provider: { bots: [2] } });
  });

  it("saves a list, not All, for bots checked one by one", async () => {
    const { user, changes } = openVault();
    await user.click(await screen.findByRole("button", { name: "Edit Work" }));
    await user.click(screen.getByRole("checkbox", { name: "First" }));
    expect(screen.getByRole("checkbox", { name: "Second" })).toBeChecked();
    expect(screen.getByRole("checkbox", { name: "All" })).not.toBeChecked();
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(changes[0]).toMatchObject({ provider: { bots: [1, 2] } });
  });

  it("limits a linked item to a provider's list and offers All only under All", async () => {
    const other = { kind: "bw", node: null, fields: [] };
    const { user, changes } = openVault({
      ...data,
      items: data.items.map((item) => ({ ...item, bots: null })),
      providers: [
        { ...other, id: "some", name: "Some", bots: [2] },
        { ...other, id: "every", name: "Every", bots: null },
      ],
    });
    await user.click(
      await screen.findByRole("button", { name: "Edit Account" }),
    );
    const all = () => screen.getByRole("checkbox", { name: "All" });
    const source = screen.getByLabelText("Source");
    const hint = "Bots need provider access first.";
    expect(all()).toBeChecked();
    await pickOption(user, source, "Some · Bitwarden · Engine");
    expect(all()).not.toBeChecked();
    expect(all()).toBeDisabled();
    expect(screen.getByRole("checkbox", { name: "First" })).toBeDisabled();
    expect(screen.getByRole("checkbox", { name: "Second" })).toBeEnabled();
    expect(screen.getByText(hint)).toBeVisible();
    await pickOption(user, source, "Every · Bitwarden · Engine");
    expect(all()).toBeEnabled();
    expect(screen.getByRole("checkbox", { name: "First" })).toBeEnabled();
    expect(screen.queryByText(hint)).toBeNull();
    await user.click(all());
    await user.type(screen.getByLabelText("User reference"), "user");
    await user.type(screen.getByLabelText("Password reference"), "password");
    await pickOption(
      user,
      screen.getByRole("combobox", { name: "Approval" }),
      "Allow automatic use",
    );
    await user.click(
      screen.getByRole("checkbox", { name: "Allow desktop typing" }),
    );
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(changes[0]).toMatchObject({
      item: {
        provider: "every",
        bots: null,
        approval: "auto",
        desktop: true,
      },
    });
  });

  it("never sends All for an item whose provider now has a list", async () => {
    const { user, changes } = openVault({
      ...data,
      items: linkedItems.map((item) => ({ ...item, bots: null })),
      providers: data.providers.map((entry) => ({ ...entry, kind: "bw" })),
    });
    expect(await screen.findByText("1 bot · Automatic")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Edit Account" }));
    expect(screen.getByRole("checkbox", { name: "All" })).not.toBeChecked();
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(changes[0]).toMatchObject({ item: { bots: [2] } });
  });

  it("gives a 1Password link All with its connection", async () => {
    const { user, changes } = openVault({
      ...connected,
      items: linkedItems.map((item) => ({ ...item, bots: null })),
      providers: data.providers.map((entry) => ({ ...entry, bots: null })),
    });
    expect(
      await screen.findByText("All bots · Automatic via 1Password"),
    ).toBeVisible();
    expect(
      screen.getByText("1Password · Engine · All bots", { exact: false }),
    ).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Edit Account" }));
    await user.click(
      screen.getByRole("checkbox", { name: "Allow desktop typing" }),
    );
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(changes[0]).toMatchObject({
      item: { bots: null, approval: "auto", desktop: true },
    });
  });

  it.each(["items", "providers"] as const)(
    "reads All from null but never from missing access in %s",
    async (list) => {
      const answer = (bots?: null) => {
        const [entry] = data[list];
        vi.stubGlobal("fetch", () =>
          Promise.resolve(
            Response.json({ ...data, [list]: [{ ...entry, bots }] }),
          ),
        );
        return vaultOverview("test-device");
      };
      expect((await answer(null))[list][0]?.bots).toBeNull();
      await expect(answer()).rejects.toMatchObject({ status: 502 });
    },
  );

  it("offers only local and Bitwarden sources alongside both live catalogs", async () => {
    const { user } = openVault({
      ...mixed,
      providers: [
        ...mixed.providers,
        {
          id: "bw",
          kind: "bw",
          name: "Other",
          node: null,
          bots: [],
          fields: [],
        },
      ],
      provider_states: { ...mixed.provider_states, bw: "ready" },
    });
    await user.click(await screen.findByRole("button", { name: "Add item" }));
    const editor = within(screen.getByRole("dialog", { name: "Add item" }));
    expect(editor.getByLabelText("Password")).toBeRequired();
    const options = await openOptions(user, editor.getByLabelText("Source"));
    expect(options.map((option) => option.textContent)).toEqual([
      "Built-in Vault",
      "Other · Bitwarden · Engine",
    ]);
  });
});
