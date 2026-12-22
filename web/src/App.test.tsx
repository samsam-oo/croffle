import { create } from "@bufbuild/protobuf";
import {
  act,
  render,
  renderHook,
  screen,
  within,
} from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { StrictMode, useLayoutEffect } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import type {
  Bot,
  ChatRoom,
  ChatTree,
  Engine,
  TreeChange,
} from "./features/connection";
import { RequestError } from "./features/connection/http";
import { MESSAGES } from "./features/connection/client";
import { SCREEN } from "./features/screen/scopes";
import {
  messageUrl,
  navigate,
  useMessageCursor,
} from "./features/shell/navigation";
import { EventSchema } from "./generated/croffle/v1/envelope_pb";
import { useFixtureEngine } from "./preview/fixtures";

/** A controllable stand-in for the engine connection; everything rendered is real. */
const fake = vi.hoisted(() => {
  let current: Engine | null = null;
  const listeners = new Set<() => void>();
  return {
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    get: (): Engine => {
      if (current === null) throw new Error("fake engine not set");
      return current;
    },
    set: (engine: Engine) => {
      current = engine;
      listeners.forEach((listener) => {
        listener();
      });
    },
  };
});

vi.mock(import("./features/connection"), async (importOriginal) => {
  // The factory is hoisted above the static imports, so React is loaded here.
  const { useSyncExternalStore } = await import("react");
  return {
    ...(await importOriginal()),
    useEngine: () => useSyncExternalStore(fake.subscribe, fake.get),
  };
});

/** Not a real key; only used to prove the key never reaches the DOM. */
const FAKE_KEY = "fake-device-key-for-tests-only";
const LINK = "https://engine.example.com/#pair=<PAIRING_TOKEN>";

function makeEngine(patch: Partial<Engine> = {}): Engine {
  return {
    status: "online",
    error: null,
    deviceId: 7n,
    key: FAKE_KEY,
    bots: [
      { id: 1, name: "Research", sessionId: 11n },
      { id: 2, name: "Inbox", sessionId: 12n },
    ],
    nodes: [],
    devices: [
      {
        id: 7,
        kind: "device",
        paired_at: 1_767_225_600_000,
        last_ip: "192.0.2.7",
        client: "Firefox on Linux",
        last_connected_at: 1_767_229_200_000,
      },
      {
        id: 8,
        kind: "device",
        paired_at: 1_767_139_200_000,
        last_ip: null,
        client: null,
        last_connected_at: null,
      },
      {
        id: 9,
        kind: "node",
        paired_at: 1_767_052_800_000,
        last_ip: "2001:db8::9",
        client: null,
        last_connected_at: 1_767_190_000_000,
      },
    ],
    events: [],
    pair: vi.fn(),
    disconnect: vi.fn(),
    send: vi.fn(() => true),
    decide: vi.fn(),
    cancel: vi.fn(() => Promise.resolve(true)),
    grant: vi.fn(),
    revoke: vi.fn(),
    createBot: vi.fn(),
    refresh: vi.fn(),
    tree: TREE,
    changeTree: vi.fn(() => Promise.resolve(1)),
    ...patch,
  };
}

/** Applies an engine update the way the real hook would: a new snapshot. */
function update(patch: Partial<Engine>) {
  act(() => {
    fake.set({ ...fake.get(), ...patch });
  });
}

/** A direct chat of bot `botId`, unless `patch` says otherwise. */
function room(
  id: number,
  botId: number,
  title: string,
  patch: Partial<ChatRoom> = {},
): ChatRoom {
  return {
    id,
    botId,
    members: [],
    title,
    folderId: null,
    pinned: false,
    archived: false,
    activity: 0,
    ...patch,
  };
}

/** Research has a second chat besides the used General ones of each bot. */
const TREE: ChatTree = {
  folders: [],
  chats: [
    room(11, 1, "General", { activity: 3 }),
    room(21, 1, "Plans", { activity: 2 }),
    room(12, 2, "General", { activity: 1 }),
  ],
};

/** Every bot has only its General chat, which nobody used yet. */
const UNUSED_TREE: ChatTree = {
  folders: [],
  chats: [room(11, 1, "General"), room(12, 2, "General")],
};

/** A chat with several bots: Inbox, its lead, and Research. */
function teamRoom(
  id: number,
  title: string,
  patch: Partial<ChatRoom> = {},
): ChatRoom {
  return room(id, 2, title, { members: [2, 1], ...patch });
}

/** Two chats with the same bots beside them, one in a folder. */
const TEAM_TREE: ChatTree = {
  folders: [{ id: 7, title: "Weekly", archived: false }],
  chats: [
    ...TREE.chats,
    teamRoom(31, "Planning"),
    teamRoom(32, "Retro", { folderId: 7 }),
  ],
};

/** The chat explorer in the rail. */
function explorer() {
  return screen.getByRole("navigation", { name: "Chats" });
}

/** The row of the chat `title` with `owner`, its bots' names, lead first. */
function chatRow(owner: string, title: string) {
  return within(explorer()).getByRole("button", {
    name: new RegExp(`^${title},\\s*${owner}`),
  });
}

/** The message field of the open or new chat. */
function messageField() {
  return screen.getByRole("textbox", { name: "Message" });
}

/** The new chat, while it shows. */
function newChat() {
  return screen.queryByRole("region", { name: "New chat" });
}

/** Presses New chat over the list. */
async function startNew(user: UserEvent) {
  await user.click(
    within(explorer()).getByRole("button", { name: "New chat" }),
  );
}

/** The button naming who the new chat is to. */
function recipients(names: string) {
  return screen.getByRole("button", { name: `To ${names}` });
}

/** The list of who a new chat can be to, opened from its button. */
async function openRecipients(user: UserEvent, names: string) {
  await user.click(recipients(names));
  return within(screen.getByRole("group", { name: "Recipients" }));
}

/** Creates a bot `name` with the dialog that the button `trigger` opens. */
async function createBot(user: UserEvent, trigger: string, name: string) {
  await user.click(screen.getByRole("button", { name: trigger }));
  await user.type(
    screen.getByRole("textbox", { name: "Bot name" }),
    `${name}{Enter}`,
  );
}

/** The engine answers the last bot creation with its primary session. */
function botCreated(engine: Engine, sessionId: bigint) {
  const call = vi.mocked(engine.createBot).mock.lastCall;
  if (call === undefined) throw new Error("no bot was created");
  act(() => {
    call[1](sessionId);
  });
}

/** The engine lists `added` too, each with its unused General chat. */
function listBots(...added: readonly Bot[]) {
  const { bots, tree = TREE } = fake.get();
  update({
    bots: [...bots, ...added],
    tree: {
      ...tree,
      chats: [
        ...tree.chats,
        ...added.map((bot) => room(Number(bot.sessionId), bot.id, "General")),
      ],
    },
  });
}

/** A change to the tree that stays under way until `finish`. */
function pendingChange() {
  let resolve: (id: number) => void = () => undefined;
  const promise = new Promise<number>((done) => {
    resolve = done;
  });
  return {
    changeTree: vi.fn<(change: TreeChange) => Promise<number>>(() => promise),
    /** The engine's tree holds the new chat, then the change ends. */
    finish: async (tree: ChatTree, id: number) => {
      await act(async () => {
        fake.set({ ...fake.get(), tree });
        resolve(id);
        await promise;
      });
    },
  };
}

/** The explorer's rows marked as the open chat. */
function openRows() {
  return within(explorer()).queryAllByRole("button", { current: true });
}

/** Opens Settings on its Devices page, the one place that lists devices. */
async function openDevices(user: UserEvent) {
  await user.click(screen.getByRole("button", { name: "Settings" }));
  const dialog = await screen.findByRole("dialog", { name: "Settings" });
  await user.click(within(dialog).getByRole("button", { name: "Devices" }));
  return dialog;
}

/** No healthy state is announced: no badge, dot, or word for it. */
function expectQuietConnection() {
  expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();
  expect(screen.queryByText(/^(?:Online|Offline|Connecting)$/)).toBeNull();
}

beforeEach(() => {
  fake.set(makeEngine());
});

afterEach(() => {
  document.documentElement.classList.remove("dark");
  localStorage.clear();
});

describe("pairing", () => {
  it("pairs from the field with the trimmed input and clears the field", async () => {
    const user = userEvent.setup();
    const engine = makeEngine({ status: "unpaired" });
    fake.set(engine);
    render(<App />);

    expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();
    const field = screen.getByRole("textbox", {
      name: "Pairing link or token",
    });
    await user.type(field, `  ${LINK}  `);
    await user.click(screen.getByRole("button", { name: "Pair device" }));

    expect(engine.pair).toHaveBeenCalledExactlyOnceWith(LINK);
    expect(field).toHaveValue("");
  });

  it("asks for input instead of pairing with an empty field", async () => {
    const user = userEvent.setup();
    const engine = makeEngine({ status: "unpaired" });
    fake.set(engine);
    render(<App />);

    await user.click(screen.getByRole("button", { name: "Pair device" }));

    expect(screen.getByRole("alert")).toHaveTextContent(
      "Paste a pairing link or token first.",
    );
    expect(engine.pair).not.toHaveBeenCalled();
  });

  it("shows pairing progress and the engine's error", () => {
    fake.set(makeEngine({ status: "pairing" }));
    render(<App />);

    expect(
      screen.getByRole("textbox", { name: "Pairing link or token" }),
    ).toBeDisabled();
    expect(screen.getByRole("button", { name: "Pairing…" })).toBeDisabled();

    update({
      status: "unpaired",
      error: "This pairing link is invalid or expired.",
    });

    expect(screen.getByRole("alert")).toHaveTextContent(
      "This pairing link is invalid or expired.",
    );
    expect(
      screen.getByRole("textbox", { name: "Pairing link or token" }),
    ).toHaveAccessibleDescription(/invalid or expired/);
    expect(screen.getByRole("button", { name: "Pair device" })).toBeEnabled();
  });

  it("shows neither chats nor pairing while the stored key loads", () => {
    fake.set(makeEngine({ status: "connecting", key: "" }));
    render(<App />);

    expect(
      screen.getByRole("progressbar", { name: "Connecting" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("navigation", { name: "Chats" }),
    ).not.toBeInTheDocument();
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();

    update({ status: "unpaired" });
    expect(
      screen.getByRole("textbox", { name: "Pairing link or token" }),
    ).toBeInTheDocument();
  });

  it("redeems an opened pairing link once when no key is stored", () => {
    const engine = makeEngine({ status: "connecting" });
    vi.mocked(engine.pair).mockImplementation(() => {
      // Called from an effect that already runs inside act().
      fake.set({ ...fake.get(), status: "pairing" });
    });
    fake.set(engine);
    render(
      <StrictMode>
        <App pairingLink={LINK} />
      </StrictMode>,
    );

    // The stored key may still be loading: nothing happens yet.
    expect(engine.pair).not.toHaveBeenCalled();

    update({ status: "unpaired" });
    expect(engine.pair).toHaveBeenCalledExactlyOnceWith(LINK);

    update({ status: "online" });
    expect(engine.pair).toHaveBeenCalledOnce();
    expect(
      screen.queryByRole("region", { name: "Pairing link" }),
    ).not.toBeInTheDocument();
  });

  it("asks before an opened pairing link replaces a stored key", async () => {
    const user = userEvent.setup();
    const engine = makeEngine({ status: "connecting" });
    fake.set(engine);
    render(<App pairingLink={LINK} />);

    update({ status: "online" });
    const offer = screen.getByRole("region", { name: "Pairing link" });
    expect(offer).toHaveTextContent("already paired");
    expect(engine.pair).not.toHaveBeenCalled();

    await user.click(within(offer).getByRole("button", { name: "Pair again" }));

    expect(engine.pair).toHaveBeenCalledExactlyOnceWith(LINK);
    expect(offer).not.toBeInTheDocument();
  });

  it("ignores an opened pairing link when the user declines", async () => {
    const user = userEvent.setup();
    const engine = makeEngine({ status: "offline" });
    fake.set(engine);
    render(<App pairingLink={LINK} />);

    await user.click(screen.getByRole("button", { name: "Ignore" }));

    expect(
      screen.queryByRole("region", { name: "Pairing link" }),
    ).not.toBeInTheDocument();
    update({ status: "online" });
    expect(engine.pair).not.toHaveBeenCalled();
  });
});

describe("an app's connection request", () => {
  it("waits for pairing, then asks as the paired device until closed", async () => {
    const user = userEvent.setup();
    const asked: (string | null)[] = [];
    vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
      if (path === "/api/connect/consent") {
        asked.push(new Headers(init.headers).get("Authorization"));
        return Promise.resolve(
          new Response(JSON.stringify({ error: "conflict" }), { status: 409 }),
        );
      }
      return Promise.reject(new TypeError("offline"));
    });
    fake.set(makeEngine({ status: "connecting", key: "" }));
    render(<App connectRequest="fake-request" />);
    expect(screen.queryByRole("navigation", { name: "Chats" })).toBeNull();

    // Nothing is asked, or known about the app, without a device key.
    update({ status: "unpaired" });
    expect(
      screen.getByText(/An app wants to connect to one of your bots/),
    ).toBeInTheDocument();
    expect(asked).toEqual([]);

    update({ status: "online", key: FAKE_KEY });
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Start again from the app.",
    );
    expect(asked).toEqual([`Bearer ${FAKE_KEY}`]);

    await user.click(screen.getByRole("button", { name: "Open croffle" }));
    expect(explorer()).toBeInTheDocument();

    // Dropped for good: another device never sees it.
    update({ status: "unpaired", key: "" });
    update({ status: "online", key: "another-fake-key" });
    expect(explorer()).toBeInTheDocument();
    expect(asked).toHaveLength(1);
  });
});

describe("connection state", () => {
  it("shows a progress strip only while connecting or reconnecting", () => {
    fake.set(makeEngine({ status: "connecting" }));
    render(<App />);

    expect(
      screen.getByRole("progressbar", { name: "Connecting" }),
    ).not.toHaveAttribute("aria-valuenow");
    expect(
      screen.getByText("Connecting to the engine…", {
        selector: "[role=status]",
      }),
    ).toBeInTheDocument();
    expect(screen.queryByText("Online")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "New bot" })).toBeDisabled();

    // A routine loss of the engine: the strip says so, without an alert.
    update({ status: "offline", error: MESSAGES.unreachable });
    expect(
      screen.getByRole("progressbar", { name: "Reconnecting" }),
    ).toBeInTheDocument();
    expect(
      screen.getByText("Reconnecting to the engine…", {
        selector: "[role=status]",
      }),
    ).toBeInTheDocument();
    expect(screen.queryByText(MESSAGES.unreachable)).not.toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(explorer()).toBeInTheDocument();
    expect(
      screen.queryByRole("textbox", { name: "Pairing link or token" }),
    ).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "New bot" })).toBeDisabled();

    update({ status: "online", error: null });
    expectQuietConnection();
    expect(
      screen.queryByText(/to the engine…$/, { selector: "[role=status]" }),
    ).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "New bot" })).toBeEnabled();
  });

  it("keeps another error visible while reconnecting", () => {
    fake.set(makeEngine({ status: "offline", error: MESSAGES.limited }));
    render(<App />);

    expect(
      screen.getByRole("progressbar", { name: "Reconnecting" }),
    ).toBeInTheDocument();
    expect(screen.getByText(MESSAGES.limited)).toHaveAttribute(
      "role",
      "status",
    );
  });

  it("leaves the workspace for pairing when unpaired or revoked", () => {
    render(<App />);
    expectQuietConnection();

    update({ status: "unpaired", error: null });
    expectQuietConnection();
    expect(
      screen.queryByRole("navigation", { name: "Chats" }),
    ).not.toBeInTheDocument();
    expect(
      screen.getByRole("textbox", { name: "Pairing link or token" }),
    ).toBeInTheDocument();

    update({ status: "online" });
    update({ status: "unpaired", error: MESSAGES.unauthorized });
    expectQuietConnection();
    expect(screen.getByRole("alert")).toHaveTextContent(MESSAGES.unauthorized);
    expect(
      screen.getByRole("textbox", { name: "Pairing link or token" }),
    ).toBeInTheDocument();
  });

  it("reports engine errors while online", () => {
    fake.set(makeEngine({ error: "The engine refused the request." }));
    render(<App />);

    expectQuietConnection();
    expect(screen.getByRole("alert")).toHaveTextContent(
      "The engine refused the request.",
    );
  });

  it("never renders the device key", async () => {
    const user = userEvent.setup();
    render(<App />);

    await openDevices(user);

    expect(screen.getByRole("list", { name: "Paired devices" })).toBeVisible();
    expect(document.body.innerHTML).not.toContain(FAKE_KEY);
  });
});

describe("chat explorer", () => {
  it("opens the chat used last, keeps it, and switches to another bot's", async () => {
    const user = userEvent.setup();
    render(<App />);

    const general = chatRow("Research", "General");
    expect(general).toHaveAttribute("aria-current", "true");
    expect(messageField()).toBeEnabled();

    // Activity elsewhere never takes the place of the chat shown.
    update({
      tree: {
        ...TREE,
        chats: TREE.chats.map((chat) =>
          chat.id === 12 ? { ...chat, activity: 9 } : chat,
        ),
      },
    });
    expect(openRows()).toEqual([chatRow("Research", "General")]);
    expect(
      screen.getByRole("log", { name: "Conversation with Research" }),
    ).toBeInTheDocument();

    await user.click(chatRow("Inbox", "General"));
    expect(
      screen.getByRole("log", { name: "Conversation with Inbox" }),
    ).toBeInTheDocument();
    // The open chat is the one row marked current.
    expect(openRows()).toEqual([chatRow("Inbox", "General")]);
  });

  it("switches between one bot's chats, each on its own session and draft", async () => {
    const user = userEvent.setup();
    const engine = makeEngine({ tree: TREE });
    fake.set(engine);
    render(<App />);
    const field = () => screen.getByRole("textbox", { name: "Message" });

    await user.click(chatRow("Research", "Plans"));
    expect(chatRow("Research", "Plans")).toHaveAttribute(
      "aria-current",
      "true",
    );
    expect(chatRow("Research", "General")).not.toHaveAttribute("aria-current");
    expect(
      screen.getByRole("log", { name: "Conversation with Research" }),
    ).toBeInTheDocument();
    await user.type(field(), "for plans");

    await user.click(chatRow("Research", "General"));
    expect(field()).toHaveValue("");
    await user.type(field(), "hello{Enter}");
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(11n, "hello");

    await user.click(chatRow("Research", "Plans"));
    expect(field()).toHaveValue("for plans");

    // A refreshed tree keeps the open chat and its draft.
    update({
      tree: {
        ...TREE,
        chats: [...TREE.chats, room(22, 1, "Notes")],
      },
    });
    expect(chatRow("Research", "Plans")).toHaveAttribute(
      "aria-current",
      "true",
    );
    expect(chatRow("Research", "Notes")).toBeInTheDocument();
    expect(field()).toHaveValue("for plans");
    await user.clear(field());
    await user.type(field(), "next steps{Enter}");
    expect(engine.send).toHaveBeenLastCalledWith(21n, "next steps");
  });

  it("falls back to the chat used last when the open one goes away", async () => {
    const user = userEvent.setup();
    fake.set(makeEngine({ tree: TREE }));
    render(<App />);

    await user.click(chatRow("Research", "Plans"));
    update({
      tree: { ...TREE, chats: TREE.chats.filter((chat) => chat.id !== 21) },
    });

    expect(chatRow("Research", "General")).toHaveAttribute(
      "aria-current",
      "true",
    );
    expect(
      screen.getByRole("log", { name: "Conversation with Research" }),
    ).toBeInTheDocument();
  });

  it("opens each chat with the same bots on its own", async () => {
    const user = userEvent.setup();
    const engine = makeEngine({ tree: TEAM_TREE });
    fake.set(engine);
    render(<App />);

    const planning = chatRow("Inbox, Research", "Planning");
    await user.click(planning);
    expect(openRows()).toEqual([planning]);
    expect(
      within(screen.getByRole("main")).getByRole("heading", {
        name: "Planning",
      }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("log", { name: "Conversation in Planning" }),
    ).toBeInTheDocument();
    await user.type(
      screen.getByRole("textbox", { name: "Message" }),
      "hi all{Enter}",
    );
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(31n, "hi all");

    // The other waits in a folder, with its own history.
    const retro = chatRow("Inbox, Research", "Retro");
    await user.click(retro);
    expect(openRows()).toEqual([retro]);
    expect(
      within(screen.getByRole("main")).getByRole("heading", {
        name: "Retro",
      }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("log", { name: "Conversation in Retro" }),
    ).toBeInTheDocument();
    await user.type(
      screen.getByRole("textbox", { name: "Message" }),
      "how did it go?{Enter}",
    );
    expect(engine.send).toHaveBeenLastCalledWith(32n, "how did it go?");
  });

  it("opens a chat from its quick actions", async () => {
    const user = userEvent.setup();
    render(<App />);

    chatRow("Inbox", "General").focus();
    await user.keyboard("{Shift>}{F10}{/Shift}");
    await user.click(
      within(screen.getByRole("menu", { name: "Quick actions" })).getByRole(
        "menuitem",
        { name: "Open chat" },
      ),
    );

    expect(openRows()).toEqual([chatRow("Inbox", "General")]);
    expect(
      screen.getByRole("log", { name: "Conversation with Inbox" }),
    ).toBeInTheDocument();
  });

  it("creates a bot through the engine, then opens a new chat to it once listed", async () => {
    const user = userEvent.setup();
    const { changeTree } = pendingChange();
    const engine = makeEngine({ changeTree });
    fake.set(engine);
    render(<App />);
    await user.click(chatRow("Inbox", "General"));

    await user.click(
      within(explorer()).getByRole("button", { name: "New bot" }),
    );
    const dialog = screen.getByRole("dialog", { name: "New bot" });
    const field = within(dialog).getByRole("textbox", { name: "Bot name" });
    expect(field).toHaveFocus();

    await user.click(
      within(dialog).getByRole("button", { name: "Create bot" }),
    );
    expect(field).toHaveAccessibleDescription("Enter a name.");
    await user.type(field, "x".repeat(65));
    await user.keyboard("{Enter}");
    expect(field).toHaveAccessibleDescription("Use at most 64 characters.");
    expect(engine.createBot).not.toHaveBeenCalled();

    await user.clear(field);
    await user.type(field, "  Scout  {Enter}");

    expect(engine.createBot).toHaveBeenCalledExactlyOnceWith(
      "Scout",
      expect.any(Function),
    );
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    // Another device's bot leaves the open chat alone, even with this name,
    // both before the engine answers and after.
    listBots({ id: 3, name: "Scout", sessionId: 13n });
    expect(openRows()).toEqual([chatRow("Inbox", "General")]);
    botCreated(engine, 14n);
    listBots({ id: 5, name: "Scout", sessionId: 15n });
    expect(newChat()).not.toBeInTheDocument();
    expect(openRows()).toEqual([chatRow("Inbox", "General")]);

    listBots(
      { id: 4, name: "Scout", sessionId: 14n },
      { id: 6, name: "Atlas", sessionId: 16n },
    );
    expect(newChat()).toBeInTheDocument();
    expect(recipients("Scout (3)")).toBeInTheDocument();
    expect(messageField()).toHaveFocus();
    // Nothing is listed for the bot, nor made, before the first message.
    expect(openRows()).toEqual([]);
    expect(
      within(explorer()).queryByRole("button", { name: /Scout/ }),
    ).not.toBeInTheDocument();
    expect(changeTree).not.toHaveBeenCalled();

    await user.keyboard("hello{Enter}");
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({
      op: "chat",
      bot_id: 4,
      members: [],
      title: "New chat",
      folder_id: null,
    });
  });

  it("opens a new chat to a created bot the engine already lists", async () => {
    const user = userEvent.setup();
    const engine = makeEngine();
    fake.set(engine);
    render(<App />);

    await createBot(user, "New bot", "Scout");
    listBots(
      { id: 3, name: "Scout", sessionId: 13n },
      { id: 4, name: "Atlas", sessionId: 14n },
    );
    expect(newChat()).not.toBeInTheDocument();
    botCreated(engine, 13n);
    expect(recipients("Scout")).toBeInTheDocument();
    expect(messageField()).toHaveFocus();
    expect(engine.changeTree).not.toHaveBeenCalled();

    // Opened once: a later list leaves the chat opened since alone.
    await user.click(chatRow("Research", "Plans"));
    listBots({ id: 5, name: "Wren", sessionId: 15n });
    expect(newChat()).not.toBeInTheDocument();
    expect(openRows()).toEqual([chatRow("Research", "Plans")]);
  });

  it("offers a first bot when the engine has none", async () => {
    const user = userEvent.setup();
    const engine = makeEngine({ status: "connecting", bots: [] });
    fake.set(engine);
    render(<App />);

    // Connecting is said once, by the strip; the chat pane stays empty.
    expect(screen.getAllByText(/connecting/i)).toHaveLength(1);
    expect(screen.getByRole("main")).toBeEmptyDOMElement();

    update({ status: "online" });
    expect(
      screen.getByRole("heading", { name: "No bots yet" }),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Create a bot" }));
    await user.type(
      screen.getByRole("textbox", { name: "Bot name" }),
      "Helper{Enter}",
    );

    expect(engine.createBot).toHaveBeenCalledExactlyOnceWith(
      "Helper",
      expect.any(Function),
    );
  });

  it.each<[string, (engine: Engine) => void]>([
    [
      "listed after the engine answers",
      (engine) => {
        botCreated(engine, 32n);
        listBots({ id: 1, name: "Helper", sessionId: 31n });
        listBots({ id: 2, name: "Helper", sessionId: 32n });
      },
    ],
    [
      "listed before the engine answers",
      (engine) => {
        listBots(
          { id: 1, name: "Helper", sessionId: 31n },
          { id: 2, name: "Helper", sessionId: 32n },
        );
        botCreated(engine, 32n);
      },
    ],
  ])("opens a new chat to a first bot %s", async (_when, answer) => {
    const user = userEvent.setup();
    const { changeTree } = pendingChange();
    const engine = makeEngine({
      bots: [],
      tree: { folders: [], chats: [] },
      changeTree,
    });
    fake.set(engine);
    render(<App />);

    await createBot(user, "Create a bot", "Helper");
    // Another device's bot of the same name comes first in the list.
    answer(engine);
    expect(recipients("Helper (2)")).toBeInTheDocument();
    expect(messageField()).toHaveFocus();
    expect(changeTree).not.toHaveBeenCalled();

    await user.keyboard("hello{Enter}");
    expect(changeTree).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({ op: "chat", bot_id: 2, members: [] }),
    );
  });
});

describe("new chat", () => {
  it("shows instead of unused General chats and creates one chat on the first send", async () => {
    const user = userEvent.setup();
    const { changeTree, finish } = pendingChange();
    const engine = makeEngine({ tree: UNUSED_TREE, changeTree });
    fake.set(engine);
    render(<App />);

    expect(newChat()).toBeInTheDocument();
    expect(recipients("Research")).toBeEnabled();
    expect(screen.queryByRole("log")).not.toBeInTheDocument();
    expect(changeTree).not.toHaveBeenCalled();

    await user.type(messageField(), "hello{Enter}{Enter}");
    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({
      op: "chat",
      bot_id: 1,
      members: [],
      title: "New chat",
      folder_id: null,
    });
    expect(engine.send).not.toHaveBeenCalled();
    expect(messageField()).toHaveValue("hello");

    await finish(
      { ...UNUSED_TREE, chats: [...UNUSED_TREE.chats, room(40, 1, "hello")] },
      40,
    );
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(40n, "hello");
    expect(newChat()).not.toBeInTheDocument();
    expect(openRows()).toEqual([chatRow("Research", "hello")]);
    expect(messageField()).toHaveValue("");
    expect(messageField()).toHaveFocus();
  });

  it("keeps the message and who it is to when the chat cannot be created", async () => {
    const user = userEvent.setup();
    const changeTree = vi
      .fn<(change: TreeChange) => Promise<number>>()
      .mockRejectedValueOnce(new RequestError(0, "unavailable"))
      .mockResolvedValueOnce(40);
    const engine = makeEngine({ tree: UNUSED_TREE, changeTree });
    fake.set(engine);
    render(<App />);

    await user.click(
      (await openRecipients(user, "Research")).getByRole("button", {
        name: "Inbox",
      }),
    );
    await user.type(messageField(), "hello{Enter}");
    expect(await screen.findByRole("alert")).toHaveTextContent(/^Not sent\./);
    expect(messageField()).toHaveValue("hello");
    expect(recipients("Inbox")).toBeEnabled();
    expect(engine.send).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(changeTree).toHaveBeenLastCalledWith(
      expect.objectContaining({ op: "chat", bot_id: 2 }),
    );
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(40n, "hello");
  });

  it("keeps the chat it created open once the engine's tree replaces the first one", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    const { changeTree, finish } = pendingChange();
    const engine = makeEngine({ changeTree });
    fake.set(engine);
    render(<App />);

    await user.click(chatRow("Inbox", "General"));
    await user.click(screen.getByRole("button", { name: "Back to chats" }));
    await startNew(user);
    await user.type(messageField(), "hello{Enter}");
    // The read after the change failed: the client adds the chat as asked.
    await finish(
      { ...TREE, chats: [...TREE.chats, room(40, 2, "New chat")] },
      40,
    );
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(40n, "hello");
    expect(openRows()).toEqual([chatRow("Inbox", "New chat")]);
    const field = messageField();
    expect(field).toHaveFocus();

    // The engine's own tree goes on with the same conversation.
    update({
      tree: { ...TREE, chats: [...TREE.chats, room(40, 2, "hello")] },
    });
    expect(openRows()).toEqual([chatRow("Inbox", "hello")]);
    expect(messageField()).toBe(field);
    expect(field).toHaveFocus();

    // Gone or archived there, it never comes back.
    update({ tree: TREE });
    expect(openRows()).toEqual([chatRow("Research", "General")]);
    update({
      tree: {
        ...TREE,
        chats: [...TREE.chats, room(40, 2, "hello", { archived: true })],
      },
    });
    expect(openRows()).toEqual([chatRow("Research", "General")]);
  });

  it("leaves a refused message in the chat it created, not creating another", async () => {
    const user = userEvent.setup();
    const { changeTree, finish } = pendingChange();
    const send = vi.fn(() => true).mockReturnValueOnce(false);
    fake.set(makeEngine({ tree: UNUSED_TREE, changeTree, send }));
    render(<App />);

    await user.type(messageField(), "hello{Enter}");
    await finish(
      {
        ...UNUSED_TREE,
        chats: [...UNUSED_TREE.chats, room(40, 1, "New chat")],
      },
      40,
    );
    expect(openRows()).toEqual([chatRow("Research", "New chat")]);
    expect(messageField()).toHaveValue("hello");
    expect(messageField()).toHaveAccessibleDescription(/^Not sent\./);

    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(send).toHaveBeenCalledTimes(2);
    expect(send).toHaveBeenLastCalledWith(40n, "hello");
    expect(changeTree).toHaveBeenCalledOnce();
    expect(messageField()).toHaveValue("");
  });

  it("finishes in the background without leaving the chat opened meanwhile", async () => {
    const user = userEvent.setup();
    const { changeTree, finish } = pendingChange();
    const engine = makeEngine({ changeTree });
    fake.set(engine);
    render(<App />);

    await startNew(user);
    await user.type(messageField(), "hello{Enter}");
    await user.click(chatRow("Research", "Plans"));
    await finish({ ...TREE, chats: [...TREE.chats, room(40, 1, "hello")] }, 40);
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(40n, "hello");
    expect(openRows()).toEqual([chatRow("Research", "Plans")]);
    expect(window.location.pathname).toBe("/chats/21");

    await startNew(user);
    expect(messageField()).toHaveValue("");
  });

  it("is to the bot of the open chat, and keeps an unsent draft", async () => {
    const user = userEvent.setup();
    render(<App />);

    await user.click(chatRow("Inbox", "General"));
    await startNew(user);
    expect(recipients("Inbox")).toBeInTheDocument();
    expect(messageField()).toHaveFocus();
    expect(openRows()).toEqual([]);

    // Without a text it follows the open chat; with one it stays as it was.
    await user.click(chatRow("Research", "Plans"));
    await startNew(user);
    expect(recipients("Research")).toBeInTheDocument();
    await user.type(messageField(), "for later");
    await user.click(chatRow("Inbox", "General"));
    expect(messageField()).toHaveValue("");
    await startNew(user);
    expect(recipients("Research")).toBeInTheDocument();
    expect(messageField()).toHaveValue("for later");
  });

  it("keeps an unsent draft when a created bot takes the place of who it was to", async () => {
    const user = userEvent.setup();
    const engine = makeEngine();
    fake.set(engine);
    render(<App />);

    await startNew(user);
    const list = await openRecipients(user, "Research");
    await user.click(list.getByRole("button", { name: "Add Inbox" }));
    await user.type(messageField(), "for later");

    // While the draft shows, and is to several bots.
    await createBot(user, "New bot", "Scout");
    botCreated(engine, 13n);
    expect(recipients("Research, Inbox")).toBeInTheDocument();
    listBots({ id: 3, name: "Scout", sessionId: 13n });
    expect(recipients("Scout")).toBeInTheDocument();
    expect(messageField()).toHaveValue("for later");
    expect(messageField()).toHaveFocus();

    // While it waits behind another chat.
    await user.click(chatRow("Inbox", "General"));
    await createBot(user, "New bot", "Atlas");
    botCreated(engine, 14n);
    listBots({ id: 4, name: "Atlas", sessionId: 14n });
    expect(recipients("Atlas")).toBeInTheDocument();
    expect(messageField()).toHaveValue("for later");
    expect(messageField()).toHaveFocus();
    expect(engine.changeTree).not.toHaveBeenCalled();
  });

  it("starts a chat of its own with the bots chosen, the first leading", async () => {
    const user = userEvent.setup();
    const { changeTree } = pendingChange();
    fake.set(makeEngine({ tree: TEAM_TREE, changeTree }));
    render(<App />);

    await startNew(user);
    const list = await openRecipients(user, "Research");
    // Only bots are offered, never a chat's bots together.
    expect(
      list
        .getAllByRole("button")
        .map(
          (button) => button.getAttribute("aria-label") ?? button.textContent,
        ),
    ).toEqual(["Research", "Remove Research", "Inbox", "Add Inbox"]);
    // The only bot chosen stays.
    expect(
      list.getByRole("button", { name: "Remove Research" }),
    ).toBeDisabled();
    await user.click(list.getByRole("button", { name: "Add Inbox" }));
    expect(recipients("Research, Inbox")).toBeInTheDocument();
    await user.type(messageField(), "hi both{Enter}");
    expect(changeTree).toHaveBeenLastCalledWith({
      op: "chat",
      bot_id: 1,
      members: [1, 2],
      title: "New chat",
      folder_id: null,
    });
  });

  it("picks the first bot a search finds", async () => {
    const user = userEvent.setup();
    render(<App />);

    await startNew(user);
    const list = await openRecipients(user, "Research");
    await user.type(
      list.getByRole("searchbox", { name: "Search bots" }),
      "inb{Enter}",
    );
    expect(
      screen.queryByRole("group", { name: "Recipients" }),
    ).not.toBeInTheDocument();
    expect(recipients("Inbox")).toHaveFocus();
  });

  it("opens from the list on a phone and goes back to it", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    fake.set(makeEngine());
    render(<App />);

    await startNew(user);
    expect(messageField()).toHaveFocus();
    await user.click(screen.getByRole("button", { name: "Back to chats" }));
    expect(newChat()).not.toBeInTheDocument();
    expect(chatRow("Research", "General")).toHaveFocus();
  });

  it("opens to a bot created from the list on a phone", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    const engine = makeEngine();
    fake.set(engine);
    render(<App />);

    await createBot(user, "New bot", "Scout");
    botCreated(engine, 13n);
    listBots({ id: 3, name: "Scout", sessionId: 13n });
    expect(recipients("Scout")).toBeInTheDocument();
    expect(messageField()).toHaveFocus();
    await user.click(screen.getByRole("button", { name: "Back to chats" }));
    expect(newChat()).not.toBeInTheDocument();
  });
});

describe("archived chats", () => {
  /** Writes in the open chat and returns the session it went to. */
  async function sendTo(user: UserEvent, engine: Engine) {
    await user.type(
      screen.getByRole("textbox", { name: "Message" }),
      "hello{Enter}",
    );
    expect(engine.send).toHaveBeenCalledOnce();
    return vi.mocked(engine.send).mock.calls[0]?.[0];
  }

  it("leaves the open chat once another device archives it", async () => {
    const user = userEvent.setup();
    const engine = makeEngine();
    fake.set(engine);
    render(<App />);

    await user.click(chatRow("Research", "Plans"));
    update({
      tree: {
        ...TREE,
        chats: TREE.chats.map((chat) =>
          chat.id === 21 ? { ...chat, archived: true } : chat,
        ),
      },
    });

    expect(
      screen.getByRole("log", { name: "Conversation with Research" }),
    ).toBeInTheDocument();
    await expect(sendTo(user, engine)).resolves.toBe(11n);
  });

  it("opens no chat in the archive, a General chat or one in an archived folder", async () => {
    const user = userEvent.setup();
    const engine = makeEngine({
      tree: {
        folders: [{ id: 5, title: "Old", archived: true }],
        chats: [
          room(11, 1, "General", { folderId: 5, activity: 9 }),
          room(12, 2, "General", { archived: true, activity: 8 }),
          room(21, 1, "Plans", { folderId: 5, activity: 7 }),
          room(22, 2, "Ideas", { activity: 2 }),
          room(23, 1, "Notes", { activity: 3 }),
        ],
      },
    });
    fake.set(engine);
    render(<App />);

    // The most recent chat outside the archive opens.
    expect(
      screen.getByRole("log", { name: "Conversation with Research" }),
    ).toBeInTheDocument();
    await expect(sendTo(user, engine)).resolves.toBe(23n);
  });

  it("offers a new chat to the bot used last when every chat is archived", () => {
    fake.set(
      makeEngine({
        tree: {
          folders: [{ id: 5, title: "Teams", archived: true }],
          // Inbox's General chat is missing, and is not made up.
          chats: [
            room(11, 1, "General", { archived: true, activity: 1 }),
            teamRoom(31, "Planning", { folderId: 5, activity: 2 }),
          ],
        },
      }),
    );
    render(<App />);

    expect(newChat()).toBeInTheDocument();
    expect(recipients("Inbox")).toBeInTheDocument();
    expect(
      screen.queryByRole("heading", { name: "No bots yet" }),
    ).not.toBeInTheDocument();
    expect(screen.queryByRole("log")).not.toBeInTheDocument();
    expect(screenButton()).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Settings" })).toBeEnabled();
  });

  it("does not claim that there are no bots until they are loaded", () => {
    const loading = makeEngine({ bots: [] });
    delete loading.tree;
    fake.set(loading);
    render(<App />);
    expect(screen.queryByText("No bots yet")).not.toBeInTheDocument();

    // Reads without an answer are told while the strip shows nothing.
    update({ error: MESSAGES.unanswered });
    expect(screen.getByRole("alert")).toHaveTextContent(MESSAGES.unanswered);

    update({ error: null, bots: makeEngine().bots, tree: TREE });
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(
      screen.getByRole("log", { name: "Conversation with Research" }),
    ).toBeInTheDocument();
  });

  it("shows no chat until the tree loads, then never an archived one", () => {
    const loading = makeEngine();
    delete loading.tree;
    fake.set(loading);
    render(<App />);

    expect(screen.getByRole("main")).toBeEmptyDOMElement();
    expect(
      within(explorer()).queryByRole("button", { name: /^General/ }),
    ).not.toBeInTheDocument();

    update({
      tree: {
        folders: [],
        chats: [
          room(11, 1, "General", { archived: true, activity: 2 }),
          room(12, 2, "General", { activity: 1 }),
        ],
      },
    });
    expect(
      screen.getByRole("log", { name: "Conversation with Inbox" }),
    ).toBeInTheDocument();
  });
});

describe("design preview chats", () => {
  /**
   * Puts the design preview's memory-only engine behind `useEngine`, so
   * the app edits its tree as it would the engine's.
   */
  function PreviewEngine() {
    const engine = useFixtureEngine();
    useLayoutEffect(() => {
      fake.set(engine);
    }, [engine]);
    return null;
  }

  /** Renders the app on the preview's engine. */
  function renderPreview() {
    render(<PreviewEngine />);
    render(<App />);
  }

  it("follows a chat another device renames, and leaves a closed one", async () => {
    const user = userEvent.setup();
    renderPreview();

    const feedback = chatRow("Maple, Juniper, Wren", "Beta feedback");
    await user.click(feedback);
    expect(openRows()).toEqual([feedback]);
    expect(
      screen.getByRole("log", {
        name: "Conversation in Beta feedback",
      }),
    ).toBeInTheDocument();

    await act(async () => {
      await fake.get().changeTree?.({
        op: "rename",
        kind: "chat",
        id: 15,
        title: "Beta survey",
      });
    });
    expect(openRows()).toEqual([
      chatRow("Maple, Juniper, Wren", "Beta survey"),
    ]);
    expect(
      screen.getByRole("log", {
        name: "Conversation in Beta survey",
      }),
    ).toBeInTheDocument();

    // A closed chat leaves the list, and another opens in its place.
    await user.click(
      within(explorer()).getByRole("button", { name: "Archive Beta survey" }),
    );
    expect(
      within(explorer()).queryByRole("button", { name: /^Beta survey/ }),
    ).not.toBeInTheDocument();
    expect(openRows()).toHaveLength(1);
    expect(screen.getByRole("log")).not.toHaveAccessibleName(/Beta survey/);
  });

  it("starts a chat with a bot just created on its first message", async () => {
    const user = userEvent.setup();
    renderPreview();

    await createBot(user, "New bot", "Comet");
    expect(recipients("Comet")).toBeInTheDocument();
    expect(
      within(explorer()).queryByRole("button", { name: /Comet/ }),
    ).not.toBeInTheDocument();

    await user.type(messageField(), "first light{Enter}");
    expect(
      await screen.findByRole("log", { name: "Conversation with Comet" }),
    ).toBeInTheDocument();
    expect(openRows()).toEqual([chatRow("Comet", "first light")]);
  });

  it("starts a chat with several bots, then another with the same ones", async () => {
    const user = userEvent.setup();
    renderPreview();

    await startNew(user);
    await user.click(
      within(screen.getByRole("region", { name: "New chat" })).getByRole(
        "button",
        { name: /^To / },
      ),
    );
    let list = within(screen.getByRole("group", { name: "Recipients" }));
    await user.click(list.getByRole("button", { name: "Atlas" }));
    list = await openRecipients(user, "Atlas");
    await user.click(list.getByRole("button", { name: "Add Quill" }));
    await user.type(messageField(), "night shift{Enter}");

    // Listed under its first message until it is named.
    expect(
      await screen.findByRole("log", { name: "Conversation in night shift" }),
    ).toBeInTheDocument();
    expect(openRows()).toEqual([chatRow("Atlas, Quill", "night shift")]);

    await startNew(user);
    list = await openRecipients(user, "Atlas");
    await user.click(list.getByRole("button", { name: "Add Quill" }));
    await user.type(messageField(), "day shift{Enter}");
    expect(
      await screen.findByRole("log", { name: "Conversation in day shift" }),
    ).toBeInTheDocument();
    expect(openRows()).toEqual([chatRow("Atlas, Quill", "day shift")]);
    expect(chatRow("Atlas, Quill", "night shift")).toBeInTheDocument();
  });
});

/**
 * A viewport for `matchMedia`: every `min-width` query matches while wide,
 * none on a phone, and nothing else (motion, colour scheme) ever does.
 * Returns a resize that notifies the listeners as a browser would.
 */
function stubViewport(wide: boolean) {
  let current = wide;
  const listeners = new Set<() => void>();
  vi.stubGlobal("matchMedia", (media: string) => ({
    get matches() {
      return current && media.includes("min-width");
    },
    media,
    addEventListener: (_type: string, listener: () => void) => {
      listeners.add(listener);
    },
    removeEventListener: (_type: string, listener: () => void) => {
      listeners.delete(listener);
    },
  }));
  return (next: boolean) => {
    act(() => {
      current = next;
      listeners.forEach((listener) => {
        listener();
      });
    });
  };
}

/** The chat header's Screen button; there is none while no chat shows. */
function screenButton() {
  return screen.queryByRole("button", { name: "Screen" });
}

/** The open Screen's offer to preview the node. */
function previewButton() {
  return screen.queryByRole("button", { name: "Preview" });
}

describe("screen of a conversation", () => {
  beforeEach(() => {
    fake.set(
      makeEngine({
        tree: TREE,
        nodes: [{ id: 9, scopes: SCREEN, online: true }],
      }),
    );
  });

  it("opens over the chat on a phone, never over the bot list", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    render(<App />);
    const research = chatRow("Research", "General");
    expect(screenButton()).not.toBeInTheDocument();

    await user.click(research);
    expect(screen.getByRole("button", { name: "Back to chats" })).toHaveFocus();
    const field = screen.getByRole("textbox", { name: "Message" });
    await user.type(field, "half a thought");
    // The browser is behind Screen, not a second button beside it.
    expect(
      screen.queryByRole("button", { name: "Browser" }),
    ).not.toBeInTheDocument();

    // The chat stays where it is under the screen, its draft intact.
    await user.click(
      within(screen.getByRole("region", { name: "Research" })).getByRole(
        "button",
        { name: "Screen" },
      ),
    );
    expect(previewButton()).toBeInTheDocument();
    expect(
      screen.getByRole("log", { name: "Conversation with Research" }),
    ).toBeInTheDocument();
    expect(field).toHaveValue("half a thought");

    // Back in the list nothing of the screen is left mounted.
    await user.click(screen.getByRole("button", { name: "Back to chats" }));
    expect(research).toHaveFocus();
    expect(previewButton()).not.toBeInTheDocument();
    expect(screenButton()).not.toBeInTheDocument();

    await user.click(research);
    expect(screenButton()).toBeInTheDocument();
    expect(previewButton()).not.toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Message" })).toHaveValue(
      "half a thought",
    );
  });

  it("closes when another chat of the same bot opens", async () => {
    stubViewport(true);
    const user = userEvent.setup();
    render(<App />);

    await user.click(screen.getByRole("button", { name: "Screen" }));
    expect(previewButton()).toBeInTheDocument();

    await user.click(chatRow("Research", "Plans"));
    expect(previewButton()).not.toBeInTheDocument();
    expect(screenButton()).toBeInTheDocument();
  });

  it("switches between one bot's chats from the list on a phone", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    const engine = makeEngine({ tree: TREE });
    fake.set(engine);
    render(<App />);
    const plans = chatRow("Research", "Plans");

    await user.click(plans);
    expect(screen.getByRole("button", { name: "Back to chats" })).toHaveFocus();
    await user.type(
      screen.getByRole("textbox", { name: "Message" }),
      "plan{Enter}",
    );
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(21n, "plan");

    await user.click(screen.getByRole("button", { name: "Back to chats" }));
    expect(plans).toHaveFocus();
    expect(plans).toHaveAttribute("aria-current", "true");

    const general = chatRow("Research", "General");
    await user.click(general);
    expect(screen.getByRole("button", { name: "Back to chats" })).toHaveFocus();
    await user.type(
      screen.getByRole("textbox", { name: "Message" }),
      "general{Enter}",
    );
    expect(engine.send).toHaveBeenLastCalledWith(11n, "general");

    await user.click(screen.getByRole("button", { name: "Back to chats" }));
    expect(general).toHaveFocus();
    expect(plans).not.toHaveAttribute("aria-current");
  });

  it("closes when the chat it was opened from goes away", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    render(<App />);

    await user.click(chatRow("Research", "Plans"));
    await user.click(screen.getByRole("button", { name: "Screen" }));
    expect(previewButton()).toBeInTheDocument();

    update({
      tree: { ...TREE, chats: TREE.chats.filter((chat) => chat.id !== 21) },
    });
    expect(previewButton()).not.toBeInTheDocument();
    expect(
      screen.getByRole("log", { name: "Conversation with Research" }),
    ).toBeInTheDocument();
    expect(chatRow("Research", "General")).toHaveAttribute(
      "aria-current",
      "true",
    );
  });

  it("goes away with the last bot", async () => {
    stubViewport(true);
    const user = userEvent.setup();
    render(<App />);

    await user.click(screen.getByRole("button", { name: "Screen" }));
    expect(previewButton()).toBeInTheDocument();

    update({ bots: [] });
    expect(
      screen.getByRole("heading", { name: "No bots yet" }),
    ).toBeInTheDocument();
    expect(previewButton()).not.toBeInTheDocument();
    expect(screenButton()).not.toBeInTheDocument();
  });

  it("stays with its chat when a wide screen narrows, and closes with the list", async () => {
    const resize = stubViewport(true);
    const user = userEvent.setup();
    render(<App />);
    await user.type(
      screen.getByRole("textbox", { name: "Message" }),
      "half a thought",
    );
    await user.click(screen.getByRole("button", { name: "Screen" }));
    expect(previewButton()).toBeInTheDocument();

    // The address names the chat, so a narrow screen shows its pane.
    resize(false);
    expect(previewButton()).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Back to chats" }));
    expect(previewButton()).not.toBeInTheDocument();
    expect(screenButton()).not.toBeInTheDocument();

    resize(true);
    expect(screenButton()).toBeInTheDocument();
    expect(previewButton()).not.toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Message" })).toHaveValue(
      "half a thought",
    );
  });
});

describe("the page in the address", () => {
  /** Opens the app at `link`, as a copied link or a new window does. */
  function openAt(link: string) {
    window.history.replaceState(null, "", link);
    return render(<App />);
  }

  /** The address after the origin. */
  function address() {
    const { pathname, search, hash } = window.location;
    return pathname + search + hash;
  }

  /** Presses Back or Forward; the browser answers later with `popstate`. */
  async function travel(delta: 1 | -1) {
    await act(async () => {
      const arrived = new Promise((resolve) => {
        window.addEventListener("popstate", resolve, { once: true });
      });
      window.history.go(delta);
      await arrived;
    });
  }

  it("opens its chat once the tree loads, and again after a reload", () => {
    const pushed = vi.spyOn(window.history, "pushState");
    const { bots } = makeEngine();
    const loading = makeEngine({ status: "connecting", bots: [] });
    delete loading.tree;
    fake.set(loading);
    const page = openAt("/chats/16");

    // Neither the bots nor the wait for the tree gives the chat up.
    update({ status: "online", bots });
    expect(screen.getByRole("main")).toBeEmptyDOMElement();
    expect(address()).toBe("/chats/16");
    update({ tree: { ...TREE, chats: [...TREE.chats, room(16, 2, "Trip")] } });
    expect(openRows()).toEqual([chatRow("Inbox", "Trip")]);
    expect(address()).toBe("/chats/16");

    page.unmount();
    render(<App />);
    expect(openRows()).toEqual([chatRow("Inbox", "Trip")]);
    expect(address()).toBe("/chats/16");
    expect(pushed).not.toHaveBeenCalled();
  });

  // The engine refuses queries, but the development server passes them on.
  it("changes only the path, not the rest of the address", async () => {
    const user = userEvent.setup();
    const link = "/chats/21?from=mail#design-preview-app";
    openAt(link);
    expect(openRows()).toEqual([chatRow("Research", "Plans")]);
    expect(address()).toBe(link);

    await user.click(chatRow("Inbox", "General"));
    expect(address()).toBe("/chats/12?from=mail#design-preview-app");
  });

  it("goes Back and Forward through the chats and the new chat opened", async () => {
    const user = userEvent.setup();
    const pushed = vi.spyOn(window.history, "pushState");
    openAt("/");
    // The chat that stands in is named without an entry of its own.
    expect(address()).toBe("/chats/11");
    expect(pushed).not.toHaveBeenCalled();

    await user.click(chatRow("Research", "Plans"));
    expect(address()).toBe("/chats/21");
    await startNew(user);
    expect(address()).toBe("/chats/new");
    await user.type(messageField(), "for later");

    await travel(-1);
    expect(newChat()).not.toBeInTheDocument();
    expect(openRows()).toEqual([chatRow("Research", "Plans")]);
    await travel(-1);
    expect(openRows()).toEqual([chatRow("Research", "General")]);
    expect(address()).toBe("/chats/11");

    await travel(1);
    expect(openRows()).toEqual([chatRow("Research", "Plans")]);
    await travel(1);
    expect(newChat()).toBeInTheDocument();
    expect(openRows()).toEqual([]);
    expect(messageField()).toHaveValue("for later");
    expect(address()).toBe("/chats/new");
    expect(pushed).toHaveBeenCalledTimes(2);
  });

  it("opens the new chat over a used one, then names the chat it creates", async () => {
    const user = userEvent.setup();
    const pushed = vi.spyOn(window.history, "pushState");
    const { changeTree, finish } = pendingChange();
    const engine = makeEngine({ changeTree });
    delete engine.tree;
    fake.set(engine);
    openAt("/chats/new");

    update({ tree: TREE });
    expect(newChat()).toBeInTheDocument();
    expect(recipients("Research")).toBeEnabled();
    expect(openRows()).toEqual([]);

    await user.type(messageField(), "hello{Enter}");
    expect(address()).toBe("/chats/new");
    await finish({ ...TREE, chats: [...TREE.chats, room(40, 1, "hello")] }, 40);
    expect(openRows()).toEqual([chatRow("Research", "hello")]);
    expect(address()).toBe("/chats/40");
    // Back leaves the chat, never to the new chat it came from.
    expect(pushed).not.toHaveBeenCalled();
  });

  it("opens the pane it names on a phone, and Back returns to it", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    fake.set(makeEngine({ nodes: [{ id: 9, scopes: SCREEN, online: true }] }));
    const page = openAt("/chats/21");

    // The chat's own controls are there only while its pane shows.
    expect(screenButton()).toBeInTheDocument();
    expect(openRows()).toEqual([chatRow("Research", "Plans")]);

    await user.click(screen.getByRole("button", { name: "Back to chats" }));
    expect(address()).toBe("/chats");
    expect(screenButton()).not.toBeInTheDocument();
    await travel(-1);
    expect(address()).toBe("/chats/21");
    expect(screenButton()).toBeInTheDocument();
    expect(openRows()).toEqual([chatRow("Research", "Plans")]);

    // The list opens by its name, from the bare address, and in place of a
    // chat that is gone.
    page.unmount();
    for (const link of ["/chats", "/", "/chats/99"]) {
      const list = openAt(link);
      expect(screenButton()).not.toBeInTheDocument();
      expect(address()).toBe("/chats");
      list.unmount();
    }
  });

  it("keeps the chat behind Settings, also through a reload", async () => {
    const user = userEvent.setup();
    const page = openAt("/chats/21");
    await openDevices(user);
    expect(address()).toBe("/settings/devices");

    page.unmount();
    render(<App />);
    const dialog = await screen.findByRole("dialog", { name: "Settings" });
    expect(address()).toBe("/settings/devices");
    await user.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(dialog).not.toBeInTheDocument();
    expect(address()).toBe("/chats/21");
    expect(openRows()).toEqual([chatRow("Research", "Plans")]);

    await travel(-1);
    expect(
      await screen.findByRole("dialog", { name: "Settings" }),
    ).toBeInTheDocument();
    expect(address()).toBe("/settings/devices");
  });

  it.each([
    ["the chat used last", true, "/chats/11"],
    ["the list on a phone", false, "/chats"],
  ])("closes linked Settings and shows %s", async (_what, wide, behind) => {
    stubViewport(wide);
    const user = userEvent.setup();
    openAt("/settings/appearance");

    const dialog = await screen.findByRole("dialog", { name: "Settings" });
    // What stands in behind it never takes the address of the page open.
    expect(address()).toBe("/settings/appearance");
    await user.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(dialog).not.toBeInTheDocument();
    expect(address()).toBe(behind);
  });

  it.each([
    ["a chat that is gone", "/chats/99"],
    ["an archived chat", "/chats/22"],
    ["a chat in an archived folder", "/chats/23"],
    ["no chat's ID", "/chats/021"],
    ["the list alone", "/chats"],
  ])("opens the chat used last instead of %s", (_what, link) => {
    const pushed = vi.spyOn(window.history, "pushState");
    fake.set(
      makeEngine({
        tree: {
          folders: [{ id: 5, title: "Old", archived: true }],
          chats: [
            ...TREE.chats,
            room(22, 2, "Ideas", { archived: true, activity: 9 }),
            room(23, 2, "Notes", { folderId: 5, activity: 8 }),
          ],
        },
      }),
    );
    openAt(link);

    expect(
      screen.getByRole("log", { name: "Conversation with Research" }),
    ).toBeInTheDocument();
    expect(openRows()).toEqual([chatRow("Research", "General")]);
    expect(address()).toBe("/chats/11");
    expect(pushed).not.toHaveBeenCalled();
  });

  describe("of a message", () => {
    /** No JavaScript number holds this cursor exactly. */
    const CURSOR = 9_007_199_254_740_993n;
    const MESSAGE = `/chats/21/messages/${String(CURSOR)}`;
    /** A folder in the archive, and a chat there by itself or in it. */
    const ARCHIVE_TREE: ChatTree = {
      folders: [{ id: 5, title: "Old", archived: true }],
      chats: [
        ...TREE.chats,
        room(22, 2, "Ideas", { archived: true, activity: 9 }),
        room(23, 2, "Notes", { folderId: 5, activity: 8 }),
      ],
    };

    /** The message each chat is asked to show. */
    function linkedMessages() {
      return renderHook(() => ({
        general: useMessageCursor(11n),
        plans: useMessageCursor(21n),
      })).result;
    }

    function unavailable() {
      return screen.queryByRole("region", { name: "Message unavailable" });
    }

    beforeEach(() => {
      update({
        events: [
          create(EventSchema, {
            cursor: CURSOR,
            kind: "user",
            botId: 1n,
            sessionId: 21n,
            text: "the linked words",
            actorId: 7n,
          }),
        ],
      });
    });

    it("opens its chat once the tree loads, and again after a reload", () => {
      const pushed = vi.spyOn(window.history, "pushState");
      const { bots, events } = fake.get();
      const loading = makeEngine({ status: "connecting", bots: [], events });
      delete loading.tree;
      fake.set(loading);
      const page = openAt(MESSAGE);
      const linked = linkedMessages();

      update({ status: "online", bots });
      expect(unavailable()).not.toBeInTheDocument();
      expect(address()).toBe(MESSAGE);
      update({ tree: TREE });
      expect(openRows()).toEqual([chatRow("Research", "Plans")]);
      expect(address()).toBe(MESSAGE);
      // The other chat never takes the message for one of its own.
      expect(linked.current).toEqual({ general: null, plans: CURSOR });

      page.unmount();
      render(<App />);
      expect(openRows()).toEqual([chatRow("Research", "Plans")]);
      expect(address()).toBe(MESSAGE);
      expect(linked.current).toEqual({ general: null, plans: CURSOR });
      expect(pushed).not.toHaveBeenCalled();
    });

    it("is let go of by opening a chat, and is there again on Back", async () => {
      const user = userEvent.setup();
      const pushed = vi.spyOn(window.history, "pushState");
      openAt(MESSAGE);
      const linked = linkedMessages();

      // The message's own chat is a page of its own, opened once.
      await user.click(chatRow("Research", "Plans"));
      await user.click(chatRow("Research", "Plans"));
      expect(address()).toBe("/chats/21");
      expect(linked.current).toEqual({ general: null, plans: null });
      expect(pushed).toHaveBeenCalledTimes(1);
      await user.click(chatRow("Research", "General"));
      expect(address()).toBe("/chats/11");
      expect(linked.current).toEqual({ general: null, plans: null });

      await travel(-1);
      expect(address()).toBe("/chats/21");
      expect(linked.current).toEqual({ general: null, plans: null });
      await travel(-1);
      expect(address()).toBe(MESSAGE);
      expect(openRows()).toEqual([chatRow("Research", "Plans")]);
      expect(linked.current).toEqual({ general: null, plans: CURSOR });
      await travel(1);
      expect(address()).toBe("/chats/21");
      expect(linked.current).toEqual({ general: null, plans: null });

      // Leaving it for the latest messages adds no entry.
      await travel(-1);
      act(() => {
        navigate("chat", "21", "replace");
      });
      expect(address()).toBe("/chats/21");
      expect(linked.current).toEqual({ general: null, plans: null });
      expect(pushed).toHaveBeenCalledTimes(2);
    });

    it("stays behind Settings, also through a reload", async () => {
      const user = userEvent.setup();
      const page = openAt(MESSAGE);
      const linked = linkedMessages();
      await openDevices(user);
      expect(address()).toBe("/settings/devices");
      expect(linked.current).toEqual({ general: null, plans: CURSOR });

      page.unmount();
      render(<App />);
      const dialog = await screen.findByRole("dialog", { name: "Settings" });
      expect(linked.current).toEqual({ general: null, plans: CURSOR });
      await user.click(within(dialog).getByRole("button", { name: "Close" }));
      expect(address()).toBe(MESSAGE);
      expect(openRows()).toEqual([chatRow("Research", "Plans")]);

      await travel(-1);
      expect(address()).toBe("/settings/devices");
      expect(linked.current).toEqual({ general: null, plans: CURSOR });
      await travel(1);
      expect(address()).toBe(MESSAGE);
      expect(linked.current).toEqual({ general: null, plans: CURSOR });
    });

    it.each([
      ["a chat that is gone", 99],
      ["an archived chat", 22],
      ["a chat in an archived folder", 23],
    ])("says so for %s and opens no other", async (_what, id) => {
      const user = userEvent.setup();
      const link = `/chats/${String(id)}/messages/5`;
      update({ tree: ARCHIVE_TREE });
      openAt(link);
      const linked = linkedMessages();

      expect(unavailable()).toBeInTheDocument();
      expect(screen.queryByRole("log")).not.toBeInTheDocument();
      expect(openRows()).toEqual([]);
      expect(address()).toBe(link);
      expect(linked.current).toEqual({ general: null, plans: null });

      await user.click(chatRow("Research", "General"));
      expect(unavailable()).not.toBeInTheDocument();
      expect(openRows()).toEqual([chatRow("Research", "General")]);
      expect(address()).toBe("/chats/11");
      await travel(-1);
      expect(unavailable()).toBeInTheDocument();
      expect(address()).toBe(link);
    });

    it("says so on a phone, with the way back to the list", async () => {
      stubViewport(false);
      const user = userEvent.setup();
      openAt("/chats/99/messages/5");

      expect(unavailable()).toBeInTheDocument();
      await user.click(screen.getByRole("button", { name: "Back to chats" }));
      expect(unavailable()).not.toBeInTheDocument();
      expect(address()).toBe("/chats");
    });

    it("says so rather than starting a new chat when no chat is left", () => {
      update({ tree: { folders: [], chats: [] } });
      openAt(MESSAGE);

      expect(unavailable()).toBeInTheDocument();
      expect(newChat()).not.toBeInTheDocument();
      expect(address()).toBe(MESSAGE);
    });

    it("leaves its chat like any other once that is archived while open", () => {
      openAt(MESSAGE);
      update({
        tree: {
          ...TREE,
          chats: TREE.chats.map((chat) =>
            chat.id === 21 ? { ...chat, archived: true } : chat,
          ),
        },
      });

      expect(unavailable()).not.toBeInTheDocument();
      expect(openRows()).toEqual([chatRow("Research", "General")]);
      expect(address()).toBe("/chats/11");
    });

    it.each([
      "/chats/21/messages",
      "/chats/21/messages/",
      "/chats/21/messages/0",
      "/chats/21/messages/05",
      "/chats/21/messages/-5",
      "/chats/21/messages/5/6",
      "/chats/21/messages/9223372036854775808",
      "/chats/021/messages/5",
      "/chats/9007199254740993/messages/5",
      "/chats/new/messages/5",
    ])("is not named by %s", (link) => {
      openAt(link);
      const linked = linkedMessages();

      expect(address()).toBe("/chats/11");
      expect(linked.current).toEqual({ general: null, plans: null });
    });

    it("is linked without the query or fragment of the open address", () => {
      const link = window.location.origin + MESSAGE;
      window.history.replaceState(
        null,
        "",
        "/settings/devices?from=mail#pair=<PAIRING_TOKEN>",
      );
      expect(messageUrl(21n, CURSOR)).toBe(link);

      // The design preview is told by its fragment, in development only.
      window.history.replaceState(null, "", "/chats/21#design-preview-app");
      expect(messageUrl(21n, CURSOR)).toBe(`${link}#design-preview-app`);
      vi.stubEnv("DEV", false);
      expect(messageUrl(21n, CURSOR)).toBe(link);
    });
  });
});

describe("devices", () => {
  it("revokes a device only after confirmation", async () => {
    const user = userEvent.setup();
    const engine = makeEngine();
    fake.set(engine);
    render(<App />);
    // The rail foot has no Devices shortcut; Settings holds the list.
    const controls = screen.getByRole("group", { name: "App controls" });
    expect(
      within(controls).queryByRole("button", { name: "Devices" }),
    ).not.toBeInTheDocument();

    const dialog = await openDevices(user);
    const list = within(dialog).getByRole("list", { name: "Paired devices" });
    const items = within(list).getAllByRole("listitem");
    expect(items).toHaveLength(3);
    expect(items[0]).toHaveTextContent("Firefox on Linux");
    expect(items[0]).toHaveTextContent("This device");
    expect(items[0]).toHaveTextContent("192.0.2.7");
    expect(items[1]).toHaveTextContent("Unnamed device");
    expect(items[1]).toHaveTextContent("No connection recorded");
    expect(items[1]).not.toHaveTextContent("This device");
    expect(items[2]).toHaveTextContent("Unnamed node");
    expect(items[2]).toHaveTextContent("2001:db8::9");
    expect(within(list).queryByText(/revoked/i)).not.toBeInTheDocument();
    // Revoke waits inside each device.
    expect(
      within(list).queryByRole("button", { name: /^Revoke/ }),
    ).not.toBeInTheDocument();

    const other = within(list).getByRole("button", { name: /^Unnamed device/ });
    await user.click(other);
    expect(other).toHaveAttribute("aria-expanded", "true");
    await user.click(
      within(list).getByRole("button", { name: "Revoke Unnamed device" }),
    );
    let confirm = screen.getByRole("dialog", {
      name: "Revoke Unnamed device?",
    });
    await user.click(within(confirm).getByRole("button", { name: "Cancel" }));
    expect(confirm).not.toBeInTheDocument();
    expect(engine.revoke).not.toHaveBeenCalled();

    await user.click(
      within(list).getByRole("button", { name: "Revoke Unnamed device" }),
    );
    confirm = screen.getByRole("dialog", { name: "Revoke Unnamed device?" });
    await user.click(within(confirm).getByRole("button", { name: "Revoke" }));

    expect(engine.revoke).toHaveBeenCalledExactlyOnceWith(8);
    expect(screen.getByRole("dialog", { name: "Settings" })).toBeVisible();
    expect(
      within(list).getByRole("button", { name: "Revoke Unnamed device" }),
    ).toBeInTheDocument();
  });

  it("warns when revoking this device", async () => {
    const user = userEvent.setup();
    render(<App />);

    await openDevices(user);
    await user.click(screen.getByRole("button", { name: /^Firefox on Linux/ }));
    await user.click(
      screen.getByRole("button", { name: "Revoke Firefox on Linux" }),
    );

    expect(
      screen.getByRole("dialog", { name: "Revoke Firefox on Linux?" }),
    ).toHaveAccessibleDescription(/the device you are using/);
  });

  it("disconnects this browser only after confirmation", async () => {
    const user = userEvent.setup();
    const engine = makeEngine();
    fake.set(engine);
    render(<App />);
    const trigger = screen.getByRole("button", { name: "Disconnect" });

    await user.click(trigger);
    await user.keyboard("{Escape}");
    expect(trigger).toHaveFocus();
    expect(engine.disconnect).not.toHaveBeenCalled();

    await user.click(trigger);
    await user.click(
      within(
        screen.getByRole("dialog", { name: "Disconnect this browser?" }),
      ).getByRole("button", { name: "Disconnect" }),
    );
    expect(engine.disconnect).toHaveBeenCalledOnce();

    update({ status: "unpaired" });
    expect(
      screen.getByRole("textbox", { name: "Pairing link or token" }),
    ).toBeInTheDocument();
  });
});

describe("theme", () => {
  it("starts light and toggles to dark and back to light", async () => {
    const user = userEvent.setup();
    render(<App />);
    const root = document.documentElement;

    expect(root).not.toHaveClass("dark");
    await user.click(
      screen.getByRole("button", { name: "Switch to dark theme" }),
    );
    expect(root).toHaveClass("dark");

    await user.click(
      screen.getByRole("button", { name: "Switch to light theme" }),
    );
    expect(root).not.toHaveClass("dark");
  });

  it("keeps the choice once paired and through reloads", async () => {
    const user = userEvent.setup();
    fake.set(makeEngine({ status: "unpaired" }));
    let view = render(<App />);
    const root = document.documentElement;
    /** A fresh page: nothing mounted and no theme class left on <html>. */
    const reload = () => {
      view.unmount();
      root.classList.remove("dark");
      view = render(
        <StrictMode>
          <App />
        </StrictMode>,
      );
    };

    await user.click(
      screen.getByRole("button", { name: "Switch to dark theme" }),
    );
    expect(root).toHaveClass("dark");

    update({ status: "online" });
    expect(root).toHaveClass("dark");
    expect(
      screen.getByRole("button", { name: "Switch to light theme" }),
    ).toBeInTheDocument();

    reload();
    expect(root).toHaveClass("dark");
    await user.click(
      screen.getByRole("button", { name: "Switch to light theme" }),
    );

    fake.set(makeEngine({ status: "unpaired" }));
    reload();
    expect(root).not.toHaveClass("dark");
    expect(
      screen.getByRole("button", { name: "Switch to dark theme" }),
    ).toBeInTheDocument();
  });

  it("starts light when the saved theme is not readable", async () => {
    const user = userEvent.setup();
    localStorage.setItem("croffle.theme", "Dark");
    const view = render(<App />);
    const root = document.documentElement;
    expect(root).not.toHaveClass("dark");
    view.unmount();

    // Storage denied: the choice still applies to this page.
    vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => {
      throw new DOMException("denied", "SecurityError");
    });
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new DOMException("denied", "SecurityError");
    });
    render(<App />);
    expect(root).not.toHaveClass("dark");
    await user.click(
      screen.getByRole("button", { name: "Switch to dark theme" }),
    );
    expect(root).toHaveClass("dark");
  });
});
