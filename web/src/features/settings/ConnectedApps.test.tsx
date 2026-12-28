import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useSyncExternalStore } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { SettingsJumpContext, type SettingsTarget } from "../../ui";
import {
  APP_INBOX_ID,
  BOT_PANELS,
  botPanelHref,
  botPanelRoute,
  CONNECTED_APPS_ID,
} from "./botPanels";
import { ConnectedApps } from "./ConnectedApps";

/** Not a real key; only proves which device a request is from. */
const KEY = "fake-device-key-for-tests-only";
const BOT = 2;
const URL_TEXT = "https://engine.example.com/mcp";
const KNOWLEDGE = "Search the bot's memory and knowledge documents";
const CHAT = "Chat with the bot, with full access";

type Body = Record<string, unknown>;

interface StoredGrant {
  id: number;
  client_name: string;
  scopes: string[];
  allowed_scopes: string[];
  last_used_ms: number | null;
}

interface StoredItem {
  id: number;
  grant_id: number;
  kind: string;
  text: string;
  reply_to: number | null;
  status: string;
  created_ms: number;
}

/** An in-memory engine for `/api/connect`. */
const engine = {
  missing: false,
  url: URL_TEXT as string | null,
  grants: [] as StoredGrant[],
  items: [] as StoredItem[],
  /** Refusals by op, each used once. */
  refuse: new Map<string, { status: number; error: string }>(),
  /** Settled before an op is answered. */
  hold: new Map<string, Promise<void>>(),
  sent: [] as Body[],
};

function json(status: number, value: unknown): Response {
  return new Response(JSON.stringify(value), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function grant(id: number, name: string, scopes: string[]): StoredGrant {
  return {
    id,
    client_name: name,
    scopes,
    allowed_scopes: scopes,
    last_used_ms: null,
  };
}

function item(id: number, kind: string, text: string): StoredItem {
  return {
    id,
    grant_id: 1,
    kind,
    text,
    reply_to: null,
    status: "pending",
    created_ms: 1_700_000_000_000,
  };
}

async function handle(path: string, init: RequestInit): Promise<Response> {
  if (new Headers(init.headers).get("Authorization") !== `Bearer ${KEY}`) {
    return json(401, { error: "unauthorized" });
  }
  if (path !== "/api/connect" || engine.missing) {
    return json(404, { error: "not_found" });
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
  const found = engine.items.find((entry) => entry.id === body["id"]);
  switch (op) {
    case "get":
    case "send":
      break;
    case "permissions": {
      const scopes = body["scopes"] as string[];
      const now = engine.grants.find((entry) => entry.id === body["id"]);
      const silently = (scope: string, flag: string) =>
        scopes.includes(scope) &&
        now?.scopes.includes(scope) !== true &&
        body[flag] !== true;
      if (
        silently("knowledge:read", "enable_knowledge") ||
        silently("questions:ask", "enable_chat")
      ) {
        return json(400, { error: "invalid" });
      }
      engine.grants = engine.grants.map((entry) =>
        entry.id === body["id"] ? { ...entry, scopes } : entry,
      );
      break;
    }
    case "disconnect":
      engine.grants = engine.grants.filter((entry) => entry.id !== body["id"]);
      engine.items = engine.items.filter(
        (entry) => entry.grant_id !== body["id"],
      );
      break;
    case "reply":
      if (found !== undefined) found.status = "done";
      break;
    case "dismiss":
      if (found !== undefined) found.status = "declined";
      break;
    default:
      return json(400, { error: "invalid" });
  }
  return json(200, {
    url: engine.url,
    grants: engine.grants,
    items: engine.items,
  });
}

/** The requests sent for `op` and this bot, in order, without those two. */
function sent(op: string): Body[] {
  return engine.sent
    .filter((body) => body["op"] === op && body["bot_id"] === BOT)
    .map((body) =>
      Object.fromEntries(
        Object.entries(body).filter(
          ([field]) => field !== "op" && field !== "bot_id",
        ),
      ),
    );
}

function show() {
  return render(<ConnectedApps engineKey={KEY} botId={BOT} />);
}

/**
 * Shows the page as Settings does after a jump to the part `id`; `go` moves
 * the address to another part, and `jump` hears of the links pressed.
 */
function showAt(id: string | null) {
  const jump = vi.fn<(id: string) => void>();
  const listeners = new Set<() => void>();
  let target: SettingsTarget | null = id === null ? null : { id };
  const subscribe = (listener: () => void) => {
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  };
  function Page() {
    const current = useSyncExternalStore(subscribe, () => target);
    return (
      <SettingsJumpContext
        value={{ target: current, jump, name: () => undefined }}
      >
        <ConnectedApps engineKey={KEY} botId={BOT} />
      </SettingsJumpContext>
    );
  }
  render(<Page />);
  return {
    jump,
    go: (next: SettingsTarget) => {
      act(() => {
        target = next;
        for (const notify of listeners) {
          notify();
        }
      });
    },
  };
}

/** The element a jump to the part `id` reveals, once there is one. */
async function revealed(id: string): Promise<HTMLElement> {
  return waitFor(() => {
    const element = document.getElementById(id);
    if (element === null) {
      throw new Error(`Nothing to reveal for ${id}.`);
    }
    expect(element).not.toHaveAttribute("aria-busy");
    return element;
  });
}

beforeEach(() => {
  engine.missing = false;
  engine.url = URL_TEXT;
  engine.grants = [];
  engine.items = [];
  engine.refuse = new Map();
  engine.hold = new Map();
  engine.sent = [];
  vi.stubGlobal(
    "fetch",
    vi.fn((path: string, init: RequestInit) => handle(path, init)),
  );
});

describe("connected apps of a bot", () => {
  it("shows the URL only where the engine can serve it", async () => {
    const { unmount } = show();
    expect(await screen.findByText(URL_TEXT)).toBeInTheDocument();
    unmount();

    engine.url = null;
    show();
    expect(
      await screen.findByText("Open croffle over https:// to connect an app."),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Copy URL" }),
    ).not.toBeInTheDocument();
  });

  it("adds nothing to the page on an engine without connected apps", async () => {
    engine.missing = true;
    const { container } = show();
    await waitFor(() => {
      expect(container).toBeEmptyDOMElement();
    });
  });

  it("shows an app without permissions as reading only the bot's name", async () => {
    engine.grants = [grant(1, "Desk app", [])];
    const user = userEvent.setup();
    show();
    await user.click(
      await screen.findByRole("button", { name: "Manage Desk app" }),
    );
    expect(
      screen.getByText(/^The app can always read the bot's name\./u),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("group", { name: "Permissions of Desk app" }),
    ).not.toBeInTheDocument();
    expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Disconnect app" }),
    ).toBeInTheDocument();
  });

  it("saves quick permission changes in order and takes back a refused one", async () => {
    engine.grants = [
      grant(1, "Desk app", ["messages:read", "questions:ask", "tasks:read"]),
    ];
    let release: () => void = () => undefined;
    engine.hold.set(
      "permissions",
      new Promise((resolve) => {
        release = resolve;
      }),
    );
    const user = userEvent.setup();
    show();
    await user.click(
      await screen.findByRole("button", { name: "Manage Desk app" }),
    );
    const permissions = screen.getByRole("group", {
      name: "Permissions of Desk app",
    });
    const box = (name: string) =>
      within(permissions).getByRole("checkbox", { name });

    await user.click(box(CHAT));
    await user.click(box("Read the messages you send it"));
    release();
    await waitFor(() => {
      expect(sent("permissions")).toEqual([
        { id: 1, scopes: ["messages:read", "tasks:read"] },
        { id: 1, scopes: ["tasks:read"] },
      ]);
    });
    await waitFor(() => {
      expect(engine.grants[0]?.scopes).toEqual(["tasks:read"]);
    });
    expect(box(CHAT)).not.toBeChecked();

    engine.refuse.set("permissions", { status: 409, error: "conflict" });
    await user.click(box(CHAT));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Something changed first.",
    );
    expect(box(CHAT)).not.toBeChecked();
  });

  it("turns full chat on only by its own box, offered first", async () => {
    engine.grants = [
      {
        ...grant(1, "Desk app", ["messages:read", "questions:ask"]),
        scopes: ["messages:read"],
      },
    ];
    const user = userEvent.setup();
    show();
    await user.click(
      await screen.findByRole("button", { name: "Manage Desk app" }),
    );
    expect(screen.getByText(/^Chat off/u)).toBeInTheDocument();
    const [chat, messages] = within(
      screen.getByRole("group", { name: "Permissions of Desk app" }),
    ).getAllByRole("checkbox");
    if (chat === undefined || messages === undefined) {
      throw new Error("expected both permissions");
    }
    expect(chat).toHaveAccessibleName(CHAT);
    expect(chat).not.toBeChecked();
    expect(chat).toHaveAccessibleDescription(
      /Auto runs actions without asking.*Private data may reach the app/u,
    );

    await user.click(messages);
    await user.click(chat);
    await user.click(messages);
    await user.click(chat);
    await waitFor(() => {
      expect(sent("permissions")).toEqual([
        { id: 1, scopes: [] },
        { id: 1, scopes: ["questions:ask"], enable_chat: true },
        { id: 1, scopes: ["messages:read", "questions:ask"] },
        { id: 1, scopes: ["messages:read"] },
      ]);
    });
    await waitFor(() => {
      expect(engine.grants[0]?.scopes).toEqual(["messages:read"]);
    });
  });

  it("says to reconnect where chat was never allowed", async () => {
    engine.grants = [grant(1, "Desk app", ["messages:read"])];
    const user = userEvent.setup();
    show();
    await user.click(
      await screen.findByRole("button", { name: "Manage Desk app" }),
    );
    expect(screen.getByText(/^Chat not allowed/u)).toBeInTheDocument();
    expect(screen.getByText(/reconnect the app/u)).toBeInTheDocument();
    expect(
      screen.queryByRole("checkbox", { name: CHAT }),
    ).not.toBeInTheDocument();
  });

  it("turns knowledge on only by its own box, saying what that gives away", async () => {
    engine.grants = [
      {
        ...grant(1, "Desk app", ["questions:ask", "knowledge:read"]),
        scopes: ["questions:ask"],
      },
      grant(2, "Phone app", ["questions:ask"]),
    ];
    const user = userEvent.setup();
    show();
    const manage = await screen.findByRole("button", {
      name: "Manage Desk app",
    });
    // Only on the first app: the other never asked for it.
    expect(screen.getByText(/knowledge search/u)).toHaveTextContent(
      /knowledge search off$/u,
    );

    await user.click(manage);
    const knowledge = screen.getByRole("checkbox", { name: KNOWLEDGE });
    const ask = screen.getByRole("checkbox", { name: CHAT });
    expect(knowledge).not.toBeChecked();
    expect(knowledge).toHaveAccessibleDescription(
      /Private data may reach the app.*doesn't limit chat/u,
    );

    await user.click(knowledge);
    expect(
      await screen.findByText(/knowledge search on$/u),
    ).toBeInTheDocument();
    // Changing another one keeps it on without turning it on again.
    await user.click(ask);
    await user.click(knowledge);
    await waitFor(() => {
      expect(sent("permissions")).toEqual([
        {
          id: 1,
          scopes: ["questions:ask", "knowledge:read"],
          enable_knowledge: true,
        },
        { id: 1, scopes: ["knowledge:read"] },
        { id: 1, scopes: [] },
      ]);
    });
  });

  it("never turns knowledge back on from an outdated page", async () => {
    engine.grants = [
      grant(1, "Desk app", ["questions:ask", "knowledge:read", "tasks:read"]),
    ];
    const user = userEvent.setup();
    show();
    await user.click(
      await screen.findByRole("button", { name: "Manage Desk app" }),
    );
    const knowledge = screen.getByRole("checkbox", { name: KNOWLEDGE });
    const ask = screen.getByRole("checkbox", { name: CHAT });
    expect(knowledge).toBeChecked();

    // Turned off elsewhere, such as by an update.
    engine.grants = engine.grants.map((entry) => ({
      ...entry,
      scopes: ["questions:ask", "tasks:read"],
    }));
    await user.click(ask);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "These permissions were out of date",
    );
    expect(sent("permissions")).toEqual([
      { id: 1, scopes: ["knowledge:read", "tasks:read"] },
    ]);
    expect(knowledge).not.toBeChecked();
    expect(ask).toBeChecked();

    // The same change now goes through, and leaves it off.
    await user.click(ask);
    await waitFor(() => {
      expect(engine.grants[0]?.scopes).toEqual(["tasks:read"]);
    });
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("tells apps with one name apart and asks before disconnecting", async () => {
    engine.grants = [grant(4, "Desk app", []), grant(3, "Desk app", [])];
    const user = userEvent.setup();
    show();
    await user.click(
      await screen.findByRole("button", { name: "Manage Desk app (2)" }),
    );
    await user.click(screen.getByRole("button", { name: "Disconnect app" }));
    expect(screen.getByRole("button", { name: "Keep" })).toHaveFocus();
    expect(sent("disconnect")).toEqual([]);

    await user.click(screen.getByRole("button", { name: "Disconnect" }));
    expect(
      await screen.findByRole("button", { name: "Manage Desk app" }),
    ).toBeInTheDocument();
    expect(sent("disconnect")).toEqual([{ id: 3 }]);
    await waitFor(() => {
      expect(
        screen.getByRole("button", { name: "Refresh connected apps" }),
      ).toHaveFocus();
    });
  });
});

describe("the app inbox", () => {
  it("offers an answer only where the app may read it", async () => {
    engine.grants = [grant(1, "Desk app", ["messages:read"])];
    engine.items = [
      item(12, "task", "Book a room"),
      item(11, "message", "Hello"),
    ];
    const user = userEvent.setup();
    show();
    const task = await screen.findByRole("listitem", {
      name: "Task request from Desk app",
    });
    const message = screen.getByRole("listitem", {
      name: "Message from Desk app",
    });
    expect(
      within(task).queryByRole("button", { name: "Reply" }),
    ).not.toBeInTheDocument();
    expect(within(task).getByText(/You cannot reply/u)).toBeInTheDocument();

    await user.click(within(task).getByRole("button", { name: "Decline" }));
    expect(await within(task).findByText("Declined")).toBeInTheDocument();
    await waitFor(() => {
      expect(task).toHaveFocus();
    });

    await user.click(within(message).getByRole("button", { name: "Reply" }));
    await user.type(screen.getByLabelText("Reply to Desk app"), "Hi");
    await user.click(screen.getByRole("button", { name: "Send reply" }));
    expect(await within(message).findByText("Done")).toBeInTheDocument();
    expect(sent("reply")).toEqual([{ id: 11, text: "Hi" }]);
  });

  it("gives a task its result with the tasks permission alone", async () => {
    engine.grants = [grant(1, "Desk app", ["tasks:read"])];
    engine.items = [
      item(12, "task", "Book a room"),
      item(11, "message", "Hello"),
    ];
    const user = userEvent.setup();
    show();
    // The message has no reply button: the only one is the task's.
    await user.click(await screen.findByRole("button", { name: "Reply" }));
    await user.type(screen.getByLabelText("Result for Desk app"), "Room 4");
    await user.click(screen.getByRole("button", { name: "Send result" }));
    await waitFor(() => {
      expect(sent("reply")).toEqual([{ id: 12, text: "Room 4" }]);
    });
  });

  it("shows information to read and dismiss, never to answer", async () => {
    const long = `Opening hours ${"and more ".repeat(100)}end`;
    // Allowed to read replies: information gets none all the same.
    engine.grants = [grant(1, "Desk app", ["messages:read", "tasks:read"])];
    engine.items = [
      item(14, "information", long),
      // Handled in an earlier version; it stays so.
      { ...item(13, "information", "Closed on Monday"), status: "done" },
    ];
    const user = userEvent.setup();
    show();
    const [information, handled] = await screen.findAllByRole("listitem", {
      name: "Information from Desk app",
    });
    if (information === undefined || handled === undefined) {
      throw new Error("expected both pieces of information");
    }
    expect(handled).toHaveTextContent("Closed on Monday");
    expect(within(handled).getByText("Done")).toBeInTheDocument();
    expect(within(handled).queryByRole("button")).not.toBeInTheDocument();

    expect(
      within(information)
        .getAllByRole("button")
        .map((button) => button.textContent),
    ).toEqual(["Show all", "Dismiss"]);
    expect(
      within(information).queryByText(/You cannot reply/u),
    ).not.toBeInTheDocument();
    const text = within(information).getByText(/^Opening hours/u);
    expect(text).not.toHaveTextContent(/end$/u);
    await user.click(
      within(information).getByRole("button", { name: "Show all" }),
    );
    expect(text).toHaveTextContent(/end$/u);

    await user.click(
      within(information).getByRole("button", { name: "Dismiss" }),
    );
    expect(
      await within(information).findByText("Dismissed"),
    ).toBeInTheDocument();
    expect(sent("dismiss")).toEqual([{ id: 14 }]);
    expect(
      within(information).queryByRole("button", { name: "Dismiss" }),
    ).not.toBeInTheDocument();
    await waitFor(() => {
      expect(information).toHaveFocus();
    });
  });

  it("counts bytes, keeps a refused reply, and closes with Escape", async () => {
    engine.grants = [grant(1, "Desk app", ["messages:read"])];
    engine.items = [item(11, "message", "Hello")];
    engine.refuse.set("reply", { status: 400, error: "invalid" });
    const user = userEvent.setup();
    show();
    const opener = await screen.findByRole("button", { name: "Reply" });
    await user.click(opener);
    const reply = screen.getByLabelText("Reply to Desk app");
    const submit = screen.getByRole("button", { name: "Send reply" });

    // 2731 characters, but 8193 bytes.
    await user.click(reply);
    await user.paste("가".repeat(2731));
    expect(reply).toBeInvalid();
    expect(submit).toBeDisabled();

    await user.clear(reply);
    await user.type(reply, "Hi");
    await user.click(submit);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The engine refused this.",
    );
    expect(reply).toHaveValue("Hi");

    await user.type(reply, "{Escape}");
    expect(
      screen.queryByLabelText("Reply to Desk app"),
    ).not.toBeInTheDocument();
    expect(opener).toHaveFocus();
    expect(sent("reply")).toHaveLength(1);
  });
});

describe("a link to a part of the connected apps", () => {
  it("leads to the apps and to their inbox", async () => {
    engine.grants = [grant(1, "Desk app", ["messages:write"])];
    engine.items = [item(5, "message", "Lunch at noon?")];
    const { go } = showAt(CONNECTED_APPS_ID);
    const manage = await screen.findByRole("button", {
      name: "Manage Desk app",
    });
    expect(await revealed(CONNECTED_APPS_ID)).toContainElement(manage);

    go({ id: APP_INBOX_ID });
    expect(await revealed(APP_INBOX_ID)).toHaveTextContent("Lunch at noon?");
  });

  it("says why the inbox is empty with no app connected, only when opened", async () => {
    const { go } = showAt(null);
    await screen.findByText("No apps connected to this bot.");
    expect(document.getElementById(APP_INBOX_ID)).toBeNull();

    go({ id: APP_INBOX_ID });
    const inbox = await revealed(APP_INBOX_ID);
    expect(inbox).toBe(screen.getByRole("region", { name: "App inbox" }));
    expect(inbox).toHaveTextContent(
      "Nothing here while no app is connected to this bot.",
    );
  });

  it("leads to the failed load instead of the inbox, which a retry then shows", async () => {
    engine.grants = [grant(1, "Desk app", ["messages:write"])];
    engine.refuse.set("get", { status: 500, error: "internal" });
    const user = userEvent.setup();
    showAt(APP_INBOX_ID);
    const problem = await revealed(APP_INBOX_ID);
    expect(within(problem).getByRole("alert")).toHaveTextContent(
      "Could not load the connected apps.",
    );

    await user.click(
      within(problem).getByRole("button", {
        name: "Retry loading the connected apps",
      }),
    );
    const inbox = await screen.findByRole("region", { name: "App inbox" });
    expect(document.querySelectorAll(`#${APP_INBOX_ID}`)).toHaveLength(1);
    expect(await revealed(APP_INBOX_ID)).toBe(inbox);
  });

  it.each([CONNECTED_APPS_ID, APP_INBOX_ID])(
    "says at %s that the engine has no connected apps",
    async (id) => {
      engine.missing = true;
      showAt(id);
      await screen.findByText(
        "Connected apps are not available on this engine.",
      );
      expect(await revealed(id)).toBe(
        screen.getByRole("region", { name: "Connected apps" }),
      );
    },
  );

  it("is beside each part, and leaves a press with Ctrl to the browser", async () => {
    engine.grants = [grant(1, "Desk app", ["messages:write"])];
    const user = userEvent.setup();
    const { jump } = showAt(null);
    const inbox = await screen.findByRole("link", {
      name: "Link to App inbox",
    });
    const apps = screen.getByRole("link", { name: "Link to Connected apps" });
    expect(apps).toHaveAttribute(
      "href",
      `/settings/bot-settings/${String(BOT)}/connected-apps`,
    );
    expect(inbox).toHaveAttribute(
      "href",
      `/settings/bot-settings/${String(BOT)}/app-inbox`,
    );

    const left: boolean[] = [];
    const follow = (event: MouseEvent) => {
      left.push(!event.defaultPrevented);
      // jsdom cannot open pages.
      event.preventDefault();
    };
    document.addEventListener("click", follow);
    try {
      await user.click(inbox);
      expect(jump.mock.calls).toEqual([[APP_INBOX_ID]]);
      await user.keyboard("{Control>}");
      await user.click(apps);
      await user.keyboard("{/Control}");
      expect(jump).toHaveBeenCalledTimes(1);
      expect(left).toEqual([false, true]);
    } finally {
      document.removeEventListener("click", follow);
    }
  });

  it("names every part once, and nothing else", () => {
    const routes = [...BOT_PANELS].map(([name, id]) => {
      expect(botPanelRoute(7, id)).toBe(`bot-settings/7/${name}`);
      return name;
    });
    expect(routes.toSorted()).toEqual([
      "app-inbox",
      "approvals",
      "asking",
      "channels",
      "connected-apps",
      "delete-bot",
      "learning",
      "model-order",
      "permissions",
    ]);
    expect(botPanelRoute(7, "channel-permissions")).toBe(
      "bot-settings/7/channels",
    );
    expect(botPanelRoute(7, "constructor")).toBeNull();
  });

  it("stays in the design preview in development, and carries no other fragment", () => {
    const link = "/settings/bot-settings/7/approvals";
    try {
      window.history.replaceState(null, "", "/settings#private");
      expect(botPanelHref(7, "approvals")).toBe(link);
      window.history.replaceState(null, "", "/settings#design-preview-app");
      expect(botPanelHref(7, "approvals")).toBe(`${link}#design-preview-app`);
      vi.stubEnv("DEV", false);
      expect(botPanelHref(7, "approvals")).toBe(link);
    } finally {
      vi.unstubAllEnvs();
      window.history.replaceState(null, "", "/");
    }
  });
});
