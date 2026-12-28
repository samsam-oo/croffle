import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { openOverHttp, openSecurely, SECURE_ORIGINS } from "../../test/origin";
import { pickOption } from "../../test/select";
import { vaultRequest, type Change, type VaultOverview } from "./api";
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

const vault = "a".repeat(26);
const itemId = "b".repeat(26);
const provider = { op: "browse_provider", id: "external", epoch: 7 };

function openVault(initial = data) {
  let current = initial;
  openSecurely(SECURE_ORIGINS[0]);
  const changes: Change[] = [];
  const browse = vi.fn<
    (body: unknown, signal?: AbortSignal | null) => Promise<Response>
  >(() => Promise.resolve(Response.json({ entries: [] })));
  vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
    if (path !== "/api/vault")
      return Promise.resolve(new Response(null, { status: 404 }));
    if (typeof init.body === "string") {
      const change = JSON.parse(init.body) as
        Change | { op: "browse_provider" };
      if (change.op === "browse_provider") return browse(change, init.signal);
      changes.push(change);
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
  render(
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
    setOverview: (next: VaultOverview) => {
      current = next;
    },
  };
}

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("Vault", () => {
  it("does not send a key or values over insecure HTTP", async () => {
    openOverHttp();
    const fetch = vi.fn();
    vi.stubGlobal("fetch", fetch);
    await expect(
      vaultRequest("test-device", "/api/vault", { op: "save_item" }),
    ).rejects.toMatchObject({ status: 403 });
    expect(fetch).not.toHaveBeenCalled();
  });

  it("does not expose a server response or parser error in a thrown error", async () => {
    openSecurely(SECURE_ORIGINS[0]);
    vi.stubGlobal("fetch", () =>
      Promise.resolve(new Response("private diagnostic")),
    );
    await expect(
      vaultRequest("test-device", "/api/vault"),
    ).rejects.toMatchObject({ message: "Vault request failed", status: 502 });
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
    await user.click(
      within(screen.getByRole("dialog")).getByRole("button", {
        name: "Lock now",
      }),
    );
    expect(await screen.findByText("Locked · Key version 2")).toBeVisible();
    expect(password).toHaveValue("");
    expect(screen.queryByRole("button", { name: "Add item" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Edit Account" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Unlock" }));
    expect(changes).toEqual([{ op: "lock" }]);
    await user.click(screen.getByRole("button", { name: "Confirm unlock" }));
    expect(await screen.findByText("Unlocked · Key version 2")).toBeVisible();
    expect(changes[1]).toEqual({ op: "unlock", epoch: 8 });
  });

  it("drops drafts after another device locks and unlocks between checks", async () => {
    const { user, setOverview } = openVault();
    await screen.findByRole("button", { name: "Edit Account" });
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    fireEvent.click(screen.getByRole("button", { name: "Edit Account" }));
    const password = screen.getByLabelText("Password");
    fireEvent.change(password, { target: { value: "discard" } });
    setOverview({ ...data, epoch: data.epoch + 2 });
    await act(() => vi.advanceTimersByTimeAsync(3100));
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
    expect(await screen.findByText("Locked · Key version 2")).toBeVisible();
  });

  it("warns before rotation and displays the new key version only after confirmation", async () => {
    const { user, changes } = openVault();
    await user.click(await screen.findByRole("button", { name: "Rotate key" }));
    expect(screen.getByText(/does not change website passwords/)).toBeVisible();
    expect(changes).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Confirm rotation" }));
    expect(await screen.findByText("Unlocked · Key version 3")).toBeVisible();
    expect(changes).toEqual([{ op: "rotate_key", epoch: 7 }]);
  });

  it("tests a saved 1Password connection on demand without fetching inventory", async () => {
    const { user, browse, changes } = openVault(connected);
    const test = await screen.findByRole("button", { name: "Test connection" });
    expect(browse).not.toHaveBeenCalled();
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

  it("searches a selected vault locally and saves only explicitly chosen field references after review", async () => {
    const { user, browse, changes } = openVault(connected);
    const base = `op://${vault}/${itemId}/`;
    const username = { id: "username", label: "Username", kind: "text" };
    const password = { id: "password", label: "Password", kind: "password" };
    browse
      .mockResolvedValueOnce(
        Response.json({ entries: [{ id: vault, label: "Engineering" }] }),
      )
      .mockResolvedValueOnce(
        Response.json({
          entries: [
            { id: itemId, label: "Cloud console" },
            { id: "c".repeat(26), label: "Staging" },
          ],
        }),
      )
      .mockResolvedValueOnce(
        Response.json({
          entries: [
            { ...username, reference: `${base}username` },
            { ...password, reference: `${base}password` },
            {
              id: "otp",
              label: "OTP",
              kind: "otp",
              reference: `${base}otp?attribute=otp`,
            },
          ],
        }),
      );
    await user.click(
      await screen.findByRole("button", { name: "Browse 1Password" }),
    );
    const picker = within(
      await screen.findByRole("dialog", { name: "Browse 1Password" }),
    );
    await user.click(
      await picker.findByRole("button", { name: "Engineering" }),
    );
    expect(
      await picker.findByRole("button", { name: "Staging" }),
    ).toBeVisible();
    await user.type(picker.getByLabelText("Search 1Password items"), "CLOUD");
    expect(picker.queryByRole("button", { name: "Staging" })).toBeNull();
    await user.click(picker.getByRole("button", { name: "Cloud console" }));
    await user.click(await picker.findByRole("checkbox", { name: "Username" }));
    await user.click(picker.getByRole("checkbox", { name: "Password" }));
    expect(picker.getByRole("checkbox", { name: "OTP" })).not.toBeChecked();
    await user.click(
      picker.getByRole("button", { name: "Use selected fields" }),
    );
    const editor = within(
      await screen.findByRole("dialog", { name: "Add item" }),
    );
    expect(editor.getByLabelText("Name")).toHaveValue("");
    expect(editor.getByLabelText("Username reference")).toHaveValue(
      `${base}username`,
    );
    expect(editor.getByLabelText("Password reference")).toHaveValue(
      `${base}password`,
    );
    expect(editor.queryByLabelText("OTP reference")).toBeNull();
    expect(browse.mock.calls.map(([body]) => body)).toEqual([
      { ...provider, browse: { action: "vaults" } },
      { ...provider, browse: { action: "items", vault } },
      { ...provider, browse: { action: "fields", vault, item: itemId } },
    ]);
    expect(changes).toEqual([]);
    await user.type(editor.getByLabelText("Name"), "My account");
    await user.click(editor.getByRole("button", { name: "Add item" }));
    expect(changes).toEqual([
      {
        op: "save_item",
        epoch: 7,
        item: {
          id: "",
          name: "My account",
          provider: "external",
          fields: [username, password],
          origin: "",
          bots: [],
          approval: "ask",
          expires_at: null,
        },
        values: { username: `${base}username`, password: `${base}password` },
      },
    ]);
  });

  it("closes the editor and refreshes provider access when browsing is denied", async () => {
    const { user, browse, changes, setOverview } = openVault(connected);
    browse.mockResolvedValueOnce(
      new Response("private diagnostic", { status: 403 }),
    );
    await user.click(
      await screen.findByRole("button", { name: "Edit Account" }),
    );
    const editor = within(screen.getByRole("dialog"));
    await pickOption(
      user,
      editor.getByLabelText("Source"),
      "Work · 1Password · Engine",
    );
    setOverview(data);
    await user.click(editor.getByRole("button", { name: "Browse 1Password" }));
    expect(await screen.findByText(/Node offline/)).toBeVisible();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.queryByText(/private diagnostic/)).toBeNull();
    expect(changes).toEqual([]);
  });

  it("hides reader failures and keeps manual references available", async () => {
    const { user, browse, changes } = openVault(connected);
    browse.mockResolvedValueOnce(
      new Response("private diagnostic", { status: 503 }),
    );
    await user.click(
      await screen.findByRole("button", { name: "Edit Account" }),
    );
    const editor = within(screen.getByRole("dialog"));
    await pickOption(
      user,
      editor.getByLabelText("Source"),
      "Work · 1Password · Engine",
    );
    expect(browse).not.toHaveBeenCalled();
    await user.click(editor.getByRole("button", { name: "Browse 1Password" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      /Could not browse 1Password/,
    );
    expect(screen.queryByText(/private diagnostic/)).toBeNull();
    await user.click(screen.getByRole("button", { name: "Cancel browsing" }));
    expect(await screen.findByLabelText("Password reference")).toBeRequired();
    expect(changes).toEqual([]);
  });

  it("aborts pending inventory on lock and ignores even a late successful response", async () => {
    const { user, browse, changes } = openVault(connected);
    let finish: (response: Response) => void;
    const pending = new Promise<Response>((resolve) => {
      finish = resolve;
    });
    browse.mockReturnValueOnce(pending);
    await user.click(
      await screen.findByRole("button", { name: "Browse 1Password" }),
    );
    const picker = within(
      await screen.findByRole("dialog", { name: "Browse 1Password" }),
    );
    await user.click(picker.getByRole("button", { name: "Lock now" }));
    expect(await screen.findByText("Locked · Key version 2")).toBeVisible();
    expect(browse.mock.calls[0]?.[1]?.aborted).toBe(true);
    await act(async () => {
      finish(Response.json({ entries: [{ id: vault, label: "Late vault" }] }));
      await pending;
    });
    expect(screen.queryByText("Late vault")).toBeNull();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(changes).toEqual([{ op: "lock" }]);
  });

  it("discards stale inventory and refreshes the lock when another device changes the epoch", async () => {
    const { user, browse, setOverview, changes } = openVault(connected);
    browse.mockResolvedValueOnce(
      Response.json({ entries: [{ id: vault, label: "Engineering" }] }),
    );
    browse.mockResolvedValueOnce(new Response(null, { status: 409 }));
    await user.click(
      await screen.findByRole("button", { name: "Browse 1Password" }),
    );
    setOverview({ ...connected, locked: true, epoch: 8 });
    await user.click(
      await screen.findByRole("button", { name: "Engineering" }),
    );
    expect(await screen.findByText("Locked · Key version 2")).toBeVisible();
    expect(screen.queryByText("Engineering")).toBeNull();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(changes).toEqual([]);
  });

  it("offers only manual references for other providers", async () => {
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
    await pickOption(
      user,
      screen.getByLabelText("Source"),
      "Work · Bitwarden · Engine",
    );
    expect(screen.getByLabelText("Password reference")).toBeRequired();
    expect(
      screen.queryByRole("button", { name: "Browse 1Password" }),
    ).toBeNull();
    expect(browse).not.toHaveBeenCalled();
  });

  it("explains offline readers and prevents in-place credential replacement for linked items", async () => {
    const { user } = openVault({
      ...data,
      providers: data.providers.map((provider) => ({
        ...provider,
        fields: [{ id: "token", label: "Token", kind: "concealed" }],
      })),
      items: data.items.map((item) => ({ ...item, provider: "external" })),
    });
    expect(await screen.findByText(/Node offline/)).toBeVisible();
    expect(
      screen.getByRole("button", { name: "Test connection" }),
    ).toBeDisabled();
    expect(
      screen.getByRole("button", { name: "Browse 1Password" }),
    ).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "Edit Work" }));
    expect(
      screen.getByText(/Linked credentials cannot be replaced/),
    ).toBeVisible();
    expect(
      screen.queryByRole("checkbox", { name: "Replace all credentials" }),
    ).toBeNull();
    expect(screen.queryByLabelText("Token")).toBeNull();
  });

  it.each(["One hour", "Until midnight"])(
    "limits %s to the selected bots and resets automatic submission",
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
      await user.click(
        screen.getByRole("checkbox", { name: /Allow automatic/ }),
      );
      await user.click(screen.getByRole("button", { name: preset }));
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

  it("requires fresh confirmation after generating or changing a replacement password", async () => {
    const { user, changes } = openVault();
    await user.click(
      await screen.findByRole("button", { name: "Edit Account" }),
    );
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
      "exact HTTPS origin",
    );
    expect(changes).toEqual([]);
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
    await user.click(
      screen.getByRole("checkbox", { name: /Allow automatic submission/ }),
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

  it("saves only explicitly selected bots when expanding or revoking provider access", async () => {
    const { user, changes } = openVault();
    await user.click(await screen.findByRole("button", { name: "Edit Work" }));
    await user.click(screen.getByRole("checkbox", { name: "First" }));
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    const expanded = { ...data.providers[0], bots: [2, 1] };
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

  it("drops local drafts on switching to external references, without inheriting the old bot grant", async () => {
    const { user, changes } = openVault();
    await user.click(
      await screen.findByRole("button", { name: "Edit Account" }),
    );
    const editor = within(screen.getByRole("dialog", { name: "Edit item" }));
    await user.type(editor.getByLabelText("Password"), "sample");
    await pickOption(
      user,
      editor.getByLabelText("Source"),
      "Work · 1Password · Engine",
    );
    expect(editor.queryByDisplayValue("sample")).toBeNull();
    expect(editor.getByLabelText("Password reference")).toBeRequired();
    expect(editor.getByRole("checkbox", { name: "First" })).toBeDisabled();
    await user.click(editor.getByRole("checkbox", { name: "Second" }));
    await user.type(
      editor.getByLabelText("User reference"),
      "op://test/login/user",
    );
    await user.type(
      editor.getByLabelText("Password reference"),
      "op://test/login/password",
    );
    await user.click(editor.getByRole("button", { name: "Save changes" }));
    await waitFor(() => {
      expect(changes).toEqual([
        {
          op: "save_item",
          epoch: 7,
          item: { ...data.items[0], provider: "external", bots: [2] },
          values: {
            username: "op://test/login/user",
            password: "op://test/login/password",
          },
        },
      ]);
    });
  });
});
