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
  templates: [],
  activity: [],
  available: [],
};

function openVault(initial = data) {
  let current = initial;
  openSecurely(SECURE_ORIGINS[0]);
  const changes: Change[] = [];
  const checks: unknown[] = [];
  const verify = vi.fn(() =>
    Promise.resolve(Response.json({ required: false })),
  );
  vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
    if (path === "/api/vault/passkey" && typeof init.body === "string") {
      if (init.body === '{"op":"status"}')
        return Promise.resolve(
          Response.json({
            origin: null,
            epoch: current.epoch,
            locked: current.locked,
          }),
        );
      checks.push(JSON.parse(init.body));
      return verify();
    }
    if (path !== "/api/vault")
      return Promise.resolve(new Response(null, { status: 404 }));
    if (typeof init.body === "string") {
      const change = JSON.parse(init.body) as Change;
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
    checks,
    verify,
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

  it("locks from an open editor without a challenge, discards drafts and binds unlock to the new epoch", async () => {
    const { user, checks, changes } = openVault();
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
    expect(checks).toEqual([]);
    expect(changes).toEqual([{ op: "lock" }]);
    await user.click(screen.getByRole("button", { name: "Confirm unlock" }));
    expect(await screen.findByText("Unlocked · Key version 2")).toBeVisible();
    expect(checks).toEqual([
      { op: "approve_control", action: "unlock", epoch: 8 },
    ]);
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

  it("never unlocks after a failed passkey check", async () => {
    const { user, changes, verify } = openVault({ ...data, locked: true });
    verify.mockResolvedValueOnce(new Response(null, { status: 403 }));
    await user.click(await screen.findByRole("button", { name: "Unlock" }));
    await user.click(screen.getByRole("button", { name: "Confirm unlock" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("passkey");
    expect(changes).toEqual([]);
    expect(screen.queryByRole("button", { name: "Edit Account" })).toBeNull();
  });

  it("warns before rotation and displays the new key version only after approval", async () => {
    const { user, checks, changes } = openVault();
    await user.click(await screen.findByRole("button", { name: "Rotate key" }));
    expect(screen.getByText(/does not change website passwords/)).toBeVisible();
    expect(changes).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Confirm rotation" }));
    expect(await screen.findByText("Unlocked · Key version 3")).toBeVisible();
    expect(checks).toEqual([
      { op: "approve_control", action: "rotate_key", epoch: 7 },
    ]);
    expect(changes).toEqual([{ op: "rotate_key", epoch: 7 }]);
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

  it("proves an automatic grant for the exact metadata without sending private fields to verification", async () => {
    const { user, changes, checks, verify } = openVault();
    class Assertion {
      authenticatorData = Uint8Array.of(1).buffer;
      clientDataJSON = Uint8Array.of(2).buffer;
      signature = Uint8Array.of(3).buffer;
      userHandle = null;
    }
    class Credential {
      type = "public-key";
      id = "BA";
      rawId = Uint8Array.of(4).buffer;
      response = new Assertion();
    }
    vi.stubGlobal("AuthenticatorAssertionResponse", Assertion);
    vi.stubGlobal("PublicKeyCredential", Credential);
    const get = vi.fn<
      (options: CredentialRequestOptions) => Promise<Credential>
    >(() => Promise.resolve(new Credential()));
    vi.stubGlobal("navigator", { credentials: { get } });
    verify.mockResolvedValueOnce(
      Response.json({
        token: "approval-token",
        options: {
          publicKey: {
            rpId: "engine.example.com",
            challenge: "AQ",
            timeout: 60000,
            allowCredentials: [{ id: "BA" }],
          },
        },
      }),
    );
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
          passkey: {
            token: "approval-token",
            credential: {
              id: "BA",
              rawId: "BA",
              type: "public-key",
              response: {
                authenticatorData: "AQ",
                clientDataJSON: "Ag",
                signature: "Aw",
                userHandle: null,
              },
            },
          },
        },
      ]);
    });
    expect(checks).toEqual([{ op: "approve_grant", epoch: 7, item }]);
    expect(get.mock.calls[0]?.[0].publicKey?.userVerification).toBe("required");
  });

  it("drops edited values after failed grant approval instead of retrying them or silently retaining the old password", async () => {
    const { user, changes, verify } = openVault();
    verify.mockResolvedValueOnce(new Response(null, { status: 403 }));
    await user.click(
      await screen.findByRole("button", { name: "Edit Account" }),
    );
    const input = screen.getByLabelText("Password");
    await user.type(input, "discard");
    await user.click(
      screen.getByRole("checkbox", { name: "Replace Password in Vault only" }),
    );
    await user.click(
      screen.getByRole("checkbox", { name: /Allow automatic submission/ }),
    );
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(/passkey/);
    expect(input).toHaveValue("");
    expect(screen.getByLabelText("Password")).toHaveValue("");
    expect(screen.getByLabelText("Password")).toBeRequired();
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(verify).toHaveBeenCalledTimes(1);
    expect(changes).toEqual([]);
  });

  it("requires an approval check before expanding provider access, not when revoking it", async () => {
    const { user, checks, changes } = openVault();
    await user.click(await screen.findByRole("button", { name: "Edit Work" }));
    await user.click(screen.getByRole("checkbox", { name: "First" }));
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    const expanded = { ...data.providers[0], bots: [2, 1] };
    expect(changes).toEqual([
      { op: "save_provider", epoch: 7, provider: expanded, values: {} },
    ]);
    expect(checks).toEqual([
      { op: "approve_grant", epoch: 7, provider: expanded },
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
    expect(checks).toHaveLength(1);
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
