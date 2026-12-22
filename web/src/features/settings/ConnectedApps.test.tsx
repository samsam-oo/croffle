import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { ConnectedApps } from "./ConnectedApps";

/** Not a real key; only proves which device a request is from. */
const KEY = "fake-device-key-for-tests-only";
const BOT = 2;
const URL_TEXT = "https://engine.example.com/mcp";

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
  profile: { name: "Second", description: "", capabilities: [] as string[] },
  grants: [] as StoredGrant[],
  notes: [] as { id: number; title: string; body: string }[],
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
    case "permissions":
      engine.grants = engine.grants.map((entry) =>
        entry.id === body["id"]
          ? { ...entry, scopes: body["scopes"] as string[] }
          : entry,
      );
      break;
    case "disconnect":
      engine.grants = engine.grants.filter((entry) => entry.id !== body["id"]);
      engine.items = engine.items.filter(
        (entry) => entry.grant_id !== body["id"],
      );
      break;
    case "profile":
      engine.profile = {
        name: String(body["name"]),
        description: String(body["description"]),
        capabilities: body["capabilities"] as string[],
      };
      break;
    case "publish":
      if (found !== undefined) {
        found.status = "done";
        engine.notes.unshift({
          id: 90,
          title: String(body["title"]),
          body: found.text,
        });
      }
      break;
    case "reply":
      if (found !== undefined) found.status = "done";
      break;
    case "dismiss":
      if (found !== undefined) found.status = "declined";
      break;
  }
  return json(200, {
    url: engine.url,
    profile: engine.profile,
    grants: engine.grants,
    notes: engine.notes,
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

beforeEach(() => {
  engine.missing = false;
  engine.url = URL_TEXT;
  engine.profile = { name: "Second", description: "", capabilities: [] };
  engine.grants = [];
  engine.notes = [];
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

    await user.click(box("Ask the bot questions"));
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
    expect(box("Ask the bot questions")).not.toBeChecked();

    engine.refuse.set("permissions", { status: 409, error: "conflict" });
    await user.click(box("Ask the bot questions"));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Something changed first.",
    );
    expect(box("Ask the bot questions")).not.toBeChecked();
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

  it("shares information only on request, keeping a refused title", async () => {
    const long = `Opening hours ${"and more ".repeat(100)}end`;
    engine.grants = [grant(1, "Desk app", [])];
    engine.items = [item(13, "information", long)];
    engine.refuse.set("publish", { status: 400, error: "invalid" });
    const user = userEvent.setup();
    show();
    expect(await screen.findByText(/^Opening hours/u)).not.toHaveTextContent(
      /end$/u,
    );
    await user.click(screen.getByRole("button", { name: "Save as note" }));
    // What is about to be shared shows whole.
    expect(screen.getByText(/^Opening hours/u)).toHaveTextContent(/end$/u);

    const title = screen.getByLabelText("Note title");
    await user.type(title, "Hours");
    await user.click(screen.getByRole("button", { name: "Share note" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The engine refused this.",
    );
    expect(title).toHaveValue("Hours");

    await user.click(screen.getByRole("button", { name: "Share note" }));
    expect(
      await screen.findByRole("button", { name: "Remove Hours" }),
    ).toBeInTheDocument();
    expect(sent("publish")).toHaveLength(2);
  });
});

describe("what apps see", () => {
  it("counts bytes, sends one capability per line, and closes with Escape", async () => {
    const user = userEvent.setup();
    show();
    const edit = await screen.findByRole("button", { name: "Edit profile" });
    await user.click(edit);
    const name = screen.getByLabelText("Name");
    const save = screen.getByRole("button", { name: "Save profile" });

    // 22 characters, but 66 bytes.
    await user.clear(name);
    await user.click(name);
    await user.paste("가".repeat(22));
    expect(name).toBeInvalid();
    expect(save).toBeDisabled();

    await user.clear(name);
    await user.type(name, "Desk");
    await user.type(
      screen.getByLabelText("Capabilities"),
      " Travel {Enter}{Enter}Rooms",
    );
    await user.click(save);
    await waitFor(() => {
      expect(sent("profile")).toEqual([
        { name: "Desk", description: "", capabilities: ["Travel", "Rooms"] },
      ]);
    });
    expect(
      await screen.findByText("Capabilities: Travel, Rooms"),
    ).toBeInTheDocument();
    await waitFor(() => {
      expect(edit).toHaveFocus();
    });

    await user.click(edit);
    await user.type(screen.getByLabelText("Name"), " two{Escape}");
    expect(screen.queryByLabelText("Name")).not.toBeInTheDocument();
    expect(sent("profile")).toHaveLength(1);
  });
});
