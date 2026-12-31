import { create } from "@bufbuild/protobuf";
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

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { stubExits } from "../../test/exits";
import { openOverHttp, openSecurely, SECURE_ORIGINS } from "../../test/origin";
import { openOptions, pickOption } from "../../test/select";
import { Conversation } from "../chat/Conversation";
import type { Engine } from "../connection";
import { changed } from "../connection/changes";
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
const directField = { ...field, target: "@fill:3", input_type: "password" };
const direct = { ...request, direct: true, fields: [directField] };
const item = {
  id: "work",
  name: "Work account",
  origin: request.origin,
  bots: [chat.bot],
  approval: "ask",
  fields: [{ ...field, label: "Work password" }],
};

const login = {
  ...item,
  id: "op:one",
  provider: "connection",
  name: "Example · editor@example.com",
  fields: [{ ...field, label: "Sign-in password" }],
};

const dashlane = { ...login, id: "dcli:one", provider: "team" };

const browse = { action: "other_logins", id: request.id };
const alternate = { ...login, id: "op:alternate", origin: "" };
const saved = { ...item, origin: "https://example.com" };
const otherSites = "Choose from other sites";
const trustSite = "Trust this site for this login";
const useNow = `Use this login now at ${request.origin}`;
const covers = /next sign-in steps/;

function serve(
  pending: unknown,
  status = 200,
  lookup?: () => Promise<Response>,
) {
  const posts: unknown[] = [];
  const fetch = vi.fn((path: string, init: RequestInit) => {
    if (path !== "/api/vault/requests")
      return Promise.resolve(new Response(null, { status: 404 }));
    if (typeof init.body === "string") {
      const body: unknown = JSON.parse(init.body);
      posts.push(body);
      if (
        lookup &&
        typeof body === "object" &&
        body &&
        "action" in body &&
        body.action === "other_logins"
      )
        return lookup();
      return Promise.resolve(Response.json({ ok: status === 200 }, { status }));
    }
    return Promise.resolve(
      Response.json({
        requests: [
          { ...request, session: 11, id: "other-chat" },
          { ...request, bot: 2, id: "other-bot" },
          ...(pending === null ? [] : [pending]),
        ],
      }),
    );
  });
  vi.stubGlobal("fetch", fetch);
  return { posts, fetch };
}

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

function deferred<T>() {
  let resolve: (value: T) => void = () => undefined;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return {
    promise,
    resolve: (value: T) => {
      resolve(value);
    },
  };
}

async function nextChange() {
  await act(async () => {
    changed(chat.engineKey, [RpcMethod.VAULT_REQUESTS_GET]);
    await vi.advanceTimersByTimeAsync(0);
  });
}

async function review(action: string | RegExp = /^Submit (to site|once)$/) {
  const dialog = await screen.findByRole("dialog", { name: request.title });
  const panel = within(dialog);
  expect(panel.getAllByText(chat.name)[0]).toBeVisible();
  expect(panel.getByText(request.origin)).toBeVisible();
  return {
    user: userEvent.setup(),
    panel,
    submit: panel.getByRole("button", { name: action }),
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
  it("watches only while this direct turn is visible and drops its inputs when the turn ends", async () => {
    const { fetch } = serve(request);
    const engine = liveEngine();
    const bot = { id: chat.bot, name: chat.name, sessionId: chat.session };
    const view = render(
      <Conversation engine={engine} bot={bot} visible={false} />,
    );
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

  it.each([
    ["a member of a group", [1, 2]],
    ["a guest of a group", [1, 3]],
    ["a guest of a direct chat", []],
  ])("shows the form of %s in an automatic turn", async (_, members) => {
    serve(null);
    const engine = liveEngine();
    const bot = { id: chat.bot, name: chat.name, sessionId: chat.session };
    const room = {
      id: 10,
      botId: 1,
      members,
      title: "Group",
      folderId: null,
      pinned: false,
      archived: false,
      activity: 0,
    };
    const logged = (cursor: bigint, kind: string, botId: bigint, text = "") =>
      create(EventSchema, {
        cursor,
        kind,
        botId,
        sessionId: chat.session,
        text,
      });
    render(
      <Conversation
        engine={{
          ...engine,
          bots: [...engine.bots, { id: 2, name: "Bea", sessionId: 12n }],
          events: [
            logged(1n, "check_back", 1n, "Sign in again"),
            logged(2n, "ai_started", 1n, "1"),
            logged(3n, "ai_started", 2n, "1"),
          ],
        }}
        bot={bot}
        room={room}
      />,
    );
    // The served list has a request of bot 2 in this chat.
    const dialog = await screen.findByRole("dialog", { name: request.title });
    expect(within(dialog).getAllByText("Bea")[0]).toBeVisible();
  });

  it("opens a new request once, not on pushes, changed choices or recovery after dismissal", async () => {
    const pending = { ...request, items: [item], allow_save: true };
    const { fetch, posts } = serve(pending);
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    render(<SecretRequest {...chat} />);
    await act(() => vi.advanceTimersByTimeAsync(0));
    const input = screen.getByLabelText(field.label);
    fireEvent.change(input, { target: { value: "discard" } });
    fireEvent.click(screen.getByRole("checkbox"));
    await nextChange();
    expect(input).toHaveValue("discard");
    fireEvent.keyDown(input, { key: "Escape" });
    expect(input).toHaveValue("");
    expect(screen.queryByRole("dialog")).toBeNull();
    await nextChange();
    expect(screen.queryByRole("dialog")).toBeNull();
    pending.items = [];
    await nextChange();
    expect(screen.queryByRole("dialog")).toBeNull();
    fetch.mockRejectedValueOnce(new Error("offline"));
    await nextChange();
    await nextChange();
    expect(screen.queryByRole("dialog")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Open form" }));
    expect(screen.queryByRole("combobox")).toBeNull();
    expect(screen.getByLabelText(field.label)).toHaveValue("");
    expect(screen.getByRole("checkbox")).not.toBeChecked();
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    pending.id = "next";
    await nextChange();
    expect(screen.getByRole("dialog", { name: request.title })).toBeVisible();
    expect(posts).toEqual([]);
  });

  it("never offers saving in one-shot mode and posts only to the authenticated route, outside chat", async () => {
    openOverHttp();
    const { fetch, posts } = serve(request);
    const engine = liveEngine();
    const bot = { id: chat.bot, name: chat.name, sessionId: chat.session };
    const drafts = new Map([[chat.session, "unfinished note"]]);
    render(<Conversation engine={engine} bot={bot} drafts={drafts} />);
    const { user, panel, submit } = await review();
    expect(submit).toHaveAccessibleDescription(request.origin);
    expect(panel.getByRole("note")).toHaveTextContent(/\bHTTP\b/u);
    expect(panel.getByText(field.target)).not.toBeVisible();
    await user.click(panel.getByText("Field details"));
    expect(panel.getByText(field.target)).toBeVisible();
    expect(panel.queryByText(/save|vault/i)).toBeNull();
    expect(panel.queryByRole("checkbox")).toBeNull();
    const input = panel.getByLabelText(field.label);
    expect(input).toHaveAttribute("type", "password");
    expect(input).toHaveAttribute("autocomplete", "off");
    expect(input).not.toHaveAttribute("name");
    await user.type(input, "not-a-real-password");
    expect(input).not.toHaveAttribute("value");
    expect(posts).toEqual([]);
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
    for (const [path, init] of fetch.mock.calls) {
      expect(path).toBe("/api/vault/requests");
      expect(new Headers(init.headers).get("Authorization")).toBe(
        `Bearer ${chat.engineKey}`,
      );
      expect(init).toMatchObject({
        mode: "same-origin",
        credentials: "same-origin",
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

  it("stays open with its input on a press outside", async () => {
    const { posts } = serve(request);
    render(<SecretRequest {...chat} />);
    const { user, panel } = await review();
    const input = panel.getByLabelText(field.label);
    await user.type(input, "not-a-real-password");
    const layer = document.querySelector('[data-slot="dialog-overlay"]');
    if (layer === null) throw new Error("no layer");
    // Its own style, which jsdom lacks, takes the press back from the body.
    await userEvent
      .setup({ pointerEventsCheck: PointerEventsCheckLevel.Never })
      .click(layer);
    expect(input).toBeVisible();
    expect(input).toHaveValue("not-a-real-password");
    expect(posts).toEqual([]);
  });

  it.each(["submitted", "dismissed"])(
    "leaves no value in the page once %s, without an exit",
    async (how) => {
      openOverHttp();
      stubExits();
      serve(request);
      render(<SecretRequest {...chat} />);
      const { user, panel, submit } = await review();
      const input = panel.getByLabelText(field.label);
      await user.type(input, "not-a-real-password");
      const layer = document.querySelector('[data-slot="dialog-overlay"]');
      // What is there in the commit that closes it, not a moment later.
      const closing: boolean[] = [];
      const observer = new MutationObserver(() => {
        if (!document.contains(layer)) return;
        closing.push(layer?.getAttribute("data-state") === "closed");
      });
      observer.observe(document.body, { attributes: true, subtree: true });

      if (how === "submitted") await user.click(submit);
      else await user.keyboard("{Escape}");

      await waitFor(() => {
        expect(input).not.toBeInTheDocument();
      });
      observer.disconnect();
      expect(closing).not.toContain(true);
      expect(input).toHaveValue("");
      expect(document.querySelector('[data-slot="dialog-overlay"]')).toBeNull();
    },
  );

  it("warns before filling a password into a visible text area, even if the site calls it password", async () => {
    const { posts } = serve({
      ...direct,
      allow_save: true,
      fields: [
        {
          id: "email",
          label: "Email",
          kind: "email",
          target: "@fill:1",
          input_type: "email",
        },
        {
          ...directField,
          input_type: "textarea",
          input_name: "password",
        },
      ],
    });
    render(<SecretRequest {...chat} />);
    const { user, panel, submit: fill } = await review("Fill once");
    expect(panel.getByText("#1 · email")).toBeVisible();
    expect(panel.getByText(/Unmasked/)).toBeVisible();
    expect(panel.getByText("#3 · textarea")).toBeVisible();
    expect(panel.getByText("password")).toBeVisible();
    expect(panel.getByText(/password will be visible/)).toBeVisible();
    expect(fill).toHaveAccessibleDescription(
      /accounts\.example\.com:8443.*#3 · textarea.*password will be visible/,
    );
    const input = panel.getByLabelText(field.label);
    expect(input).toHaveAttribute("type", "password");
    await user.click(panel.getByRole("checkbox", { name: "Save to Vault" }));
    await user.type(panel.getByLabelText("Email"), "test@example.com");
    await user.type(input, "example");
    expect(posts).toEqual([]);
    await user.click(fill);
    expect(posts).toEqual([
      {
        id: request.id,
        action: "submit",
        direct: true,
        values: { email: "test@example.com", password: "example" },
        save: true,
      },
    ]);
    expect(input).toHaveValue("");
  });

  it.each([item, login, dashlane])(
    "approves one direct fill from $id into an unnamed password input",
    async (account) => {
      const named = account.id === item.id;
      const { posts } = serve({
        ...direct,
        items: [account],
        ...(named ? { item_id: item.id } : {}),
      });
      render(<SecretRequest {...chat} />);
      const { user, panel, submit: fill } = await review("Fill once");
      expect(panel.getByText("#3 · password")).toBeVisible();
      expect(
        panel.queryByText(/unmasked|password will be visible/i),
      ).toBeNull();
      if (named) {
        expect(fill).toBeDisabled();
        await pickOption(
          user,
          panel.getByRole("combobox"),
          `${item.name} (Recommended)`,
        );
      }
      expect(
        panel.getByText(named ? "Work password" : "Sign-in password"),
      ).toBeVisible();
      expect(posts).toEqual([]);
      await user.click(fill);
      expect(posts).toEqual([
        {
          id: request.id,
          action: "submit",
          direct: true,
          item_id: account.id,
          once: true,
        },
      ]);
    },
  );

  it("does not carry fill consent across a change of input type", async () => {
    const destination = { ...directField };
    const { posts } = serve({ ...direct, fields: [destination] });
    render(<SecretRequest {...chat} />);
    const { user, panel, submit: fill } = await review("Fill once");
    const input = panel.getByLabelText(field.label);
    await user.type(input, "discard");
    destination.input_type = "text";
    await user.click(fill);
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(input).toHaveValue("");
    expect(posts).toEqual([]);
  });

  it("confirms with the answer that a fill is also submitted", async () => {
    const { posts } = serve({ ...direct, submits: true });
    render(<SecretRequest {...chat} />);
    const { user, panel, submit } = await review("Fill and sign in");
    await user.type(panel.getByLabelText(field.label), "example");
    await user.click(submit);
    expect(posts).toEqual([
      {
        id: request.id,
        action: "submit",
        direct: true,
        submits: true,
        values: { password: "example" },
      },
    ]);
  });

  it("never sends fill consent when dismissing or cancelling", async () => {
    const { posts } = serve(direct);
    render(<SecretRequest {...chat} />);
    const { user } = await review("Fill once");
    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("button", { name: "Review fill" }));
    expect(posts).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Cancel request" }));
    expect(posts).toEqual([{ id: request.id, action: "cancel" }]);
  });

  it.each([true, false])(
    "sends a save flag only on explicit opt-in (%s)",
    async (optIn) => {
      openSecurely(SECURE_ORIGINS[0]);
      const emailField = {
        id: "email",
        label: "Email",
        kind: "email",
        target: "login",
      };
      const { posts } = serve({
        ...request,
        allow_save: true,
        fields: [emailField, field],
      });
      render(<SecretRequest {...chat} />);
      const { user, panel, submit } = await review();
      expect(
        panel.queryByRole("button", { name: "Generate password" }),
      ).toBeNull();
      expect(panel.queryByRole("note")).toBeNull();
      const save = panel.getByRole("checkbox", { name: "Save to Vault" });
      expect(save).not.toBeChecked();
      if (optIn) await user.click(save);
      const email = panel.getByLabelText(emailField.label);
      await user.type(email, "test@example.com");
      expect(submit).toBeDisabled();
      const input = panel.getByLabelText(field.label);
      await user.type(input, "manual password");
      expect(posts).toEqual([]);
      await user.click(submit);
      expect(input).toHaveValue("");
      expect(posts).toEqual([
        {
          id: request.id,
          action: "submit",
          values: { email: "test@example.com", password: "manual password" },
          ...(optIn ? { save: true } : {}),
        },
      ]);
    },
  );

  it("shows usernames and emails, and masks every other requested value", async () => {
    const text = { kind: "text", target: "a", input_type: "text" };
    serve({
      ...direct,
      fields: [
        { ...text, id: "Username", label: "Username" },
        { ...text, id: "contact", label: "Contact", kind: "email" },
        { ...text, id: "email", label: "Email" },
        { ...text, id: "user", label: "Hidden", input_type: "password" },
        { ...text, id: "answer", label: "Answer" },
        directField,
      ],
    });
    render(<SecretRequest {...chat} />);
    const { panel } = await review("Fill once");
    for (const label of ["Username", "Contact", "Email"]) {
      expect(panel.getByLabelText(label)).toHaveAttribute("type", "text");
      expect(panel.queryByRole("button", { name: `Show ${label}` })).toBeNull();
    }
    for (const label of ["Contact", "Email"])
      expect(panel.getByLabelText(label)).toHaveAttribute("inputmode", "email");
    for (const label of ["Hidden", "Answer", field.label]) {
      expect(panel.getByLabelText(label)).toHaveAttribute("type", "password");
      expect(
        panel.getByRole("button", { name: `Show ${label}` }),
      ).toBeVisible();
    }
  });

  describe("Enter", () => {
    const username = {
      id: "username",
      label: "Username",
      kind: "text",
      target: "login",
    };
    const both = { ...request, fields: [username, field] };

    /** Enter outside a field waits until what it confirms has settled. */
    function holdClock() {
      vi.useFakeTimers({ toFake: ["performance"] });
    }

    function settle() {
      vi.advanceTimersByTime(1000);
    }

    it("goes from the username to the password and submits once", async () => {
      const { posts } = serve(both);
      render(<SecretRequest {...chat} />);
      const { user, panel } = await review();
      const name = panel.getByLabelText(username.label);
      const password = panel.getByLabelText(field.label);
      expect(name).toHaveAttribute("enterkeyhint", "next");
      expect(password).toHaveAttribute("enterkeyhint", "go");
      await user.type(name, "alex{Enter}");
      expect(password).toHaveFocus();
      expect(posts).toEqual([]);
      await user.keyboard("example{Enter}{Enter}");
      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      expect(posts).toEqual([
        {
          id: request.id,
          action: "submit",
          values: { username: "alex", password: "example" },
        },
      ]);
    });

    it("goes back to a missing value instead of submitting", async () => {
      const { posts } = serve(both);
      render(<SecretRequest {...chat} />);
      const { user, panel } = await review();
      await user.type(panel.getByLabelText(field.label), "example{Enter}");
      expect(panel.getByLabelText(username.label)).toHaveFocus();
      expect(posts).toEqual([]);
    });

    it("leaves the Enter of an input method and a held key alone", async () => {
      const { posts } = serve(request);
      render(<SecretRequest {...chat} />);
      const { user, panel } = await review();
      const input = panel.getByLabelText(field.label);
      await user.type(input, "example");
      fireEvent.keyDown(input, { key: "Enter", isComposing: true });
      fireEvent.keyDown(input, { key: "Enter", keyCode: 229 });
      fireEvent.keyDown(input, { key: "Enter", repeat: true });
      expect(input).toHaveValue("example");
      expect(screen.queryByText("Processing…")).toBeNull();
      expect(posts).toEqual([]);
    });

    it("does nothing while a submission runs", async () => {
      holdClock();
      const { posts, fetch } = serve(request);
      render(<SecretRequest {...chat} />);
      const { user, panel } = await review();
      const { promise, resolve: finish } = deferred<Response>();
      fetch.mockReturnValueOnce(promise);
      await user.type(panel.getByLabelText(field.label), "example{Enter}");
      expect(panel.getByText("Processing…")).toBeVisible();
      const calls = fetch.mock.calls.length;
      settle();
      fireEvent.keyDown(screen.getByRole("dialog"), { key: "Enter" });
      expect(fetch).toHaveBeenCalledTimes(calls);
      finish(Response.json({ requests: [request] }));
      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      expect(posts).toHaveLength(1);
    });

    it("keeps line breaks in a multi-line field", async () => {
      const { posts } = serve({
        ...request,
        fields: [{ ...field, id: "key", label: "Key", kind: "ssh_key" }],
      });
      render(<SecretRequest {...chat} />);
      const { user, panel } = await review();
      const input = panel.getByLabelText("Key");
      await user.type(input, "one{Enter}two");
      expect(input).toHaveValue("one\ntwo");
      expect(posts).toEqual([]);
    });

    it("approves the proposed account, but not with typing meant for the chat", async () => {
      holdClock();
      const { posts } = serve({
        ...request,
        account: "alex@example.com",
        fields: [username],
      });
      render(<SecretRequest {...chat} />);
      const { user } = await review("Use this account");
      expect(screen.getByRole("dialog")).toHaveFocus();
      await user.keyboard("{Enter}");
      settle();
      await user.keyboard("hello{Enter}");
      expect(posts).toEqual([]);
      settle();
      await user.keyboard("{Enter}");
      await waitFor(() => {
        expect(posts).toEqual([
          {
            id: request.id,
            action: "submit",
            values: { username: "alex@example.com" },
          },
        ]);
      });
    });

    it("searches, then submits the login that was picked", async () => {
      holdClock();
      const exact = [login, { ...login, id: "op:two", name: "Two" }];
      const { posts } = serve(
        { ...request, account: "alex@example.com" },
        200,
        () =>
          Promise.resolve(Response.json({ items: exact, unavailable: false })),
      );
      render(<SecretRequest {...chat} />);
      const { user, panel } = await review("Use this account");
      settle();
      await user.keyboard("{Enter}");
      const picker = await panel.findByRole("combobox");
      const search = panel.getByRole("searchbox");
      expect(search).toHaveFocus();
      await user.keyboard("{Enter}");
      expect(picker).toHaveFocus();
      await user.keyboard("{Enter}{ArrowDown}{Enter}");
      expect(panel.getByRole("button", { name: "Submit once" })).toHaveFocus();
      expect(posts).toHaveLength(1);
      await user.keyboard("{Enter}");
      expect(posts).toHaveLength(1);
      settle();
      await user.keyboard("{Enter}");
      await waitFor(() => {
        expect(posts).toEqual([
          { ...browse, query: "alex@example.com" },
          { id: request.id, action: "submit", item_id: "op:two", once: true },
        ]);
      });
    });

    it("doesn't submit the only result with a second press that came too soon", async () => {
      holdClock();
      const { posts } = serve(
        { ...request, account: "alex@example.com" },
        200,
        () =>
          Promise.resolve(
            Response.json({ items: [login], unavailable: false }),
          ),
      );
      render(<SecretRequest {...chat} />);
      const { user, panel } = await review("Use this account");
      settle();
      await user.keyboard("{Enter}");
      expect(await panel.findByRole("combobox")).toHaveTextContent(login.name);
      await user.keyboard("{Enter}");
      expect(posts).toHaveLength(1);
      settle();
      await user.keyboard("{Enter}");
      await waitFor(() => {
        expect(posts).toHaveLength(2);
      });
      expect(posts[1]).toMatchObject({ action: "submit", item_id: login.id });
    });

    it("never gives the separate consent for a login of another site", async () => {
      holdClock();
      const { posts } = serve(request, 200, () =>
        Promise.resolve(
          Response.json({ items: [alternate], unavailable: false }),
        ),
      );
      render(<SecretRequest {...chat} />);
      const { user, panel } = await review();
      await user.click(panel.getByRole("button", { name: otherSites }));
      await user.keyboard("{Enter}");
      const picker = await panel.findByRole("combobox");
      settle();
      await user.keyboard("{Enter}");
      expect(picker).toHaveFocus();
      await user.keyboard("{Enter}{Enter}");
      const consent = panel.getByRole("checkbox", { name: useNow });
      expect(consent).toHaveFocus();
      settle();
      await user.keyboard("{Enter}{Enter}");
      expect(consent).not.toBeChecked();
      expect(posts).toEqual([browse]);
      await user.keyboard(" ");
      expect(consent).toBeChecked();
      await user.click(panel.getByRole("checkbox", { name: trustSite }));
      await user.click(panel.getByRole("checkbox", { name: trustSite }));
      await user.keyboard("{Enter}");
      await waitFor(() => {
        expect(posts).toEqual([
          browse,
          {
            id: request.id,
            action: "submit",
            item_id: alternate.id,
            once: true,
            other_site: request.origin,
          },
        ]);
      });
    });
  });

  it("drops manual values and consent when switching to a matching Vault item", async () => {
    openOverHttp();
    const { posts } = serve({
      ...request,
      allow_save: true,
      items: [
        item,
        { ...item, id: "everyone", name: "For every bot", bots: null },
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
    const source = panel.getByRole("combobox", { name: "Fill from" });
    expect(source).toHaveTextContent("Enter manually");
    expect(panel.getByRole("note")).toHaveTextContent(/\bHTTP\b/u);
    await user.type(panel.getByLabelText(field.label), "unused");
    await user.click(panel.getByRole("checkbox"));
    const suggested = `${item.name} (Recommended)`;
    const options = await openOptions(user, source);
    expect(options).toHaveLength(3);
    expect(screen.getByRole("option", { name: /For every bot/ })).toBeVisible();
    expect(
      screen.getByRole("option", { name: "Enter manually", selected: true }),
    ).toBeVisible();
    await pickOption(user, source, suggested);
    expect(panel.queryByLabelText(field.label)).toBeNull();
    expect(panel.queryByRole("note")).toBeNull();
    expect(panel.queryByRole("checkbox")).toBeNull();
    expect(panel.getByText("Work password")).not.toBeVisible();
    expect(panel.getByText(field.target)).not.toBeVisible();
    await user.click(panel.getByText("Field details"));
    expect(panel.getByText("Work password")).toBeVisible();
    expect(panel.getByText(field.target)).toBeVisible();
    await pickOption(user, source, "Enter manually");
    expect(panel.getByLabelText(field.label)).toHaveValue("");
    expect(panel.getByRole("checkbox")).not.toBeChecked();
    expect(submit).toBeDisabled();
    await pickOption(user, source, suggested);
    expect(submit).toHaveAccessibleName("Submit once");
    expect(submit).toHaveAccessibleDescription(
      `${request.origin} ${item.name}`,
    );
    expect(posts).toEqual([]);
    await user.click(submit);
    expect(posts).toEqual([
      { id: request.id, action: "submit", item_id: item.id, once: true },
    ]);
  });

  it("waits for explicit submission of a pending single 1Password login", async () => {
    const { posts } = serve({ ...request, items: [login], allow_save: true });
    render(<SecretRequest {...chat} />);
    const { user, panel, submit } = await review();
    const source = panel.getByRole("combobox", { name: "Fill from" });
    const account = `1Password · ${login.name}`;
    expect(source).toHaveTextContent(account);
    expect(panel.queryByLabelText(field.label)).toBeNull();
    expect(panel.queryByRole("checkbox")).toBeNull();
    expect(submit).toHaveAccessibleName("Submit once");
    expect(submit).toHaveAccessibleDescription(`${request.origin} ${account}`);
    await user.click(panel.getByText("Field details"));
    expect(panel.getByText("Sign-in password")).toBeVisible();
    expect(panel.getByText(field.label)).toBeVisible();
    expect(panel.getByText(field.id)).toBeVisible();
    expect(panel.getByText(field.target)).toBeVisible();
    expect(posts).toEqual([]);
    await user.click(submit);
    expect(posts).toEqual([
      { id: request.id, action: "submit", item_id: login.id, once: true },
    ]);
  });

  it.each([{ ...login, id: "op:two", name: "Example · reader" }, item])(
    "requires a choice when 1Password competes with $name",
    async (other) => {
      const { posts } = serve({
        ...request,
        items: [other, login],
        allow_save: true,
      });
      render(<SecretRequest {...chat} />);
      const { user, panel, submit } = await review();
      const source = panel.getByRole("combobox", { name: "Fill from" });
      expect(source).toHaveTextContent("Choose an account");
      expect(submit).toBeDisabled();
      expect(panel.queryByLabelText(field.label)).toBeNull();
      await openOptions(user, source);
      expect(panel.queryByText(/Recommended/)).toBeNull();
      expect(panel.getByText(other.name, { exact: false })).toBeVisible();
      await pickOption(user, source, "Enter manually");
      await user.type(panel.getByLabelText(field.label), "discard");
      await user.click(panel.getByRole("checkbox"));
      const account = `1Password · ${login.name}`;
      await pickOption(user, source, account);
      expect(source).toHaveTextContent(account);
      expect(panel.queryByLabelText(field.label)).toBeNull();
      expect(submit).toHaveAccessibleName("Submit once");
      expect(panel.queryByRole("checkbox")).toBeNull();
      expect(posts).toEqual([]);
      await user.click(submit);
      expect(posts).toEqual([
        { id: request.id, action: "submit", item_id: login.id, once: true },
      ]);
    },
  );

  it("offers a sole matching Dashlane account even when another lookup failed", async () => {
    const { posts } = serve({
      ...request,
      items: [dashlane, { ...login, origin: "https://accounts.example.com" }],
      allow_save: true,
      live_logins_unavailable: true,
    });
    render(<SecretRequest {...chat} />);
    const { user, panel, submit } = await review();
    const account = `Dashlane · ${dashlane.name}`;
    expect(panel.getByRole("status")).toHaveTextContent(
      "Some logins may be missing. Search to check again.",
    );
    expect(panel.getByRole("combobox")).toHaveTextContent(account);
    expect(panel.queryByText(/1Password/)).toBeNull();
    expect(panel.queryByLabelText(field.label)).toBeNull();
    expect(panel.queryByRole("checkbox")).toBeNull();
    expect(submit).toHaveAccessibleName("Submit once");
    expect(submit).toHaveAccessibleDescription(`${request.origin} ${account}`);
    await user.click(panel.getByText("Field details"));
    expect(panel.getByText("Sign-in password")).toBeVisible();
    expect(panel.getByText(field.target)).toBeVisible();
    expect(posts).toEqual([]);
    await user.click(submit);
    expect(posts).toEqual([
      { id: request.id, action: "submit", item_id: dashlane.id, once: true },
    ]);
  });

  it("distinguishes identically named live and saved logins and submits only the chosen source", async () => {
    const { posts } = serve({
      ...request,
      items: [login, { ...item, name: login.name }, dashlane],
    });
    render(<SecretRequest {...chat} />);
    const { user, panel, submit } = await review();
    const source = panel.getByRole("combobox", { name: "Fill from" });
    expect(source).toHaveTextContent("Choose an account");
    expect(submit).toBeDisabled();
    await openOptions(user, source);
    for (const provider of ["1Password", "Vault", "Dashlane"]) {
      expect(
        screen.getByRole("option", { name: `${provider} · ${login.name}` }),
      ).toBeVisible();
    }
    await pickOption(user, source, `Dashlane · ${login.name}`);
    await user.click(submit);
    expect(posts).toEqual([
      { id: request.id, action: "submit", item_id: dashlane.id, once: true },
    ]);
  });

  it("finds this site's own login by searching after a lookup failed", async () => {
    const { posts } = serve(
      { ...request, live_logins_unavailable: true },
      200,
      () =>
        Promise.resolve(Response.json({ items: [login], unavailable: false })),
    );
    render(<SecretRequest {...chat} />);
    const { user, panel } = await review();
    await user.click(panel.getByRole("button", { name: otherSites }));
    await user.click(panel.getByRole("button", { name: "Search" }));
    await pickOption(
      user,
      await panel.findByRole("combobox"),
      `1Password · ${login.name} · ${request.origin}`,
    );
    expect(panel.getByText("Logins for this site")).toBeVisible();
    await user.click(panel.getByRole("button", { name: "Submit once" }));
    expect(posts).toEqual([
      browse,
      { id: request.id, action: "submit", item_id: login.id, once: true },
    ]);
  });

  describe("while the engine still loads login names", () => {
    const more = { ...alternate, id: "op:more", name: "More" };
    const partial = { items: [alternate], unavailable: false, loading: true };

    /** Answers the first search at once and the repeat when told to. */
    function hold(first: unknown) {
      const { promise, resolve } = deferred<Response>();
      return {
        finish: resolve,
        lookup: vi
          .fn<() => Promise<Response>>()
          .mockResolvedValueOnce(Response.json(first))
          .mockReturnValueOnce(promise)
          .mockResolvedValue(Response.json({ items: [], unavailable: false })),
      };
    }

    it("asks again and keeps the choice made meanwhile", async () => {
      const { finish, lookup } = hold(partial);
      const { posts } = serve(request, 200, lookup);
      render(<SecretRequest {...chat} />);
      const { user, panel } = await review();
      await user.click(panel.getByRole("button", { name: otherSites }));
      await user.keyboard("{Enter}");
      const picker = await panel.findByRole("combobox");
      expect(panel.getByRole("status")).toHaveTextContent(
        "Still loading logins…",
      );
      await pickOption(user, picker, `1Password · ${alternate.name}`);
      await user.click(panel.getByRole("checkbox", { name: useNow }));
      finish(Response.json({ items: [more, alternate], unavailable: false }));
      await waitFor(() => {
        expect(panel.getByRole("status")).toHaveTextContent("2 logins found.");
      });
      expect(picker).toHaveTextContent(alternate.name);
      expect(panel.getByRole("checkbox", { name: useNow })).toBeChecked();
      expect(posts).toEqual([browse, browse]);
    });

    it("drops the late answer to a search that was edited", async () => {
      const { finish, lookup } = hold(partial);
      const { posts } = serve(request, 200, lookup);
      render(<SecretRequest {...chat} />);
      const { user, panel } = await review();
      await user.click(panel.getByRole("button", { name: otherSites }));
      await user.keyboard("{Enter}");
      await panel.findByRole("combobox");
      await user.keyboard("work");
      await act(async () => {
        finish(Response.json({ ...partial, items: [more] }));
        await Promise.resolve();
      });
      expect(panel.queryByRole("combobox")).toBeNull();
      expect(posts).toEqual([browse, browse]);
    });

    it("keeps what it listed when asking again fails", async () => {
      const lookup = vi
        .fn<() => Promise<Response>>()
        .mockResolvedValueOnce(Response.json(partial))
        .mockRejectedValueOnce(new Error("offline"));
      serve(request, 200, lookup);
      render(<SecretRequest {...chat} />);
      const { user, panel } = await review();
      await user.click(panel.getByRole("button", { name: otherSites }));
      await user.keyboard("{Enter}");
      expect(
        await panel.findByText(/^Some logins may be missing/),
      ).toBeVisible();
      expect(panel.getByRole("combobox")).toBeVisible();
    });

    it("lets an approved account wait for the whole list", async () => {
      const account = "editor@example.com";
      const exact = { items: [login], unavailable: false };
      const { finish, lookup } = hold({ ...exact, loading: true });
      const { posts } = serve({ ...request, account }, 200, lookup);
      render(<SecretRequest {...chat} />);
      const { user, panel, submit } = await review("Use this account");
      await user.click(submit);
      const query = { ...browse, query: account };
      await waitFor(() => {
        expect(posts).toEqual([query, query]);
      });
      expect(panel.getByRole("status")).toHaveTextContent(
        "Looking for this login…",
      );
      finish(Response.json(exact));
      await waitFor(() => {
        expect(posts).toHaveLength(3);
      });
      expect(posts[2]).toMatchObject({ action: "submit", item_id: login.id });
    });
  });

  it("allows manual entry when live lookup fails", async () => {
    const { posts } = serve({ ...request, live_logins_unavailable: true });
    render(<SecretRequest {...chat} />);
    const { user, panel, submit } = await review();
    expect(panel.getByRole("status")).toHaveTextContent(
      "Some logins may be missing. Search to check again.",
    );
    expect(panel.queryByRole("combobox")).toBeNull();
    await user.type(panel.getByLabelText(field.label), "manual");
    await user.click(submit);
    expect(posts).toEqual([
      { id: request.id, action: "submit", values: { password: "manual" } },
    ]);
  });

  it.each([
    { account: alternate, source: `1Password · ${login.name}` },
    {
      account: { ...dashlane, origin: "" },
      source: `Dashlane · ${dashlane.name}`,
    },
  ])(
    "asks before filling a nonmatching $source with no exact choices",
    async ({ account, source }) => {
      const { posts } = serve({ ...direct, allow_save: true }, 200, () =>
        Promise.resolve(
          Response.json({ items: [account], unavailable: false }),
        ),
      );
      render(<SecretRequest {...chat} />);
      const { user, panel, submit } = await review("Fill once");
      const manual = panel.getByLabelText(field.label);
      await user.type(manual, "discard");
      await user.click(panel.getByRole("checkbox", { name: "Save to Vault" }));
      expect(posts).toEqual([]);
      await user.click(panel.getByRole("button", { name: otherSites }));
      await user.click(panel.getByRole("button", { name: "Search" }));
      expect(manual).toHaveValue("");
      expect(posts).toEqual([browse]);
      const picker = await panel.findByRole("combobox", {
        name: "Other logins",
      });
      expect(picker).toHaveTextContent("Choose a login");
      expect(panel.queryByRole("checkbox")).toBeNull();
      expect(submit).toBeDisabled();
      await pickOption(user, picker, source);
      expect(panel.getByText(/different site or no site/)).toBeVisible();
      expect(panel.getByText("Sign-in password")).toBeVisible();
      expect(panel.getByText("#3 · password")).toBeVisible();
      expect(submit).toBeDisabled();
      const consent = panel.getByRole("checkbox", { name: useNow });
      const trust = panel.getByRole("checkbox", { name: trustSite });
      expect(consent).not.toBeChecked();
      expect(trust).not.toBeChecked();
      expect(trust).toBeDisabled();
      await user.click(consent);
      expect(trust).not.toBeChecked();
      expect(submit).toHaveAccessibleName("Fill once");
      expect(posts).toEqual([browse]);
      await user.click(submit);
      expect(posts).toEqual([
        browse,
        {
          id: request.id,
          action: "submit",
          direct: true,
          once: true,
          item_id: account.id,
          other_site: request.origin,
        },
      ]);
    },
  );

  describe("with coverage of the next steps of a sign-in", () => {
    const offering = { ...direct, next_steps: true };
    const auto = { ...item, approval: "auto" };
    const sent = { id: request.id, action: "submit", direct: true };

    it.each([
      { what: "a live login", choice: login, offer: true, covered: true },
      { what: "a saved Auto item", choice: auto, offer: true, covered: true },
      { what: "a saved Ask item", choice: item, offer: true, covered: false },
      { what: "a live login", choice: login, offer: false, covered: false },
      { what: "an Auto item", choice: auto, offer: false, covered: false },
    ])(
      "for $what at this site is $covered when offered is $offer",
      async ({ choice, offer, covered }) => {
        const { posts } = serve({
          ...(offer ? offering : direct),
          items: [choice],
        });
        render(<SecretRequest {...chat} />);
        const { user, panel, submit } = await review("Fill once");
        const live = choice === login;
        if (!live) {
          expect(panel.queryByText(covers)).toBeNull();
          await pickOption(
            user,
            panel.getByRole("combobox"),
            `${item.name} (Recommended)`,
          );
        }
        if (covered) {
          expect(panel.getByText(covers)).toBeVisible();
          expect(submit).toHaveAccessibleDescription(covers);
        } else expect(panel.queryByText(covers)).toBeNull();
        await user.click(submit);
        expect(posts).toEqual([
          {
            ...sent,
            item_id: choice.id,
            once: true,
            ...(covered ? { next_steps: true } : {}),
          },
        ]);
      },
    );

    it("never covers values typed after a live login was selected", async () => {
      const { posts } = serve({ ...offering, items: [login] });
      render(<SecretRequest {...chat} />);
      const { user, panel, submit } = await review("Fill once");
      expect(panel.getByText(covers)).toBeVisible();
      await pickOption(user, panel.getByRole("combobox"), "Enter manually");
      expect(panel.queryByText(covers)).toBeNull();
      await user.type(panel.getByLabelText(field.label), "example");
      await user.click(submit);
      expect(posts).toEqual([{ ...sent, values: { password: "example" } }]);
    });

    it.each([
      { what: "a live login", choice: alternate, covered: true },
      {
        what: "a saved Auto item",
        choice: { ...saved, approval: "auto" },
        covered: false,
      },
    ])(
      "for $what from another site is $covered",
      async ({ choice, covered }) => {
        const { posts } = serve(offering, 200, () =>
          Promise.resolve(
            Response.json({ items: [choice], unavailable: false }),
          ),
        );
        render(<SecretRequest {...chat} />);
        const { user, panel, submit } = await review("Fill once");
        await user.click(panel.getByRole("button", { name: otherSites }));
        await user.click(panel.getByRole("button", { name: "Search" }));
        await pickOption(
          user,
          await panel.findByRole("combobox"),
          covered
            ? `1Password · ${choice.name}`
            : `Vault · ${choice.name} · ${choice.origin}`,
        );
        if (covered) {
          expect(panel.getByText(covers)).toBeVisible();
          expect(submit).toHaveAccessibleDescription(covers);
        } else expect(panel.queryByText(covers)).toBeNull();
        expect(submit).toBeDisabled();
        await user.click(panel.getByRole("checkbox", { name: useNow }));
        await user.click(submit);
        expect(posts).toEqual([
          browse,
          {
            ...sent,
            item_id: choice.id,
            once: true,
            other_site: request.origin,
            ...(covered ? { next_steps: true } : {}),
          },
        ]);
      },
    );

    it("is never sent with a cancellation", async () => {
      const { posts } = serve({ ...offering, items: [login] });
      render(<SecretRequest {...chat} />);
      const { user, panel } = await review("Fill once");
      expect(panel.getByText(covers)).toBeVisible();
      await user.click(panel.getByRole("button", { name: "Cancel request" }));
      expect(posts).toEqual([{ id: request.id, action: "cancel" }]);
    });
  });

  it("searches incomplete results explicitly and binds POST consent to one saved login and destination", async () => {
    const { posts } = serve({ ...request, items: [login] }, 200, () =>
      Promise.resolve(
        Response.json({ items: [alternate, saved], unavailable: true }),
      ),
    );
    render(<SecretRequest {...chat} />);
    const { user, panel, submit } = await review();
    await user.click(panel.getByRole("button", { name: otherSites }));
    await user.click(panel.getByRole("button", { name: "Search" }));
    expect(await panel.findByRole("status")).toHaveTextContent(
      /may be missing/,
    );
    const picker = panel.getByRole("combobox");
    await pickOption(user, picker, `1Password · ${login.name}`);
    await user.click(panel.getByRole("checkbox", { name: useNow }));
    expect(submit).toBeEnabled();
    const choice = `Vault · ${item.name} · ${saved.origin}`;
    await pickOption(user, picker, choice);
    expect(panel.getByRole("checkbox")).not.toBeChecked();
    expect(submit).toBeDisabled();
    await user.click(panel.getByRole("checkbox"));
    const search = panel.getByRole("searchbox");
    await user.type(search, "Work");
    expect(panel.queryByRole("checkbox")).toBeNull();
    expect(submit).toBeDisabled();
    expect(posts).toEqual([browse]);
    await user.keyboard("{Enter}");
    const query = { ...browse, query: "Work" };
    expect(posts).toEqual([browse, query]);
    await pickOption(user, await panel.findByRole("combobox"), choice);
    expect(panel.getByText(saved.origin)).toBeVisible();
    expect(submit).toHaveAccessibleDescription(
      /Saved for https:\/\/example.com/,
    );
    await user.click(panel.getByText("Field details"));
    expect(panel.getByText("Work password")).toBeVisible();
    expect(panel.getByText(field.target)).toBeVisible();
    expect(submit).toBeDisabled();
    await user.click(panel.getByRole("checkbox"));
    await user.click(submit);
    expect(posts).toEqual([
      browse,
      query,
      {
        id: request.id,
        action: "submit",
        item_id: saved.id,
        once: true,
        other_site: request.origin,
      },
    ]);
  });

  it("discards consent on refresh and lets the user return to exact matches after lookup errors or empty results", async () => {
    const lookup = vi
      .fn<() => Promise<Response>>()
      .mockResolvedValueOnce(
        Response.json({ items: [alternate], unavailable: false }),
      )
      .mockRejectedValueOnce(new Error("sensitive reader error"))
      .mockResolvedValueOnce(
        Response.json({
          items: [
            login,
            item,
            { ...saved, origin: "" },
            { ...saved, origin: "http://example.com/path" },
            { ...saved, bots: [] },
            { ...alternate, fields: [] },
          ],
          unavailable: false,
        }),
      );
    const { posts } = serve({ ...request, items: [login] }, 200, lookup);
    render(<SecretRequest {...chat} />);
    const { user, panel, submit } = await review();
    await user.click(panel.getByRole("button", { name: otherSites }));
    await user.click(panel.getByRole("button", { name: "Search" }));
    const choice = `1Password · ${login.name}`;
    await pickOption(user, await panel.findByRole("combobox"), choice);
    await user.click(panel.getByRole("checkbox", { name: useNow }));
    expect(submit).toBeEnabled();
    const search = panel.getByRole("button", { name: "Search" });
    await user.click(search);
    expect(await panel.findByRole("alert")).not.toHaveTextContent(
      "sensitive reader error",
    );
    expect(panel.queryByRole("checkbox")).toBeNull();
    expect(submit).toBeDisabled();
    await user.click(search);
    expect(await panel.findByRole("status")).toHaveTextContent(
      /No compatible logins/,
    );
    expect(panel.queryByRole("combobox")).toBeNull();
    await user.click(panel.getByRole("button", { name: /Back to matches/ }));
    expect(submit).toBeDisabled();
    await pickOption(user, panel.getByRole("combobox"), choice);
    await user.click(submit);
    expect(posts).toEqual([
      browse,
      browse,
      browse,
      { id: request.id, action: "submit", item_id: login.id, once: true },
    ]);
  });

  it.each([
    {
      form: request,
      account: alternate,
      source: `1Password · ${login.name}`,
      once: "Submit once",
      lasting: "Submit and trust",
    },
    {
      form: direct,
      account: { ...saved, approval: "auto" },
      source: `Vault · ${item.name} · ${saved.origin}`,
      once: "Fill once",
      lasting: "Fill and trust",
    },
  ])(
    "requires separate consent for $lasting and explains future use",
    async ({ form, account, source, once, lasting }) => {
      const { posts } = serve(form, 200, () =>
        Promise.resolve(
          Response.json({ items: [account], unavailable: false }),
        ),
      );
      render(<SecretRequest {...chat} />);
      const { user, panel, submit } = await review(
        /^(Submit to site|Fill once)$/,
      );
      expect(panel.queryByRole("checkbox", { name: trustSite })).toBeNull();
      await user.click(panel.getByRole("button", { name: otherSites }));
      await user.click(panel.getByRole("button", { name: "Search" }));
      await pickOption(user, await panel.findByRole("combobox"), source);
      const consent = panel.getByRole("checkbox", { name: useNow });
      const trust = panel.getByRole("checkbox", { name: trustSite });
      expect(trust).toHaveAccessibleDescription(/without asking/);
      await user.click(consent);
      await user.click(trust);
      expect(submit).toHaveAccessibleName(lasting);
      expect(submit).toHaveAccessibleDescription(/without asking/);
      // Withdrawing the destination also withdraws the lasting consent.
      await user.click(consent);
      expect(submit).toBeDisabled();
      await user.click(consent);
      expect(trust).not.toBeChecked();
      expect(submit).toHaveAccessibleName(once);
      await user.click(trust);
      await user.click(submit);
      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      expect(posts).toEqual([
        browse,
        {
          id: request.id,
          action: "submit",
          item_id: account.id,
          once: true,
          other_site: request.origin,
          trust_site: true,
          ...(form === direct ? { direct: true } : {}),
        },
      ]);
    },
  );

  it("never offers trust for Ask items and drops it on a new selection, search or reopening", async () => {
    const { posts } = serve(request, 200, () =>
      Promise.resolve(
        Response.json({ items: [alternate, saved], unavailable: false }),
      ),
    );
    render(<SecretRequest {...chat} />);
    const { user, panel } = await review();
    const live = `1Password · ${login.name}`;
    const trustLive = async () => {
      await pickOption(user, await screen.findByRole("combobox"), live);
      const trust = screen.getByRole("checkbox", { name: trustSite });
      expect(trust).not.toBeChecked();
      await user.click(screen.getByRole("checkbox", { name: useNow }));
      await user.click(trust);
      expect(trust).toBeChecked();
    };
    await user.click(panel.getByRole("button", { name: otherSites }));
    await user.click(panel.getByRole("button", { name: "Search" }));
    await trustLive();
    await pickOption(
      user,
      panel.getByRole("combobox"),
      `Vault · ${item.name} · ${saved.origin}`,
    );
    expect(panel.queryByRole("checkbox", { name: trustSite })).toBeNull();
    await user.click(panel.getByRole("checkbox", { name: useNow }));
    expect(panel.getByRole("button", { name: "Submit once" })).toBeEnabled();
    await trustLive();
    await user.click(panel.getByRole("button", { name: "Search" }));
    await trustLive();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Open form" }));
    await user.click(screen.getByRole("button", { name: otherSites }));
    await user.click(screen.getByRole("button", { name: "Search" }));
    await trustLive();
    expect(posts).toEqual([browse, browse, browse]);
  });

  it("explains that trust may be saved after an unconfirmed submission and requires fresh consent", async () => {
    const { posts } = serve(request, 503, () =>
      Promise.resolve(
        Response.json({ items: [alternate], unavailable: false }),
      ),
    );
    render(<SecretRequest {...chat} />);
    const { user, panel, submit } = await review();
    const choose = async () => {
      await user.click(panel.getByRole("button", { name: otherSites }));
      await user.click(panel.getByRole("button", { name: "Search" }));
      await pickOption(
        user,
        await panel.findByRole("combobox"),
        `1Password · ${login.name}`,
      );
    };
    await choose();
    await user.click(panel.getByRole("checkbox", { name: useNow }));
    await user.click(panel.getByRole("checkbox", { name: trustSite }));
    await user.click(submit);
    expect(await panel.findByRole("alert")).toHaveTextContent(
      /Submission unconfirmed.*Trust may be saved.*Trusted sites/,
    );
    await choose();
    expect(panel.getByRole("checkbox", { name: useNow })).not.toBeChecked();
    expect(panel.getByRole("checkbox", { name: trustSite })).not.toBeChecked();
    expect(submit).toBeDisabled();
    expect(posts).toHaveLength(3);
  });

  it("aborts an outstanding lookup on back or cancel and ignores late results", async () => {
    const pending: ((response: Response) => void)[] = [];
    const { fetch, posts } = serve(
      request,
      200,
      () =>
        new Promise<Response>((resolve) => {
          pending.push(resolve);
        }),
    );
    render(<SecretRequest {...chat} />);
    const { user, panel, submit } = await review();
    await user.click(panel.getByRole("button", { name: otherSites }));
    await user.click(panel.getByRole("button", { name: "Search" }));
    const signal = fetch.mock.lastCall?.[1].signal;
    expect(panel.getByRole("status")).toHaveTextContent(/Looking for logins/);
    expect(submit).toBeDisabled();
    await user.click(
      panel.getByRole("button", { name: "Back to manual entry" }),
    );
    expect(signal?.aborted).toBe(true);
    expect(panel.getByLabelText(field.label)).toHaveValue("");
    await user.click(panel.getByRole("button", { name: otherSites }));
    await user.click(panel.getByRole("button", { name: "Search" }));
    const retry = fetch.mock.lastCall?.[1].signal;
    await user.click(panel.getByRole("button", { name: "Cancel request" }));
    expect(retry?.aborted).toBe(true);
    act(() => {
      for (const resolve of pending)
        resolve(Response.json({ items: [alternate], unavailable: false }));
    });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(posts).toEqual([
      browse,
      browse,
      { id: request.id, action: "cancel" },
    ]);
  });

  it("opens the search of other sites without searching", async () => {
    const { posts } = serve(request, 200, () =>
      Promise.resolve(Response.json({ items: [], unavailable: false })),
    );
    render(<SecretRequest {...chat} />);
    const { user, panel, submit } = await review();
    await user.click(panel.getByRole("button", { name: otherSites }));
    const search = panel.getByRole("searchbox");
    expect(search).toHaveFocus();
    expect(search).toHaveValue("");
    expect(submit).toBeDisabled();
    expect(posts).toEqual([]);
    await user.keyboard("{Enter}");
    expect(posts).toEqual([browse]);
  });

  describe("with an account the bot proposes", () => {
    const account = "alex@example.com";
    const email = {
      id: "login",
      label: "Email",
      kind: "text",
      target: "login_email",
    };
    const proposed = { ...request, account, fields: [email, field] };
    const live = {
      ...login,
      name: `Example · ${account}`,
      fields: [email, field],
    };
    const elsewhere = { ...live, origin: "" };
    const lookedUp = { ...browse, query: account };
    const question = `Sign in as ${account}?`;

    function answer(items: unknown[], unavailable = false) {
      return () => Promise.resolve(Response.json({ items, unavailable }));
    }

    async function ask(pending: unknown, lookup?: () => Promise<Response>) {
      const served = serve(pending, 200, lookup);
      const view = render(<SecretRequest {...chat} />);
      const { user, panel, submit } = await review("Use this account");
      return { ...served, ...view, user, panel, approve: submit };
    }

    it("asks before any lookup and shows the destination and fields", async () => {
      const { panel, approve, posts } = await ask({
        ...proposed,
        direct: true,
        fields: [
          { ...email, target: "@fill:1", input_type: "email" },
          directField,
        ],
      });
      expect(panel.getByText(/^Sign in as/)).toHaveTextContent(question);
      expect(panel.getByText(/^Suggested by/)).toHaveTextContent(
        `Suggested by ${chat.name}`,
      );
      expect(panel.getByText("#3 · password")).toBeVisible();
      expect(approve).toHaveAccessibleDescription(
        /accounts\.example\.com:8443 Sign in as alex@example\.com\?.*#3 · password/,
      );
      expect(panel.queryByRole("searchbox")).toBeNull();
      expect(panel.queryByLabelText(field.label)).toBeNull();
      expect(panel.queryByRole("alert")).toBeNull();
      expect(panel.queryByRole("button", { name: otherSites })).toBeNull();
      expect(posts).toEqual([]);
    });

    it.each([
      {
        step: "a username",
        fields: [{ ...email, target: "@fill:1" }],
        sent: [{ values: { login: account } }],
      },
      {
        step: "a sole exact login",
        fields: [{ ...email, target: "@fill:1" }, directField],
        sent: [lookedUp, { item_id: live.id, once: true }],
      },
    ])(
      "confirms with the approval that $step is also submitted",
      async ({ fields, sent }) => {
        const { user, approve, posts } = await ask(
          { ...proposed, direct: true, submits: true, fields },
          answer([live]),
        );
        expect(posts).toEqual([]);
        await user.click(approve);
        await waitFor(() => {
          expect(screen.queryByRole("dialog")).toBeNull();
        });
        expect(posts).toEqual([
          ...sent.slice(0, -1),
          {
            id: request.id,
            action: "submit",
            ...sent.at(-1),
            direct: true,
            submits: true,
          },
        ]);
      },
    );

    it.each([
      {
        step: "a username",
        fields: [{ ...email, target: "@fill:1" }],
        sent: [{ values: { login: account } }],
      },
      {
        step: "a sole exact login",
        fields: [{ ...email, target: "@fill:1" }, directField],
        sent: [lookedUp, { item_id: live.id, once: true }],
      },
    ])(
      "says before the approval of $step that it covers the next steps, and sends that only when offered",
      async ({ fields, sent }) => {
        for (const offer of [true, false]) {
          const { user, panel, approve, posts, unmount } = await ask(
            {
              ...proposed,
              direct: true,
              ...(offer ? { next_steps: true } : {}),
              fields,
            },
            answer([live]),
          );
          if (offer) {
            expect(panel.getByText(covers)).toBeVisible();
            expect(approve).toHaveAccessibleDescription(covers);
          } else expect(panel.queryByText(covers)).toBeNull();
          await user.click(approve);
          await waitFor(() => {
            expect(screen.queryByRole("dialog")).toBeNull();
          });
          expect(posts).toEqual([
            ...sent.slice(0, -1),
            {
              id: request.id,
              action: "submit",
              ...sent.at(-1),
              direct: true,
              ...(offer ? { next_steps: true } : {}),
            },
          ]);
          unmount();
        }
      },
    );

    it("does not cover a prefilled manual entry", async () => {
      const { user, panel, posts } = await ask({
        ...proposed,
        direct: true,
        next_steps: true,
        fields: [{ ...email, target: "@fill:1" }],
      });
      expect(panel.getByText(covers)).toBeVisible();
      await user.click(panel.getByRole("button", { name: "Enter manually" }));
      expect(panel.queryByText(covers)).toBeNull();
      await user.click(panel.getByRole("button", { name: "Fill once" }));
      expect(posts).toEqual([
        {
          id: request.id,
          action: "submit",
          values: { login: account },
          direct: true,
        },
      ]);
    });

    it.each([false, true])(
      "submits the sole exact login right after approval (direct: %s)",
      async (fill) => {
        const { user, approve, posts } = await ask(
          { ...proposed, ...(fill ? { direct: true } : {}) },
          answer([{ ...live, name: "Example · Alex@Example.com" }]),
        );
        await user.click(approve);
        await waitFor(() => {
          expect(screen.queryByRole("dialog")).toBeNull();
        });
        expect(posts).toEqual([
          lookedUp,
          {
            id: request.id,
            action: "submit",
            item_id: live.id,
            once: true,
            ...(fill ? { direct: true } : {}),
          },
        ]);
      },
    );

    it("drops an approved answer when the request changed during the lookup", async () => {
      const pending = { ...proposed };
      const { user, approve, posts } = await ask(pending, () => {
        pending.account = "other@example.com";
        return answer([live])();
      });
      await user.click(approve);
      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      expect(posts).toEqual([lookedUp]);
    });

    it.each([
      { why: "incomplete", items: [live], unavailable: true },
      {
        why: "a partial name",
        items: [{ ...live, name: `Example · not-${account}` }],
        unavailable: false,
      },
      {
        why: "one compatible login of two",
        items: [live, { ...live, id: "op:two", fields: [] }],
        unavailable: false,
      },
      {
        why: "a Dashlane connection named like the account",
        items: [{ ...live, id: dashlane.id }],
        unavailable: false,
      },
    ])(
      "preselects but never submits a sole exact login for $why",
      async ({ items, unavailable }) => {
        const { user, panel, approve, posts } = await ask(
          proposed,
          answer(items, unavailable),
        );
        await user.click(approve);
        const id = items[0]?.id ?? "";
        const source = id === dashlane.id ? "Dashlane" : "1Password";
        expect(await panel.findByRole("combobox")).toHaveTextContent(
          `${source} · ${items[0]?.name ?? ""}`,
        );
        expect(panel.getByText("Logins for this site")).toBeVisible();
        expect(panel.queryByRole("checkbox")).toBeNull();
        expect(posts).toEqual([lookedUp]);
        await user.click(panel.getByRole("button", { name: "Submit once" }));
        expect(posts).toEqual([
          lookedUp,
          { id: request.id, action: "submit", item_id: id, once: true },
        ]);
      },
    );

    it("requires a choice among several logins and other-site consent only for other sites", async () => {
      const { user, panel, approve, posts } = await ask(
        proposed,
        answer([live, { ...elsewhere, id: "op:else", name: "Else · alex" }]),
      );
      await user.click(approve);
      const picker = await panel.findByRole("combobox");
      const submit = panel.getByRole("button", { name: "Submit once" });
      expect(picker).toHaveTextContent("Choose a login");
      expect(panel.getByText("Logins for this and other sites")).toBeVisible();
      expect(submit).toBeDisabled();
      await pickOption(user, picker, "1Password · Else · alex");
      expect(panel.getByText(/different site or no site/)).toBeVisible();
      expect(submit).toBeDisabled();
      await pickOption(
        user,
        picker,
        `1Password · ${live.name} · ${request.origin}`,
      );
      expect(panel.queryByText(/different site or no site/)).toBeNull();
      expect(panel.queryByRole("checkbox")).toBeNull();
      expect(posts).toEqual([lookedUp]);
      await user.click(submit);
      expect(posts).toEqual([
        lookedUp,
        { id: request.id, action: "submit", item_id: live.id, once: true },
      ]);
    });

    it.each([elsewhere, { ...saved, fields: [email, field] }])(
      "never submits $id for a different site without its own consent",
      async (found) => {
        const { user, panel, approve, posts } = await ask(
          proposed,
          answer([{ ...found, name: live.name }]),
        );
        await user.click(approve);
        expect(await panel.findByRole("combobox")).toHaveTextContent(live.name);
        expect(panel.getByText("Logins from other sites")).toBeVisible();
        const submit = panel.getByRole("button", { name: "Submit once" });
        expect(submit).toBeDisabled();
        expect(posts).toEqual([lookedUp]);
        await user.click(panel.getByRole("checkbox", { name: useNow }));
        await user.click(submit);
        expect(posts).toEqual([
          lookedUp,
          {
            id: request.id,
            action: "submit",
            item_id: found.id,
            once: true,
            other_site: request.origin,
          },
        ]);
      },
    );

    it.each([
      { kind: "text", id: "User" },
      { kind: "email", id: "contact" },
    ])(
      "submits a sole $kind field $id as the account without a lookup",
      async ({ kind, id }) => {
        const { user, approve, posts } = await ask({
          ...proposed,
          allow_save: true,
          fields: [{ ...email, kind, id }],
        });
        await user.click(approve);
        await waitFor(() => {
          expect(screen.queryByRole("dialog")).toBeNull();
        });
        expect(posts).toEqual([
          { id: request.id, action: "submit", values: { [id]: account } },
        ]);
      },
    );

    it("looks up a sole text field that is not a username", async () => {
      const code = { ...email, id: "code" };
      const { user, panel, approve, posts } = await ask(
        { ...proposed, fields: [code] },
        answer([]),
      );
      await user.click(approve);
      expect(await panel.findByRole("status")).toHaveTextContent(
        /No login found/,
      );
      expect(posts).toEqual([lookedUp]);
    });

    it("suggests a name search when an empty answer may be incomplete", async () => {
      const { user, panel, approve, posts } = await ask(
        proposed,
        answer([], true),
      );
      await user.click(approve);
      expect(await panel.findByRole("status")).toHaveTextContent(
        /^Some logins may be missing\. Search by name instead, or enter it manually\.$/,
      );
      expect(panel.getByRole("searchbox")).toHaveValue(account);
      expect(posts).toEqual([lookedUp]);
    });

    it("says when nothing was found or the lookup failed and offers another search or manual entry", async () => {
      const lookup = vi
        .fn<() => Promise<Response>>()
        .mockImplementationOnce(answer([]))
        .mockRejectedValueOnce(new Error("sensitive reader error"))
        .mockImplementationOnce(answer([live]));
      const { user, panel, approve, posts } = await ask(proposed, lookup);
      await user.click(approve);
      expect(await panel.findByRole("status")).toHaveTextContent(
        `No login found for ${account}.`,
      );
      const search = panel.getByRole("searchbox");
      expect(search).toHaveValue(account);
      await user.click(panel.getByRole("button", { name: "Search" }));
      expect(await panel.findByRole("alert")).toHaveTextContent(
        /^Couldn’t look up logins/,
      );
      expect(search).toHaveValue(account);
      // A login found by searching is a new choice, even for the same account.
      await user.click(panel.getByRole("button", { name: "Search" }));
      expect(await panel.findByRole("combobox")).toHaveTextContent(live.name);
      expect(posts).toEqual([lookedUp, lookedUp, lookedUp]);
      await user.click(panel.getByRole("button", { name: "Enter manually" }));
      expect(panel.getByLabelText(email.label)).toHaveValue(account);
    });

    it("opens an empty search for another account without searching", async () => {
      const { user, panel, posts } = await ask(proposed, answer([live]));
      await user.click(
        panel.getByRole("button", { name: "Use another account" }),
      );
      const search = panel.getByRole("searchbox");
      expect(search).toHaveFocus();
      expect(search).toHaveValue("");
      expect(posts).toEqual([]);
      await user.keyboard("sam@example.com{Enter}");
      expect(posts).toEqual([{ ...browse, query: "sam@example.com" }]);
      expect(await panel.findByRole("combobox")).toHaveTextContent(live.name);
      await user.click(
        panel.getByRole("button", { name: "Back to suggested account" }),
      );
      expect(panel.getByText(/^Sign in as/)).toHaveTextContent(question);
      expect(posts).toHaveLength(1);
    });

    it("prefills an editable username for manual entry", async () => {
      const { user, panel, posts } = await ask(proposed);
      await user.click(panel.getByRole("button", { name: "Enter manually" }));
      const input = panel.getByLabelText(email.label);
      expect(input).toHaveValue(account);
      expect(input).toHaveAttribute("type", "text");
      const password = panel.getByLabelText(field.label);
      expect(password).toHaveAttribute("type", "password");
      expect(password).toHaveValue("");
      const submit = panel.getByRole("button", { name: "Submit to site" });
      expect(submit).toBeDisabled();
      await user.clear(input);
      await user.type(input, "sam@example.com");
      await user.type(password, "example");
      await user.click(submit);
      expect(posts).toEqual([
        {
          id: request.id,
          action: "submit",
          values: { login: "sam@example.com", password: "example" },
        },
      ]);
    });

    it("keeps saved exact logins selectable", async () => {
      const { user, panel, posts } = await ask({
        ...proposed,
        items: [{ ...item, fields: [email, field] }],
      });
      const source = panel.getByRole("combobox", { name: "Fill from" });
      expect(source).toHaveTextContent("Choose a saved login");
      await pickOption(user, source, `Vault · ${item.name}`);
      expect(
        panel.queryByRole("button", { name: "Use this account" }),
      ).toBeNull();
      await user.click(panel.getByRole("button", { name: "Submit once" }));
      expect(posts).toEqual([
        { id: request.id, action: "submit", item_id: item.id, once: true },
      ]);
    });

    it.each(["close", "cancel", "unmount", "back", "manual", "revision"])(
      "aborts an approved lookup on %s and never submits its late answer",
      async (how) => {
        const late: ((response: Response) => void)[] = [];
        const pending = { ...proposed };
        const { user, panel, approve, posts, fetch, unmount } = await ask(
          pending,
          () =>
            new Promise<Response>((resolve) => {
              late.push(resolve);
            }),
        );
        await user.click(approve);
        expect(panel.getByRole("status")).toHaveTextContent(
          /Looking for this login…/,
        );
        const signal = fetch.mock.lastCall?.[1].signal;
        expect(signal?.aborted).toBe(false);
        if (how === "close") await user.keyboard("{Escape}");
        else if (how === "unmount") unmount();
        else if (how === "revision") {
          pending.origin = "https://other.example.com";
          act(() => {
            changed(chat.engineKey, [RpcMethod.VAULT_REQUESTS_GET]);
          });
          await waitFor(
            () => {
              expect(signal?.aborted).toBe(true);
            },
            { timeout: 4000 },
          );
        } else {
          const name = {
            cancel: "Cancel request",
            back: "Back to suggested account",
            manual: "Enter manually",
          }[how];
          await user.click(panel.getByRole("button", { name: name ?? "" }));
        }
        expect(signal?.aborted).toBe(true);
        await act(async () => {
          for (const resolve of late)
            resolve(Response.json({ items: [live], unavailable: false }));
          await Promise.resolve();
        });
        expect(posts).toEqual([
          lookedUp,
          ...(how === "cancel" ? [{ id: request.id, action: "cancel" }] : []),
        ]);
      },
    );
  });

  it("does not substitute manual entry or a different item for a named item", async () => {
    const { posts } = serve({
      ...request,
      item_id: item.id,
      items: [
        item,
        login,
        dashlane,
        { ...item, id: "other", name: "Unrelated" },
      ],
    });
    render(<SecretRequest {...chat} />);
    const { user, panel, submit } = await review();
    expect(panel.queryByLabelText(field.label)).toBeNull();
    expect(panel.queryByRole("button", { name: otherSites })).toBeNull();
    expect(submit).toHaveAccessibleName("Submit once");
    expect(submit).toBeDisabled();
    const source = panel.getByRole("combobox", { name: "Fill from" });
    await openOptions(user, source);
    expect(screen.queryByRole("option", { name: "Enter manually" })).toBeNull();
    expect(
      screen.queryByRole("option", { name: /Unrelated|1Password|Dashlane/ }),
    ).toBeNull();
    await pickOption(user, source, `${item.name} (Recommended)`);
    expect(submit).toBeEnabled();
    expect(posts).toEqual([]);
    await user.click(panel.getByRole("button", { name: "Cancel request" }));
    expect(posts).toEqual([{ id: request.id, action: "cancel" }]);
  });

  it("rejects a preselected live ID even when the requested Dashlane login matches", async () => {
    const { posts } = serve({
      ...request,
      item_id: dashlane.id,
      items: [dashlane],
    });
    render(<SecretRequest {...chat} />);
    const { panel, submit } = await review();
    expect(panel.getByRole("alert")).toHaveTextContent(
      "Vault item unavailable",
    );
    expect(panel.queryByRole("combobox")).toBeNull();
    expect(panel.queryByLabelText(field.label)).toBeNull();
    expect(submit).toBeDisabled();
    expect(posts).toEqual([]);
  });

  it("does not use a replacement revision of the selected account", async () => {
    const personal = { ...item, id: "personal", name: "Personal account" };
    const pending = { ...request, items: [item, personal] };
    const { posts } = serve(pending);
    render(<SecretRequest {...chat} />);
    const { user, panel, submit } = await review();
    const source = panel.getByRole("combobox", { name: "Fill from" });
    await pickOption(user, source, personal.name);
    expect(submit).toHaveAccessibleDescription(
      `${request.origin} ${personal.name}`,
    );
    pending.items = [item, { ...personal, id: "updated" }];
    await user.click(submit);
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(posts).toEqual([]);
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
    const code = panel.getByLabelText("Code");
    expect(code).toHaveAttribute("inputmode", "numeric");
    await user.type(code, "123456");
    await user.keyboard("{Escape}");
    expect(code).toHaveValue("");
    expect(posts).toEqual([]);
    await user.click(await screen.findByRole("button", { name: "Open form" }));
    const next = await review();
    expect(next.panel.getByLabelText("Code")).toHaveValue("");
    await next.user.type(next.panel.getByLabelText("Code"), "654321");
    await next.user.click(next.submit);
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(screen.queryByRole("button", { name: "Open form" })).toBeNull();
    expect(posts).toEqual([
      { id: request.id, action: "submit", values: { code: "654321" } },
    ]);
  });

  it("offers an HTTP login destination, but none that isn't an exact site", async () => {
    openOverHttp();
    const pending = { ...request, origin: "http://accounts.example.com/" };
    const { posts } = serve(pending);
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    render(<SecretRequest {...chat} />);
    await act(() => vi.advanceTimersByTimeAsync(0));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.queryByRole("button", { name: "Open form" })).toBeNull();
    pending.origin = "http://accounts.example.com";
    await nextChange();
    expect(screen.getByLabelText(field.label)).toBeVisible();
    expect(screen.getByRole("dialog")).toHaveTextContent(pending.origin);
    expect(posts).toEqual([]);
  });

  it("invalidates an open review when the destination changes or access is revoked", async () => {
    const pending = { ...request, allow_save: true };
    const { posts, fetch } = serve(pending);
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    render(<SecretRequest {...chat} />);
    await act(() => vi.advanceTimersByTimeAsync(0));
    const input = screen.getByLabelText(field.label);
    fireEvent.change(input, { target: { value: "discard" } });
    fireEvent.click(screen.getByRole("checkbox"));
    pending.origin = "https://accounts.example.com";
    await nextChange();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(input).toHaveValue("");
    fireEvent.click(screen.getByRole("button", { name: "Open form" }));
    const next = screen.getByLabelText(field.label);
    expect(next).toHaveValue("");
    expect(screen.getByRole("checkbox")).not.toBeChecked();
    expect(
      screen.getByRole("button", { name: "Submit to site" }),
    ).toHaveAccessibleDescription(pending.origin);
    fireEvent.change(next, { target: { value: "discard" } });
    fetch.mockResolvedValueOnce(new Response(null, { status: 401 }));
    await nextChange();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.queryByRole("button", { name: "Open form" })).toBeNull();
    expect(next).toHaveValue("");
    expect(posts).toEqual([]);
  });

  it.each(["id", "origin"] as const)(
    "discards private input if the reviewed form’s %s changes before submission",
    async (key) => {
      const current = { ...request };
      const { posts } = serve(current);
      render(<SecretRequest {...chat} />);
      const { user, panel, submit } = await review();
      const input = panel.getByLabelText(field.label);
      await user.type(input, "discard");
      current[key] = key === "id" ? "next" : "https://other.example.com";
      await user.click(submit);
      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      expect(input).toHaveValue("");
      expect(posts).toEqual([]);
    },
  );

  it("never echoes errors or submits after leaving the chat during a recheck", async () => {
    const current = { ...request, allow_save: true };
    const { posts, fetch } = serve(current);
    const view = render(<SecretRequest {...chat} />);
    const { user, panel, submit } = await review();
    const input = panel.getByLabelText(field.label);
    await user.type(input, "discard");
    await user.click(
      panel.getByRole("button", { name: `Show ${field.label}` }),
    );
    await user.click(panel.getByRole("checkbox"));
    fetch.mockRejectedValueOnce(new Error("sensitive error"));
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
    const pending = Promise.resolve(Response.json({ requests: [current] }));
    fetch.mockReturnValueOnce(pending);
    fireEvent.click(submit);
    const signal = fetch.mock.lastCall?.[1].signal;
    expect(signal?.aborted).toBe(false);
    view.unmount();
    expect(signal?.aborted).toBe(true);
    await act(async () => {
      await pending;
    });
    expect(posts).toEqual([]);
  });
});
