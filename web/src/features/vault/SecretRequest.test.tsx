import { create } from "@bufbuild/protobuf";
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

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { Conversation } from "../chat/Conversation";
import type { Engine } from "../connection";
import { SecretRequest } from "./SecretRequest";

vi.mock("../screen/shots", () => ({ useScreenshots: () => [] }));

const chat = { engineKey: "device-key", name: "Scout", session: 10n, bot: 1 };
const field = {
  id: "password",
  label: "Account password",
  target: "login_password",
  kind: "password",
};
const request = {
  id: "one",
  bot: chat.bot,
  session: 10,
  origin: "https://accounts.example.com:8443",
  title: "Sign in",
  fields: [field],
  items: [],
  allow_save: false,
};
const item = {
  id: "work",
  name: "Work account",
  origin: request.origin,
  bots: [chat.bot],
  approval: "ask",
  fields: [{ ...field, label: "Work password" }],
};

function serve(
  pending: unknown,
  status = 200,
  passkeyOrigin: string | null = null,
) {
  const checks: unknown[] = [];
  const verify = vi.fn(() =>
    Promise.resolve(Response.json({ required: false })),
  );
  const posts: unknown[] = [];
  const fetch = vi.fn((path: string, init: RequestInit) => {
    if (path === "/api/vault/passkey" && typeof init.body === "string") {
      if (init.body === '{"op":"status"}')
        return Promise.resolve(Response.json({ origin: passkeyOrigin }));
      checks.push(JSON.parse(init.body));
      return verify();
    }
    if (path !== "/api/vault/requests")
      return Promise.resolve(new Response(null, { status: 404 }));
    if (typeof init.body === "string") {
      posts.push(JSON.parse(init.body));
      return Promise.resolve(Response.json({ ok: status === 200 }, { status }));
    }
    return Promise.resolve(
      Response.json({
        requests: [
          { ...request, session: 11, id: "other-chat" },
          { ...request, bot: 2, id: "other-bot" },
          pending,
        ],
      }),
    );
  });
  vi.stubGlobal("fetch", fetch);
  return { posts, fetch, checks, verify };
}

afterEach(() => {
  vi.unstubAllGlobals();
});

async function review() {
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "Review form" }));
  const panel = within(
    await screen.findByRole("dialog", { name: "Review secure form" }),
  );
  expect(panel.getByText(request.origin)).toBeVisible();
  return {
    user,
    panel,
    submit: panel.getByRole("button", { name: /^(Submit to site|Use once)$/ }),
  };
}

function liveEngine(): Engine {
  return {
    status: "online",
    error: null,
    deviceId: 3n,
    key: chat.engineKey,
    bots: [{ id: chat.bot, name: chat.name, sessionId: chat.session }],
    nodes: [],
    defaultBrowser: false,
    devices: [],
    events: [
      create(EventSchema, {
        cursor: 1n,
        kind: "ai_started",
        botId: 1n,
        sessionId: chat.session,
      }),
    ],
    pair: vi.fn(),
    disconnect: vi.fn(),
    send: vi.fn(() => true),
    decide: vi.fn(),
    cancel: vi.fn(() => Promise.resolve(true)),
    grant: vi.fn(() => Promise.resolve(true)),
    revoke: vi.fn(),
    createBot: vi.fn(),
    refresh: vi.fn(),
  };
}

describe("private secure forms", () => {
  it("polls only while this direct turn is visible and drops its inputs when the turn ends", async () => {
    const { fetch } = serve(request);
    const engine = liveEngine();
    const bot = { id: chat.bot, name: chat.name, sessionId: chat.session };
    const view = render(
      <Conversation engine={engine} bot={bot} visible={false} />,
    );
    const group = {
      id: 10,
      botId: 1,
      members: [1, 2],
      title: "Group",
      folderId: null,
      pinned: false,
      archived: false,
      activity: 0,
    };
    view.rerender(<Conversation engine={engine} bot={bot} room={group} />);
    view.rerender(
      <Conversation engine={{ ...engine, status: "offline" }} bot={bot} />,
    );
    expect(fetch).not.toHaveBeenCalled();
    view.rerender(<Conversation engine={engine} bot={bot} />);
    const { user, panel } = await review();
    await user.type(panel.getByLabelText(field.label), "discard");
    view.rerender(
      <Conversation
        engine={{
          ...engine,
          events: [
            ...engine.events,
            create(EventSchema, {
              cursor: 2n,
              kind: "ai_cancelled",
              botId: 1n,
              sessionId: chat.session,
            }),
          ],
        }}
        bot={bot}
      />,
    );
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(fetch.mock.calls[0]?.[1].signal?.aborted).toBe(true);
    expect(engine.send).not.toHaveBeenCalled();
  });
  it("never offers saving in one-shot mode and posts only to the authenticated route, outside chat", async () => {
    const { fetch, posts, checks } = serve(request);
    const engine = liveEngine();
    const bot = { id: chat.bot, name: chat.name, sessionId: chat.session };
    const drafts = new Map([[chat.session, "unfinished note"]]);
    render(<Conversation engine={engine} bot={bot} drafts={drafts} />);
    const { user, panel, submit } = await review();
    expect(panel.getByText(field.target)).toBeVisible();
    expect(panel.queryByText(/save|vault/i)).toBeNull();
    expect(panel.queryByRole("checkbox")).toBeNull();
    const input = panel.getByLabelText(field.label);
    expect(input).toHaveAttribute("type", "password");
    expect(input).toHaveAttribute("autocomplete", "off");
    expect(input).not.toHaveAttribute("name");
    await user.type(input, "not-a-real-password");
    expect(input).not.toHaveAttribute("value");
    await user.keyboard("{Enter}");
    expect(posts).toEqual([]);
    expect(checks).toEqual([]);
    expect(submit).toHaveAccessibleDescription(`To: ${request.origin}`);
    await user.click(submit);
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(posts).toEqual([
      {
        id: request.id,
        action: "submit",
        values: { password: "not-a-real-password" },
      },
    ]);
    expect(input).toHaveValue("");
    expect(checks).toEqual([
      { op: "approve", id: request.id, origin: request.origin },
    ]);
    for (const [path, init] of fetch.mock.calls) {
      expect(["/api/vault/passkey", "/api/vault/requests"]).toContain(path);
      expect(new Headers(init.headers).get("Authorization")).toBe(
        `Bearer ${chat.engineKey}`,
      );
      expect(init).toMatchObject({
        cache: "no-store",
        redirect: "error",
        referrerPolicy: "strict-origin",
      });
    }
    expect(engine.send).not.toHaveBeenCalled();
    expect(screen.getByRole("textbox", { name: "Message" })).toHaveValue(
      "unfinished note",
    );
    expect(drafts.get(chat.session)).toBe("unfinished note");
    expect(document.body).not.toHaveTextContent("not-a-real-password");
    expect(JSON.stringify([localStorage, sessionStorage])).not.toContain(
      "not-a-real-password",
    );
  });

  it.each([true, false])(
    "sends a save flag only on explicit opt-in (%s)",
    async (optIn) => {
      const { posts, checks } = serve({ ...request, allow_save: true });
      render(<SecretRequest {...chat} />);
      const { user, panel, submit } = await review();
      const save = panel.getByRole("checkbox", { name: "Save to Vault" });
      expect(save).not.toBeChecked();
      if (optIn) await user.click(save);
      await user.click(
        panel.getByRole("button", { name: "Generate password" }),
      );
      const input = panel.getByLabelText<HTMLInputElement>(field.label);
      const password = input.value;
      expect(password).toMatch(/^[a-zA-Z0-9!+]{24}$/);
      await user.click(submit);
      expect(input).toHaveValue("");
      expect(checks).toEqual([
        {
          op: "approve",
          id: request.id,
          origin: request.origin,
          ...(optIn ? { save: true } : {}),
        },
      ]);
      expect(posts).toEqual([
        {
          id: request.id,
          action: "submit",
          values: { password },
          ...(optIn ? { save: true } : {}),
        },
      ]);
    },
  );

  it("drops manual values and consent when switching to a matching Vault item", async () => {
    const { posts, checks } = serve({
      ...request,
      allow_save: true,
      items: [
        item,
        { ...item, id: "unassigned", name: "Not assigned", bots: [] },
        {
          ...item,
          id: "mismatched",
          name: "Different fields",
          fields: [{ ...field, kind: "otp" }],
        },
        {
          ...item,
          id: "other",
          name: "Other site",
          origin: "https://example.com",
        },
      ],
    });
    render(<SecretRequest {...chat} />);
    const { user, panel, submit } = await review();
    const suggested = panel.getByRole("radio", { name: item.name });
    expect(suggested).toHaveAccessibleDescription(/Recommended/);
    expect(suggested).not.toBeChecked();
    expect(panel.queryByText("Not assigned")).toBeNull();
    expect(panel.queryByText("Different fields")).toBeNull();
    await user.type(panel.getByLabelText(field.label), "unused");
    await user.click(panel.getByRole("checkbox"));
    expect(panel.queryByText("Other site")).toBeNull();
    await user.click(panel.getByRole("radio", { name: item.name }));
    expect(panel.queryByRole("checkbox")).toBeNull();
    expect(panel.getByText("Work password")).toBeVisible();
    expect(panel.getByText(field.target)).toBeVisible();
    await user.click(panel.getByRole("radio", { name: "Enter manually" }));
    expect(panel.getByLabelText(field.label)).toHaveValue("");
    expect(panel.getByRole("checkbox")).not.toBeChecked();
    await user.click(suggested);
    expect(submit).toHaveAccessibleName("Use once");
    expect(submit).toHaveAccessibleDescription(
      /Work account for this request only/,
    );
    expect(posts).toEqual([]);
    expect(checks).toEqual([]);
    await user.click(submit);
    expect(posts).toEqual([
      { id: request.id, action: "submit", item_id: item.id, once: true },
    ]);
    expect(checks).toEqual([
      {
        op: "approve",
        id: request.id,
        origin: request.origin,
        item_id: item.id,
        once: true,
      },
    ]);
  });

  it("does not substitute manual entry or a different item for a named item", async () => {
    const { posts, verify } = serve({
      ...request,
      item_id: item.id,
      items: [item, { ...item, id: "other", name: "Unrelated" }],
    });
    render(<SecretRequest {...chat} />);
    const { user, panel } = await review();
    expect(panel.queryByText("Enter manually")).toBeNull();
    expect(panel.getByRole("radio", { name: item.name })).not.toBeChecked();
    expect(panel.getByRole("button", { name: "Use once" })).toBeDisabled();
    expect(panel.queryByText("Unrelated")).toBeNull();
    await user.click(panel.getByRole("button", { name: "Cancel request" }));
    expect(posts).toEqual([{ id: request.id, action: "cancel" }]);
    expect(verify).not.toHaveBeenCalled();
  });

  it("never offers to store a one-time code and clears it when dismissed or expired", async () => {
    const { posts } = serve(
      {
        ...request,
        allow_save: true,
        fields: [{ ...field, kind: "otp", id: "code", label: "Code" }],
      },
      409,
    );
    render(<SecretRequest {...chat} />);
    const { user, panel } = await review();
    expect(panel.queryByRole("checkbox")).toBeNull();
    await user.type(panel.getByLabelText("Code"), "123456");
    await user.keyboard("{Escape}");
    expect(posts).toEqual([]);
    const next = await review();
    expect(next.panel.getByLabelText("Code")).toHaveValue("");
    await next.user.type(next.panel.getByLabelText("Code"), "654321");
    await next.user.click(next.submit);
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(screen.queryByRole("button", { name: "Review form" })).toBeNull();
  });

  it("invalidates an open review when the destination changes or access is revoked", async () => {
    const pending = { ...request, allow_save: true };
    const { posts, checks, fetch } = serve(pending);
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      render(<SecretRequest {...chat} />);
      await act(() => vi.advanceTimersByTimeAsync(0));
      fireEvent.click(screen.getByRole("button", { name: "Review form" }));
      const input = screen.getByLabelText(field.label);
      fireEvent.change(input, { target: { value: "discard" } });
      fireEvent.click(screen.getByRole("checkbox"));
      pending.origin = "https://accounts.example.com";
      await act(() => vi.advanceTimersByTimeAsync(2000));
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(input).toHaveValue("");
      fireEvent.click(screen.getByRole("button", { name: "Review form" }));
      const next = screen.getByLabelText(field.label);
      expect(next).toHaveValue("");
      expect(screen.getByRole("checkbox")).not.toBeChecked();
      fireEvent.change(next, { target: { value: "discard" } });
      fetch.mockResolvedValueOnce(new Response(null, { status: 401 }));
      await act(() => vi.advanceTimersByTimeAsync(2000));
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(screen.queryByRole("button", { name: "Review form" })).toBeNull();
      expect(next).toHaveValue("");
      expect(checks).toEqual([]);
      expect(posts).toEqual([]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("requires the enrolled address before approval without blocking cancellation", async () => {
    const { checks, posts } = serve(request, 200, "https://paired.example.com");
    render(<SecretRequest {...chat} />);
    const { user, panel, submit } = await review();
    expect(await panel.findByText("Passkey required.")).toBeVisible();
    expect(panel.getByText("https://paired.example.com")).toBeVisible();
    await user.type(panel.getByLabelText(field.label), "discard");
    expect(submit).toBeDisabled();
    await user.click(panel.getByRole("button", { name: "Cancel request" }));
    expect(checks).toEqual([]);
    expect(posts).toEqual([{ id: request.id, action: "cancel" }]);
  });

  it.each([true, false])(
    "asks for device verification only on consent and rechecks an open form after verification (locked: %s)",
    async (locked) => {
      const { fetch, verify, posts } = serve(
        request,
        200,
        window.location.origin,
      );
      // Simulate an authenticator without the newer JSON WebAuthn helpers.
      class Assertion {
        authenticatorData = new ArrayBuffer(1);
        clientDataJSON = new ArrayBuffer(1);
        signature = new ArrayBuffer(1);
        userHandle = null;
      }
      class Credential {
        id = "AQ";
        rawId = new Uint8Array([1]).buffer;
        type = "public-key";
        response = new Assertion();
      }
      const get = vi.fn<
        (options: CredentialRequestOptions) => Promise<Credential>
      >(() => {
        if (locked)
          fetch.mockResolvedValueOnce(Response.json({ requests: [] }));
        return Promise.resolve(new Credential());
      });
      vi.stubGlobal("isSecureContext", true);
      vi.stubGlobal("PublicKeyCredential", Credential);
      vi.stubGlobal("AuthenticatorAssertionResponse", Assertion);
      vi.stubGlobal("navigator", {
        userAgent: navigator.userAgent,
        credentials: { get },
      });
      verify.mockResolvedValueOnce(
        Response.json({
          token: "approval",
          options: {
            publicKey: {
              challenge: "Ag",
              timeout: 60000,
              rpId: window.location.hostname,
              allowCredentials: [{ id: "AQ" }],
            },
          },
        }),
      );
      render(<SecretRequest {...chat} />);
      const { user, panel, submit } = await review();
      expect(await panel.findByText("Passkey required.")).toBeVisible();
      await user.type(panel.getByLabelText(field.label), "manual");
      expect(get).not.toHaveBeenCalled();
      expect(posts).toEqual([]);
      await user.click(submit);
      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      expect(get.mock.calls[0]?.[0].publicKey).toMatchObject({
        rpId: window.location.hostname,
        userVerification: "required",
        challenge: new Uint8Array([2]),
        allowCredentials: [{ type: "public-key", id: new Uint8Array([1]) }],
      });
      if (locked) {
        expect(posts).toEqual([]);
      } else {
        expect(posts).toMatchObject([
          {
            id: request.id,
            action: "submit",
            values: { password: "manual" },
            passkey: { token: "approval" },
          },
        ]);
      }
    },
  );

  it("never echoes verification errors or submits after leaving the chat mid-verification", async () => {
    const { posts, verify } = serve({ ...request, allow_save: true });
    const pending = Promise.resolve(Response.json({ required: false }));
    verify
      .mockRejectedValueOnce(new Error("sensitive error"))
      .mockReturnValueOnce(pending);
    const view = render(<SecretRequest {...chat} />);
    const { user, panel, submit } = await review();
    const input = panel.getByLabelText(field.label);
    await user.type(input, "discard");
    await user.click(
      panel.getByRole("button", { name: `Show ${field.label}` }),
    );
    await user.click(panel.getByRole("checkbox"));
    await user.click(submit);
    expect(await panel.findByRole("alert")).not.toHaveTextContent(
      "sensitive error",
    );
    expect(input).toHaveValue("");
    expect(panel.getByLabelText(field.label)).toHaveAttribute(
      "type",
      "password",
    );
    expect(panel.getByLabelText(field.label)).toHaveValue("");
    expect(panel.getByRole("checkbox")).not.toBeChecked();
    expect(submit).toBeDisabled();
    await user.type(panel.getByLabelText(field.label), "second attempt");
    fireEvent.click(submit);
    expect(verify).toHaveBeenCalledTimes(2);
    view.unmount();
    await pending;
    expect(posts).toEqual([]);
  });
});
