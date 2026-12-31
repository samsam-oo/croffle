import { create } from "@bufbuild/protobuf";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import {
  act,
  fireEvent,
  render,
  renderHook,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { StrictMode, useLayoutEffect } from "react";
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  onTestFinished,
  vi,
} from "vitest";
import App from "./App";
import { applyLocal } from "./features/chat/manageLocal";
import type {
  Bot,
  ChatRoom,
  ChatTree,
  Engine,
  PendingSend,
  TreeChange,
} from "./features/connection";
import { RequestError } from "./features/connection/http";
import { MESSAGES } from "./features/connection/client";
import type { Item } from "./features/inbox/api";
import type { Contact, Grant } from "./features/people/types";
import { BROWSER, SCREEN } from "./features/screen/scopes";
import {
  messageUrl,
  navigate,
  useMessageCursor,
} from "./features/shell/navigation";
import { EventSchema } from "./generated/croffle/v1/envelope_pb";
import { notifyLive } from "./liveNotifications";
import { useFixtureEngine } from "./preview/fixtures";
import { changeShortcuts, resetShortcuts } from "./ui";
import { pickOption } from "./test/select";
import { stubSlides } from "./test/slides";
import { mediaTarget, stubScreenshots } from "./test/socket";
import { ACROSS, RETURNED, swipeFromEdge } from "./test/swipe";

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
    defaultBrowser: false,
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

/** An engine with a chat of three bots whose lead, Inbox, is not listed first. */
function trioEngine(patch: Partial<Engine> = {}): Engine {
  return makeEngine({
    bots: [...makeEngine().bots, { id: 3, name: "Scout", sessionId: 13n }],
    tree: {
      folders: [],
      chats: [
        ...TREE.chats,
        room(31, 2, "Planning", { members: [3, 2, 1], activity: 4 }),
      ],
    },
    ...patch,
  });
}

/** The chat explorer in the rail, also under a chat open on a phone. */
function explorer() {
  return screen.getByRole("navigation", { name: "Chats", hidden: true });
}

function phoneNavigation() {
  return screen.queryByRole("navigation", { name: "Main" });
}

function phoneButton(name: string) {
  return within(screen.getByRole("navigation", { name: "Main" })).getByRole(
    "button",
    { name },
  );
}

async function phoneSettings() {
  const settings = await screen.findByRole("region", { name: "Settings" });
  expect(screen.queryByRole("dialog", { name: "Settings" })).toBeNull();
  expect(within(settings).queryByRole("button", { name: "Close" })).toBeNull();
  return settings;
}

function expectCurrentTab(name: string) {
  const main = screen.getByRole("navigation", { name: "Main" });
  expect(within(main).getByRole("button", { current: "page" })).toBe(
    phoneButton(name),
  );
}

function chatSearch() {
  return screen.getByRole("searchbox", { name: "Search chats" });
}

function chatResults() {
  return within(screen.getByRole("region", { name: "Chat search" }));
}

/**
 * The row of the chat `title` with `owner`, its bots' names, lead first. A
 * chat with one bot goes by the bot alone while its title is the default.
 */
function chatRow(owner: string, title: string) {
  let name = `^${title},\\s*${owner}`;
  if (title === "General")
    // Not a chat with a title, but maybe one that is up to something.
    name = `^${owner}(?!,(?! (?:Replying|Running|Needs|Failed|Done)))`;
  return within(explorer()).getByRole("button", {
    name: new RegExp(name),
    hidden: true,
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
  return within(screen.getByRole("dialog", { name: "New chat" }));
}

async function switchDraftBot(user: UserEvent, current: string, next: string) {
  const picker = await openRecipients(user, current);
  await user.click(
    picker.getByRole("checkbox", { name: current, checked: true }),
  );
  await user.click(
    picker.getByRole("checkbox", { name: next, checked: false }),
  );
  await user.click(picker.getByRole("button", { name: "Write message" }));
}

/** Keeps the current recipients and adds a bot to the private draft. */
async function addBotToDraft(user: UserEvent, current: string, name: string) {
  const picker = await openRecipients(user, current);
  await user.click(picker.getByRole("checkbox", { name, checked: false }));
  await user.click(picker.getByRole("button", { name: "Write message" }));
}

/** New bot replaces the conversation, not the rest of the workspace. */
async function openBotSetup(user: UserEvent, trigger = "New bot") {
  await user.click(screen.getByRole("button", { name: trigger }));
  const setup = within(screen.getByRole("main")).getByRole("region", {
    name: "New bot",
  });
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(
    within(setup).getByRole("heading", { level: 1, name: "New bot" }),
  ).toBeVisible();
  expect(window.location.pathname).toBe("/chats/new-bot");
  return setup;
}

async function createBot(user: UserEvent, trigger: string, name: string) {
  const setup = await openBotSetup(user, trigger);
  await user.type(
    within(setup).getByRole("textbox", { name: "Bot name" }),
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
  return within(explorer()).queryAllByRole("button", {
    current: true,
    hidden: true,
  });
}

/** Opens Settings on its Devices page, the one place that lists devices. */
async function openDevices(user: UserEvent) {
  await user.click(screen.getByRole("button", { name: "Settings" }));
  const dialog = await screen.findByRole("region", { name: "Settings" });
  await user.click(within(dialog).getByRole("button", { name: "Devices" }));
  return dialog;
}

/** No healthy state is announced: no badge, dot, or word for it. */
function expectQuietConnection() {
  expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();
  expect(screen.queryByText(/^(?:Online|Offline|Connecting)$/)).toBeNull();
}

beforeEach(() => {
  stubScreenshots();
  fake.set(makeEngine());
});

afterEach(() => {
  document.documentElement.classList.remove("dark");
  document.documentElement.style.fontSize = "";
  localStorage.clear();
});

function signInPage() {
  return screen.getByRole("heading", { name: "Sign in to Croffle" });
}

describe("pairing", () => {
  it("shows a shared friend address on an unpaired device without asking for credentials", async () => {
    const user = userEvent.setup();
    const engine = makeEngine({ status: "unpaired", key: "" });
    fake.set(engine);
    window.history.replaceState(
      null,
      "",
      "/chats/people#friend=bo_here@chat.example.com",
    );
    render(<App />);
    expect(screen.getByText("bo_here@chat.example.com")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Copy address" }));
    expect(await navigator.clipboard.readText()).toBe(
      "bo_here@chat.example.com",
    );
    expect(screen.queryByRole("button", { name: "Paste a link" })).toBeNull();
    expect(engine.pair).not.toHaveBeenCalled();
  });

  it("keeps manual entry and server setup separate", async () => {
    const user = userEvent.setup();
    const engine = makeEngine({ status: "unpaired", key: "" });
    fake.set(engine);
    render(<App />);

    expect(signInPage()).toBeVisible();
    expect(screen.getByText(window.location.origin)).toBeVisible();
    expect(screen.queryByRole("textbox")).toBeNull();
    const command = screen.getByText(/croffle-engine pair device/);
    expect(command).not.toBeVisible();
    await user.click(screen.getByText("Server setup"));
    expect(command).toBeVisible();
    expect(screen.queryByRole("textbox")).toBeNull();
    await user.click(screen.getByText("Server setup"));

    await user.click(screen.getByRole("button", { name: "Paste a link" }));
    const field = screen.getByRole("textbox", {
      name: "Pairing link or token",
    });
    expect(field).toHaveFocus();
    await user.type(field, LINK);
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("textbox")).toBeNull();
    const paste = screen.getByRole("button", { name: "Paste a link" });
    expect(paste).toHaveFocus();
    await user.click(paste);
    expect(screen.getByRole("textbox")).toHaveValue("");
    expect(engine.pair).not.toHaveBeenCalled();
  });

  it("pairs from the field with the trimmed input and clears the field", async () => {
    const user = userEvent.setup();
    const engine = makeEngine({ status: "unpaired" });
    fake.set(engine);
    render(<App />);

    expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Paste a link" }));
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

    await user.click(screen.getByRole("button", { name: "Paste a link" }));
    await user.click(screen.getByRole("button", { name: "Pair device" }));

    expect(screen.getByRole("alert")).toHaveTextContent(
      "Paste a pairing link or token first.",
    );
    expect(engine.pair).not.toHaveBeenCalled();
  });

  it("reopens manual entry with an accessible error after a refused paste", async () => {
    const user = userEvent.setup();
    fake.set(makeEngine({ status: "unpaired", key: "" }));
    render(<App />);
    await user.click(screen.getByRole("button", { name: "Paste a link" }));
    await user.type(screen.getByRole("textbox"), LINK);
    await user.click(screen.getByRole("button", { name: "Pair device" }));
    update({ status: "pairing" });
    expect(screen.getByText("Opening link…")).toBeInTheDocument();
    expect(screen.queryByRole("textbox")).toBeNull();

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
    expect(signInPage()).toBeVisible();
    expect(screen.queryByRole("textbox")).toBeNull();
  });

  it("offers only explicit retry or cancel after a link fails to open", async () => {
    const user = userEvent.setup();
    const engine = makeEngine({ status: "unpaired", key: "" });
    fake.set(engine);
    render(
      <StrictMode>
        <App pairingLink={LINK} />
      </StrictMode>,
    );
    expect(screen.getByText("Opening link…")).toBeInTheDocument();
    expect(screen.queryByRole("textbox")).toBeNull();
    expect(screen.queryByRole("button", { name: "Paste a link" })).toBeNull();
    const attempt = {
      busy: false,
      message: "The server is temporarily unavailable.",
      retry: vi.fn(),
      cancel: vi.fn(),
    };
    update({ status: "pairing", linkRetry: attempt });
    expect(screen.getByRole("alert")).toHaveTextContent(attempt.message);
    expect(screen.getByText(window.location.origin)).toBeVisible();
    expect(screen.queryByRole("textbox")).toBeNull();
    expect(document.body.innerHTML).not.toContain(LINK);
    expect(attempt.retry).not.toHaveBeenCalled();
    const retry = screen.getByRole("button", { name: "Try again" });
    const cancel = screen.getByRole("button", { name: "Cancel" });
    expect(retry).toHaveFocus();
    await user.click(retry);
    expect(attempt.retry).toHaveBeenCalledOnce();
    update({ linkRetry: { ...attempt, busy: true } });
    expect(retry).toBeDisabled();
    expect(cancel).toBeDisabled();
    expect(screen.getByText("Opening link…")).toBeInTheDocument();

    // A fragment arriving during this attempt must not pair after Cancel.
    act(() => {
      window.history.replaceState(null, "", "/#pair=another-link");
      window.dispatchEvent(new HashChangeEvent("hashchange"));
    });
    expect(location.hash).toBe("");
    update({ linkRetry: attempt });
    await user.click(cancel);
    expect(attempt.cancel).toHaveBeenCalledOnce();
    update({ status: "unpaired", linkRetry: null });
    expect(signInPage()).toBeVisible();
    expect(screen.queryByRole("textbox")).toBeNull();
    expect(engine.pair).toHaveBeenCalledExactlyOnceWith(LINK);
  });

  it("opens a fresh same-page link after a refusal, not the previous link", () => {
    const engine = makeEngine({
      status: "unpaired",
      key: "",
      linkNeed: "refused",
      error: MESSAGES.badToken,
    });
    fake.set(engine);
    render(<App />);
    expect(screen.getByRole("alert")).toHaveTextContent(MESSAGES.badToken);
    expect(screen.queryByRole("textbox")).toBeNull();
    expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
    act(() => {
      window.history.replaceState(null, "", "/#pair=new-link");
      window.dispatchEvent(new HashChangeEvent("hashchange"));
    });
    expect(location.hash).toBe("");
    expect(engine.pair).toHaveBeenCalledExactlyOnceWith("new-link");
  });

  it.each([
    ["unavailable", /server couldn’t confirm account creation/i],
    ["setup", /server operator to enable member accounts/i],
  ] as const)("keeps names for retry (%s)", async (problem, message) => {
    const user = userEvent.setup();
    const invitation = {
      busy: false,
      problem: null,
      submit: vi.fn(),
      cancel: vi.fn(),
    };
    const engine = makeEngine({ status: "pairing", key: "", invitation });
    fake.set(engine);
    render(<App />);
    const name = screen.getByRole("textbox", { name: "Display name" });
    const handle = screen.getByRole("textbox", { name: "Username" });
    await user.type(name, " River ");
    await user.type(handle, "@River");
    await user.click(screen.getByRole("button", { name: "Create account" }));
    update({ invitation: { ...invitation, busy: true } });
    expect(name).toBeDisabled();
    expect(handle).toBeDisabled();
    update({ invitation: { ...invitation, problem } });
    expect(screen.getByRole("alert")).toHaveTextContent(message);
    expect(name).toHaveValue(" River ");
    expect(handle).toHaveValue("@River");
    expect(screen.queryByRole("button", { name: "Paste a link" })).toBeNull();
    expect(invitation.submit).toHaveBeenCalledOnce();
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(invitation.submit).toHaveBeenCalledTimes(2);
    expect(invitation.submit).toHaveBeenLastCalledWith({
      name: "River",
      username: "river",
    });
    expect(engine.pair).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(invitation.cancel).toHaveBeenCalledOnce();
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

    await user.click(screen.getByRole("button", { name: "Open Croffle" }));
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

  it("keeps reconnecting after dismissing a warning and warns on the next outage", async () => {
    const user = userEvent.setup();
    fake.set(makeEngine({ status: "offline", error: MESSAGES.limited }));
    render(<App />);

    expect(screen.getByText(MESSAGES.limited)).toHaveAttribute(
      "role",
      "status",
    );
    await user.click(screen.getByRole("button", { name: "Dismiss banner" }));
    expect(screen.queryByText(MESSAGES.limited)).not.toBeInTheDocument();
    expect(
      screen.getByRole("progressbar", { name: "Reconnecting" }),
    ).toBeVisible();

    update({ status: "online", error: null });
    update({ status: "offline", error: MESSAGES.limited });
    expect(screen.getByText(MESSAGES.limited)).toBeVisible();
  });

  it("leaves the workspace for pairing when unpaired or revoked", () => {
    render(<App />);
    expectQuietConnection();

    update({ status: "unpaired", error: null });
    expectQuietConnection();
    expect(document.title).toBe("Croffle");
    expect(
      screen.queryByRole("navigation", { name: "Chats" }),
    ).not.toBeInTheDocument();
    expect(signInPage()).toBeVisible();
    expect(screen.queryByRole("textbox")).toBeNull();

    update({ status: "online" });
    update({ status: "unpaired", error: MESSAGES.unauthorized });
    expectQuietConnection();
    expect(screen.getByRole("alert")).toHaveTextContent(MESSAGES.unauthorized);
    expect(signInPage()).toBeVisible();
    expect(screen.queryByRole("textbox")).toBeNull();
  });

  it("dismisses only the current request failure, not a new or repeated one", async () => {
    const user = userEvent.setup();
    const error = "The engine refused the request.";
    fake.set(makeEngine({ error }));
    render(<App />);

    expectQuietConnection();
    expect(screen.getByRole("alert")).toHaveTextContent(error);
    await user.click(screen.getByRole("button", { name: "Dismiss banner" }));
    await user.click(chatRow("Research", "Plans"));
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();

    update({ error: MESSAGES.limited });
    expect(screen.getByRole("alert")).toHaveTextContent(MESSAGES.limited);
    await user.click(screen.getByRole("button", { name: "Dismiss banner" }));
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();

    update({ error: null });
    update({ error: MESSAGES.limited });
    expect(screen.getByRole("alert")).toHaveTextContent(MESSAGES.limited);
  });

  it("announces consecutive failures even when the message never changes", async () => {
    const user = userEvent.setup();
    fake.set(makeEngine({ error: MESSAGES.limited, errorId: 1 }));
    render(<App />);

    await user.click(screen.getByRole("button", { name: "Dismiss banner" }));
    update({ error: MESSAGES.limited, errorId: 1 });
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();

    update({ error: MESSAGES.limited, errorId: 2 });
    expect(screen.getByRole("alert")).toHaveTextContent(MESSAGES.limited);
  });

  /** A message to chat `sessionId` that was not sent, tried at `sentAtMs`. */
  const failedIn = (sessionId: bigint, sentAtMs = 1): PendingSend => ({
    id: 2n ** 62n + sessionId,
    sessionId,
    text: "lunch?",
    images: [],
    imageCount: 0,
    sentAtMs,
    state: "failed",
    problem: MESSAGES.unconfirmed,
  });

  it("tells of a message not sent once, at the message while its chat shows", async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(chatRow("Research", "Plans"));
    update({ pending: [failedIn(21n)] });
    expect(
      within(screen.getByRole("log")).getByRole("alert"),
    ).toHaveTextContent(`Not sent. ${MESSAGES.unconfirmed}`);
    expect(screen.queryByRole("button", { name: "Dismiss banner" })).toBeNull();

    // Seen there, it is no news elsewhere.
    await user.click(chatRow("Inbox", "General"));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("names the chat of a message not sent while another shows, until the user opens it", async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(chatRow("Inbox", "General"));
    update({ pending: [failedIn(21n)] });
    const told = "A message to Research in “Plans” was not sent.";
    expect(screen.getByRole("alert")).toHaveTextContent(told);

    await user.click(chatRow("Research", "Plans"));
    expect(screen.queryByText(told)).toBeNull();
    await user.click(chatRow("Inbox", "General"));
    expect(screen.queryByRole("alert")).toBeNull();

    // Another try that fails is news again; dismissed, it is not.
    update({ pending: [failedIn(21n, 2)] });
    expect(screen.getByRole("alert")).toHaveTextContent(told);
    await user.click(screen.getByRole("button", { name: "Dismiss banner" }));
    expect(screen.queryByRole("alert")).toBeNull();
    update({ pending: [failedIn(21n, 3)] });
    expect(screen.getByRole("alert")).toHaveTextContent(told);
    update({ pending: [] });
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("tells of a message not sent on the chat list that covers its chat", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    fake.set(makeEngine({ tree: TEAM_TREE }));
    render(<App />);
    await user.click(chatRow("Inbox, Research", "Planning"));
    await user.click(screen.getByRole("button", { name: "Back to chats" }));
    update({ pending: [failedIn(31n)] });
    const told = "A message in “Planning” was not sent.";
    expect(screen.getByText(told)).toBeVisible();
    await user.click(chatRow("Inbox, Research", "Planning"));
    expect(screen.queryByText(told)).toBeNull();
    expect(within(screen.getByRole("log")).getByRole("alert")).toBeVisible();
  });

  it("uncovers chat search when Ctrl+K moves focus there", async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(chatRow("Research", "General"));
    await user.type(messageField(), "for later");
    update({ error: MESSAGES.limited });
    expect(screen.getByRole("alert")).toHaveTextContent(MESSAGES.limited);

    await user.keyboard("{Control>}k{/Control}plans");
    expect(chatSearch()).toHaveFocus();
    expect(chatSearch()).toHaveValue("plans");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(messageField()).toHaveValue("for later");
  });

  it("shows the engine error once in Inbox and keeps it when opening a chat", async () => {
    const user = userEvent.setup();
    vi.stubGlobal("fetch", (path: string) =>
      path === "/api/inbox"
        ? Promise.resolve(Response.json({ items: [] }))
        : Promise.reject(new TypeError("offline")),
    );
    render(<App />);
    await user.click(screen.getByRole("button", { name: "Open Inbox" }));
    expect(screen.getByRole("region", { name: "Inbox" })).toBeVisible();

    update({ error: MESSAGES.limited });
    expect(screen.getByRole("alert")).toHaveTextContent(MESSAGES.limited);
    expect(screen.getByText(MESSAGES.limited)).toBeVisible();

    update({ status: "offline" });
    expect(screen.getByText(MESSAGES.limited)).toHaveAttribute(
      "role",
      "status",
    );
    expect(
      screen.getByRole("progressbar", { name: "Reconnecting" }),
    ).toBeVisible();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();

    update({ status: "online" });
    await user.click(screen.getByRole("button", { name: "Back to chats" }));
    expect(screen.queryByRole("region", { name: "Inbox" })).toBeNull();
    expect(screen.getByRole("log")).toBeVisible();
    expect(screen.getByRole("alert")).toHaveTextContent(MESSAGES.limited);

    update({ error: null });
    expect(screen.queryByText(MESSAGES.limited)).not.toBeInTheDocument();
  });

  it("never renders the device key", async () => {
    const user = userEvent.setup();
    render(<App />);

    await openDevices(user);

    expect(screen.getByRole("list", { name: "Paired devices" })).toBeVisible();
    expect(document.body.innerHTML).not.toContain(FAKE_KEY);
  });
});

describe("Friends", () => {
  const profile = { id: "a".repeat(32), name: "Jo" };
  const guest = { id: "b".repeat(32), name: "Bo" };
  const shared = "c".repeat(32);
  const friend: Contact = {
    ...guest,
    username: "bo_here",
    status: "",
    avatar: "",
    relation: "friend",
    bots: [],
    sharing: [],
  };

  function directory(path: string, role = "owner", contacts = [friend]) {
    if (path === "/api/people")
      return Promise.resolve(
        Response.json({ profile, rooms: [], pending: [] }),
      );
    if (path === "/api/accounts") {
      const me = {
        ...profile,
        username: "jo_here",
        status: "",
        avatar: "",
        suspended: false,
        role,
      };
      const canInvite = role !== "member";
      return Promise.resolve(
        Response.json({
          me,
          members: canInvite ? [me] : [],
          can_invite: canInvite,
        }),
      );
    }
    if (path === "/api/social")
      return Promise.resolve(Response.json({ contacts }));
    if (path === "/api/federation")
      return Promise.resolve(
        Response.json({
          enabled: true,
          domain: "home.example.com",
          allowed: [],
          blocked: [],
        }),
      );
    return Promise.reject(new TypeError("offline"));
  }

  function friendChat(
    messages: readonly unknown[],
    ask?: "direct" | "delegated" | "shared",
    id = shared,
    status: "active" | "closed" = "active",
    // The engine's own title of a room nobody named.
    title = "Jo, Bo",
  ) {
    return Response.json({
      profile,
      rooms: [
        {
          me: profile.id,
          local: true,
          bot_id: ask === "delegated" ? 1 : null,
          revision: 0,
          room: {
            id,
            host: guest.id,
            ...(ask === "direct" ? { direct: true } : {}),
            title,
            status,
            messages,
            members: [
              {
                ...guest,
                bot: ask ? "Scout" : null,
                allow_bots: false,
              },
              {
                ...profile,
                bot: ask === "delegated" ? "Research" : null,
                allow_bots: false,
              },
            ],
          },
        },
      ],
      pending: [],
    });
  }

  it.each(["without bots", "on desktop", "on a phone", "via suggestion"])(
    "opens the shared room from New chat %s without sending a private draft",
    async (scenario) => {
      stubViewport(scenario !== "on a phone");
      const user = userEvent.setup();
      const noBots = scenario === "without bots";
      const resume = scenario === "via suggestion";
      const existing = { id: "d".repeat(32), title: "Jo and Bo" };
      if (noBots)
        fake.set(makeEngine({ bots: [], tree: { chats: [], folders: [] } }));
      const lookups: unknown[] = [];
      const sent: unknown[] = [];
      vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
        if (path === "/api/social" && typeof init.body === "string") {
          const body: unknown = JSON.parse(init.body);
          if (
            typeof body === "object" &&
            body !== null &&
            "op" in body &&
            body.op === "suggest"
          ) {
            lookups.push(body);
            return Promise.resolve(
              Response.json({ room: noBots ? null : existing }),
            );
          }
          sent.push(body);
          return Promise.resolve(Response.json({ room: shared }));
        }
        if (path === "/api/people" && (sent.length > 0 || !noBots))
          return Promise.resolve(
            friendChat([], undefined, sent.length > 0 ? shared : existing.id),
          );
        return directory(path);
      });
      render(<App />);
      if (!noBots) {
        await startNew(user);
        await user.type(messageField(), "Private notes");
        await user.click(recipients("Research"));
      }
      const search = await screen.findByRole("searchbox", {
        name: "Search friends and bots",
      });
      const picker = screen.queryByRole("dialog", { name: "New chat" });
      if (noBots) {
        expect(picker).toBeNull();
        expect(explorer()).toBeVisible();
      } else {
        expect(picker).toBeVisible();
        expect(picker).toContainElement(search);
      }
      expect(screen.queryByRole("textbox", { name: "Message" })).toBeNull();
      await user.type(search, "@bo_here{Enter}");
      // Selecting a friend leaves the private draft's bot IDs in the URL.
      if (!noBots) {
        expect(window.location.pathname + window.location.search).toBe(
          "/chats/new?bots=1",
        );
      }
      const start = screen.getByRole("button", { name: "Start new chat" });
      const open = { name: /Open existing chat/u };
      if (noBots) {
        expect(screen.queryByRole("button", open)).toBeNull();
        await user.click(start);
      } else {
        const suggestion = await screen.findByRole("button", open);
        expect(suggestion).toHaveAccessibleName(/Jo and Bo/u);
        expect(suggestion).toHaveTextContent("Open existing chat");
        expect(start).toBeEnabled();
        expect(sent).toEqual([]);
        if (resume) {
          update({
            tree: {
              ...TREE,
              folders: [{ id: 7, title: "Work", archived: true }],
              rooms: [{ id: 1, roomId: existing.id, folderId: 7 }],
            },
          });
          expect(screen.queryByRole("button", open)).toBeNull();
          expect(start).toBeEnabled();
          update({ tree: TREE });
        }
        await user.click(resume ? screen.getByRole("button", open) : start);
      }
      expect(lookups).toEqual([
        {
          op: "suggest",
          members: [
            { user: profile.id, bot_ids: [] },
            { user: guest.id, bot_ids: [] },
          ],
        },
      ]);
      expect(
        await screen.findByRole("textbox", { name: "Message everyone" }),
      ).toHaveValue("");
      expect(window.location.pathname + window.location.search).toBe(
        `/chats/shared/${resume ? existing.id : shared}`,
      );
      expect(newChat()).toBeNull();
      const create = {
        op: "chat",
        fresh: true,
        members: [{ user: guest.id, bot_id: null }],
        bot_id: null,
        title: "",
      };
      expect(sent).toEqual(resume ? [] : [create]);
      expect(fake.get().changeTree).not.toHaveBeenCalled();
      expect(fake.get().send).not.toHaveBeenCalled();
    },
  );

  it("switches directly between phone screens and returns from Settings to the same screen", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    vi.stubGlobal("fetch", (path: string) =>
      path === "/api/inbox"
        ? Promise.resolve(Response.json({ items: [] }))
        : directory(path),
    );
    render(<App />);
    expect(phoneButton("Chats")).toHaveAttribute("aria-current", "page");
    expect(
      within(explorer()).getByRole("heading", { name: "Chats" }),
    ).toBeVisible();
    expect(chatSearch()).toBeVisible();

    await user.click(phoneButton("Friends"));
    expect(phoneButton("Friends")).toHaveAttribute("aria-current", "page");
    expect(phoneButton("Chats")).not.toHaveAttribute("aria-current");
    await user.click(await screen.findByRole("button", { name: /@bo_here/u }));
    expect(phoneNavigation()).toBeNull();
    await user.click(screen.getByRole("button", { name: "Back to Friends" }));

    await user.click(phoneButton("Open Inbox"));
    expect(await screen.findByRole("heading", { name: "Inbox" })).toBeVisible();
    expect(phoneButton("Open Inbox")).toHaveAttribute("aria-current", "page");
    await user.click(phoneButton("Settings"));
    const settings = await phoneSettings();
    expectCurrentTab("Settings");
    expect(window.location.pathname).toBe("/settings");
    const pane = within(settings);
    expect(pane.getByRole("heading", { name: "Settings" })).toBeVisible();
    await user.click(pane.getByRole("button", { name: "General" }));
    expect(phoneNavigation()).toBeNull();
    await user.click(pane.getByRole("button", { name: "Dark" }));
    expect(document.documentElement).toHaveClass("dark");
    await user.click(pane.getByRole("button", { name: "Back to settings" }));
    expectCurrentTab("Settings");
    await user.click(phoneButton("Open Inbox"));
    expect(settings).not.toBeInTheDocument();
    expect(window.location.pathname).toBe("/chats/inbox");
    expectCurrentTab("Open Inbox");

    await user.click(phoneButton("Settings"));
    await user.click(phoneButton("Chats"));
    expect(window.location.pathname).toBe("/chats");
    expect(chatSearch()).toBeVisible();
    expect(phoneButton("Chats")).toHaveAttribute("aria-current", "page");
  });

  it("returns to Inbox from a shared message also after a reload, but not from a link to the room", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    const message = {
      id: "d".repeat(32),
      author: guest.id,
      kind: "message",
      target: null,
      reply_to: null,
      text: "Meet at noon?",
      via_bot: false,
    };
    const entry: Item = {
      id: `room:${shared}:${message.id}`,
      kind: "reply",
      title: "Lunch plans",
      body: message.text,
      room: shared,
      target: message.id,
      session: null,
      cursor: null,
      pending: false,
      read: true,
      count: 1,
      at: 1000,
      sender: { kind: "person", id: guest.id, name: "Bo" },
      chat: "Lunch plans",
      unread: 0,
      action: null,
    };
    vi.stubGlobal("fetch", (path: string) => {
      if (path === "/api/inbox")
        return Promise.resolve(Response.json({ items: [entry] }));
      if (path === "/api/people")
        return Promise.resolve(
          friendChat([message], undefined, shared, "active", "Lunch plans"),
        );
      return directory(path);
    });
    let page = render(<App />);
    await user.click(phoneButton("Open Inbox"));
    await user.click(
      await screen.findByRole("button", { name: /Lunch plans/u }),
    );
    expect(
      await screen.findByRole("log", { name: "Room messages" }),
    ).toHaveTextContent(message.text);
    expect(window.location.pathname).toBe(`/chats/shared/${shared}`);
    await user.click(screen.getByRole("button", { name: "Back to Inbox" }));
    expectCurrentTab("Open Inbox");
    await user.click(screen.getByRole("button", { name: /Lunch plans/u }));
    page.unmount();
    page = render(<App />);
    await screen.findByRole("log", { name: "Room messages" });
    expect(screen.getByRole("button", { name: "Back to Inbox" })).toBeVisible();
    page.unmount();
    window.history.replaceState(null, "", window.location.href);
    render(<App />);
    await screen.findByRole("log", { name: "Room messages" });
    await user.click(screen.getByRole("button", { name: "Back to chats" }));
    expectCurrentTab("Chats");
  });

  it.each([true, false])(
    "opens read-only history from a direct archive link without bots (wide: %s)",
    async (wide) => {
      stubViewport(wide);
      const user = userEvent.setup();
      fake.set(makeEngine({ bots: [], tree: { chats: [], folders: [] } }));
      const message = {
        id: "d".repeat(32),
        author: guest.id,
        kind: "message",
        target: null,
        reply_to: null,
        text: "Our last meeting",
        via_bot: false,
      };
      vi.stubGlobal("fetch", (path: string) =>
        path === "/api/people"
          ? Promise.resolve(friendChat([message], undefined, shared, "closed"))
          : directory(path),
      );
      window.history.replaceState(null, "", "/settings/archived-chats");
      render(<App />);
      const archive = within(
        await screen.findByRole("region", { name: "Archived chats" }),
      );
      const view = await archive.findByRole("button", {
        name: "View history: Bo",
      });
      expect(archive.queryByText("No archived chats.")).toBeNull();
      expect(archive.queryByText("Restore")).toBeNull();
      expect(archive.queryByText(message.text)).toBeNull();
      await user.click(view);
      expect(window.location.pathname).toBe(`/chats/shared/${shared}`);
      expect(
        screen.queryByRole("region", { name: "Archived chats" }),
      ).toBeNull();
      expect(
        await screen.findByRole("log", { name: "Room messages" }),
      ).toHaveTextContent(message.text);
      expect(
        screen.queryByRole("textbox", { name: "Message everyone" }),
      ).toBeNull();
      if (!wide) {
        await user.click(screen.getByRole("button", { name: "Back to chats" }));
      }
      expect(
        within(explorer()).queryByRole("button", { name: "Bo" }),
      ).toBeNull();
    },
  );

  it("hides an open shared chat until its ancestor folder is restored", async () => {
    stubViewport(true);
    const tree = (archived: boolean): ChatTree => ({
      ...TREE,
      folders: [
        { id: 1, title: "Work", archived },
        { id: 2, title: "Plans", parentId: 1, archived: false },
      ],
      rooms: [{ id: 1, roomId: shared, folderId: 2 }],
    });
    fake.set(makeEngine({ tree: tree(false) }));
    vi.stubGlobal("fetch", (path: string) =>
      path === "/api/people"
        ? Promise.resolve(friendChat([]))
        : directory(path),
    );
    window.history.replaceState(null, "", `/chats/shared/${shared}`);
    render(<App />);
    const messages = { name: "Room messages" };
    expect(await screen.findByRole("log", messages)).toBeVisible();
    update({ tree: tree(true) });
    expect(screen.queryByRole("log", messages)).toBeNull();
    expect(
      screen.getByRole("button", { name: "Open archived chats" }),
    ).toBeVisible();
    update({ tree: tree(false) });
    expect(await screen.findByRole("log", messages)).toBeVisible();
  });

  it("searches a shared chat by handle and marks new messages read on opening it", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    const messages: unknown[] = [];
    vi.stubGlobal("fetch", (path: string) =>
      path === "/api/people"
        ? Promise.resolve(friendChat(messages))
        : directory(path),
    );
    render(<App />);
    const rail = within(explorer());
    await rail.findByRole("button", { name: "Bo" });
    await user.type(chatSearch(), "@bo_here");
    const found = rail.getByRole("button", { name: "Bo" });
    expect(found).not.toHaveAccessibleDescription(/unread/u);
    messages.push({
      id: "d".repeat(32),
      author: guest.id,
      kind: "message",
      target: null,
      reply_to: null,
      text: "Meet at noon?",
      via_bot: false,
    });
    fireEvent(document, new Event("visibilitychange"));
    const updated = await rail.findByRole("button", {
      name: "Bo",
      description: /1 unread.*Meet at noon/u,
    });
    await user.click(updated);
    expect(window.location.pathname).toBe(`/chats/shared/${shared}`);
    expect(screen.getByRole("heading", { name: "Bo" })).toBeVisible();
    expect(phoneNavigation()).toBeNull();
    expect(
      screen.getByRole("log", { name: "Room messages" }),
    ).toHaveTextContent("Meet at noon?");
    expect(
      screen.getByRole("textbox", { name: "Message everyone" }),
    ).toHaveFocus();
    await user.click(screen.getByRole("button", { name: "Back to chats" }));
    expect(window.location.pathname).toBe("/chats");
    expect(updated).toHaveFocus();
    expect(updated).not.toHaveAccessibleDescription(/unread/u);
    expect(phoneButton("Chats")).toHaveAttribute("aria-current", "page");
  });

  it("badges all Chats, even behind a search or a closed folder, until read or removed", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    const badges: unknown[] = [];
    document.documentElement.dataset["croffleMac"] = "true";
    onTestFinished(() => {
      document.documentElement.removeAttribute("data-croffle-mac");
      clearMocks();
    });
    mockIPC((command, args) => {
      if (command === "macos_notifications")
        return { send_token: null, local: true };
      if (command === "set_unread_count") badges.push(args);
      return null;
    });
    const messages: unknown[] = [];
    let status: "active" | "closed" = "active";
    vi.stubGlobal("fetch", (path: string) => {
      if (path === "/api/notifications")
        return Promise.resolve(
          Response.json({ gateway: null, enabled: false }),
        );
      if (path === "/api/people")
        return Promise.resolve(friendChat(messages, undefined, shared, status));
      return directory(path);
    });
    const reply = (cursor: bigint, sessionId: bigint) =>
      create(EventSchema, {
        kind: "assistant",
        cursor,
        botId: 1n,
        sessionId,
        text: "Reply",
      });
    const past = reply(1n, 21n);
    fake.set(makeEngine({ tree: TEAM_TREE, events: [past] }));
    localStorage.setItem("croffle.compact-chats", "true");
    render(<App />);
    const rail = within(explorer());
    await rail.findByRole("button", { name: /^Bo,/u });
    await user.click(rail.getByRole("button", { name: "Weekly" }));
    await user.type(chatSearch(), "@bo_here");
    expect(badges.at(-1)).toEqual({ count: 0 });

    update({
      events: [
        past,
        reply(2n, 21n),
        reply(3n, 21n),
        reply(4n, 32n),
        reply(5n, 99n),
      ],
    });
    const post = {
      kind: "message",
      target: null,
      reply_to: null,
      text: "Hello",
      via_bot: false,
    };
    messages.push(
      { ...post, id: "d".repeat(32), author: profile.id },
      { ...post, id: "e".repeat(32), author: guest.id },
    );
    fireEvent(document, new Event("visibilitychange"));
    const sharedRow = await rail.findByRole("button", {
      name: /^Bo,/u,
      description: /1 unread/u,
    });
    await waitFor(() => {
      expect(badges.at(-1)).toEqual({ count: 4 });
    });
    await user.click(sharedRow);
    await waitFor(() => {
      expect(badges.at(-1)).toEqual({ count: 3 });
    });
    update({
      tree: {
        chats: TEAM_TREE.chats.filter((chat) => chat.id !== 21),
        folders: [{ id: 7, title: "Weekly", archived: true }],
      },
    });
    await waitFor(() => {
      expect(badges.at(-1)).toEqual({ count: 0 });
    });

    await user.click(screen.getByRole("button", { name: "Back to chats" }));
    messages.push({ ...post, id: "f".repeat(32), author: guest.id });
    fireEvent(document, new Event("visibilitychange"));
    await waitFor(() => {
      expect(badges.at(-1)).toEqual({ count: 1 });
    });
    status = "closed";
    fireEvent(document, new Event("visibilitychange"));
    await waitFor(() => {
      expect(badges.at(-1)).toEqual({ count: 0 });
    });
    expect(rail.queryByRole("button", { name: /^Bo,/u })).toBeNull();
  });

  it.each(["one bot", "multiple bots"])(
    "shows a private request only in the addressed bot's direct chat and drops it on re-pairing (%s)",
    async (scenario) => {
      const user = userEvent.setup();
      const multi = scenario === "multiple bots";
      const mine = multi
        ? {
            bot: null,
            bots: [
              { id: 1, name: "Research", allow_bots: false },
              { id: 2, name: "Inbox", allow_bots: false },
            ],
          }
        : { bot: "Inbox" };
      fake.set(makeEngine({ tree: TEAM_TREE }));
      window.history.replaceState(null, "", "/chats/31");
      vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
        const paired =
          new Headers(init.headers).get("Authorization") ===
          `Bearer ${FAKE_KEY}`;
        if (path === "/api/people" && paired) {
          return Promise.resolve(
            Response.json({
              profile,
              rooms: [
                {
                  me: profile.id,
                  ...(multi ? { local: true, bot_id: 1 } : { bot_id: 2 }),
                  revision: 0,
                  room: {
                    id: shared,
                    host: guest.id,
                    title: "Planning together",
                    status: "active",
                    messages: [],
                    members: [
                      { ...profile, ...mine, allow_bots: false },
                      { ...guest, bot: null, allow_bots: false },
                    ],
                  },
                },
              ],
              pending: [
                {
                  room: shared,
                  request: "d".repeat(32),
                  requester: guest.id,
                  via_bot: false,
                  ...(multi ? { target_bot: 2 } : {}),
                  question: "When can Jo meet?",
                  draft: "Private suggestion",
                },
              ],
            }),
          );
        }
        return Promise.reject(new TypeError("offline"));
      });
      render(<App />);
      const controls = within(
        screen.getByRole("group", { name: "App controls" }),
      );
      await controls.findByRole("button", { name: "Friends, 1 pending" });
      // The group lead is Inbox. A group is not the owner's private chat.
      expect(screen.queryByDisplayValue("Private suggestion")).toBeNull();
      await user.click(chatRow("Research", "General"));
      expect(screen.queryByDisplayValue("Private suggestion")).toBeNull();
      await user.click(chatRow("Inbox", "General"));
      expect(
        await screen.findByDisplayValue("Private suggestion"),
      ).toBeVisible();
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(messageField()).toHaveValue("");
      expect(fake.get().send).not.toHaveBeenCalled();
      update({ key: "a-different-test-pairing" });
      expect(screen.queryByDisplayValue("Private suggestion")).toBeNull();
      expect(screen.queryByText("Planning together")).toBeNull();
      expect(screen.getByRole("button", { name: "Friends" })).toBeVisible();
    },
  );

  it.each(["inbox", "people", "leave"] as const)(
    "keeps a confirmed 1:1 question out of Chats and returns only from its review (%s)",
    async (origin) => {
      const user = userEvent.setup();
      const request = "d".repeat(32);
      const entry: Item = {
        id: `room:${shared}:${request}`,
        kind: "request",
        title: "Bo · Inbox",
        body: "Asked your bot to check with you.",
        room: shared,
        target: request,
        session: null,
        cursor: null,
        pending: true,
        read: true,
        count: 1,
        at: 1000,
        sender: { kind: "person", id: null, name: "Bo" },
        chat: "Inbox",
        unread: 0,
        action: null,
      };
      const review = {
        me: profile.id,
        local: true,
        bot_id: 2,
        revision: 0,
        room: {
          id: shared,
          direct: true,
          host: guest.id,
          title: "Jo and Bo",
          status: "active",
          messages: [],
          members: [
            { ...guest, bot: null, allow_bots: false },
            { ...profile, bot: "Inbox", allow_bots: false },
          ],
        },
      };
      const question = {
        room: shared,
        request,
        requester: guest.id,
        via_bot: false,
        question: "When can Jo meet?",
        draft: "",
      };
      let pending = true;
      let finish: () => void = () => undefined;
      const decision = new Promise<void>((done) => {
        finish = done;
      });
      const sent: unknown[] = [];
      vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
        if (path === "/api/inbox")
          return Promise.resolve(
            Response.json({ items: pending ? [entry] : [] }),
          );
        if (path !== "/api/people") return directory(path);
        if (typeof init.body === "string") {
          sent.push(JSON.parse(init.body));
          return decision.then(() => {
            pending = false;
            return Response.json({});
          });
        }
        return Promise.resolve(
          Response.json({
            profile,
            rooms: pending ? [review] : [],
            pending: pending ? [question] : [],
          }),
        );
      });
      const start = origin === "people" ? "/chats/people" : "/chats/inbox";
      window.history.replaceState(null, "", start);
      render(<App />);
      await screen.findByRole("button", { name: "Friends, 1 pending" });
      expect(
        within(explorer()).queryByRole("button", { name: /^(?:Bo|Inbox),/u }),
      ).toBeNull();
      const page = within(screen.getByRole("main"));
      const list =
        origin === "people"
          ? page
          : within(screen.getByRole("region", { name: "Inbox" }));
      await user.click(
        await list.findByRole("button", { name: /private request/iu }),
      );
      const reply = await page.findByRole("textbox", { name: "Bot reply" });
      expect(reply).toHaveValue("");
      expect(page.getByText(question.question)).toBeVisible();
      expect(page.queryByRole("log")).toBeNull();
      expect(page.queryByRole("textbox", { name: /^Message/u })).toBeNull();
      const allow = page.getByRole("button", { name: "Allow once" });
      expect(allow).toBeDisabled();
      await user.type(reply, "Friday at noon.");
      await user.click(allow);
      expect(sent).toEqual([
        {
          op: "resolve",
          room: shared,
          request,
          action: "once",
          text: "Friday at noon.",
        },
      ]);
      if (origin === "leave") {
        await user.click(screen.getByRole("button", { name: "Close Inbox" }));
        await user.click(chatRow("Research", "General"));
      }
      finish();
      await screen.findByRole("button", { name: "Friends" });
      await waitFor(() => {
        expect(window.location.pathname).toBe(
          origin === "leave" ? "/chats/11" : start,
        );
      });
      expect(screen.queryByDisplayValue("Friday at noon.")).toBeNull();
    },
  );

  it("dismisses the phone keyboard without opening or clearing a friend match", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    vi.stubGlobal("fetch", (path: string) => directory(path));
    render(<App />);
    await user.click(phoneButton("Friends"));
    const search = await screen.findByRole("searchbox", {
      name: "Search friends",
    });
    await user.type(search, "@bo");
    document.documentElement.toggleAttribute("data-keyboard-open", true);
    onTestFinished(() => {
      document.documentElement.removeAttribute("data-keyboard-open");
    });
    await user.keyboard("{Enter}");
    expect(search).not.toHaveFocus();
    expect(search).toHaveValue("@bo");
    expect(screen.queryByText("My profile")).toBeNull();
    await user.click(screen.getByRole("button", { name: /@bo_here/u }));
    await user.click(screen.getByRole("button", { name: "Back to Friends" }));
    const restored = screen.getByRole("searchbox", { name: "Search friends" });
    expect(restored).toHaveValue("@bo");
    await user.clear(restored);
    expect(screen.getByText("My profile")).toBeVisible();
  });

  it("backs out of a contact without leaving the filtered Friends tab", async () => {
    stubViewport(false);
    document.documentElement.dataset["croffleIos"] = "true";
    onTestFinished(() => {
      delete document.documentElement.dataset["croffleIos"];
    });
    const user = userEvent.setup();
    vi.stubGlobal("fetch", (path: string) => directory(path));
    render(<App />);
    await user.click(phoneButton("Friends"));
    const search = await screen.findByRole("searchbox", {
      name: "Search friends",
    });
    await user.type(search, "@bo");
    await user.click(screen.getByRole("button", { name: /@bo_here/u }));
    const pane = screen.getByRole("main");
    swipeFromEdge(pane, RETURNED);
    expect(
      screen.getByRole("button", { name: "Back to Friends" }),
    ).toBeVisible();
    swipeFromEdge(pane, ACROSS);
    expectCurrentTab("Friends");
    expect(screen.getByRole("heading", { name: "Friends" })).toHaveFocus();
    expect(
      screen.getByRole("searchbox", { name: "Search friends" }),
    ).toHaveValue("@bo");
    swipeFromEdge(screen.getByRole("main"), ACROSS);
    expectCurrentTab("Friends");
    expect(window.location.pathname).toBe("/chats/people");
    expect(
      screen.getByRole("searchbox", { name: "Search friends" }),
    ).toHaveValue("@bo");
  });

  it("keeps a friend search on return without listing private bots or server controls", async () => {
    const user = userEvent.setup();
    vi.stubGlobal("fetch", (path: string) => directory(path));
    render(<App />);
    const entry = screen.getByRole("button", { name: "Friends" });
    await user.click(entry);
    expect(entry).toHaveAttribute("aria-current", "page");
    expect(window.location.pathname).toBe("/chats/people");
    expect(screen.queryByRole("dialog")).toBeNull();
    const pane = within(screen.getByRole("main"));
    const search = await pane.findByRole("searchbox", {
      name: "Search friends",
    });
    expect(
      pane.queryByText(/^(?:Inbox|Research|Members|Federation)$/u),
    ).toBeNull();
    await user.type(search, "@BO");
    await user.click(pane.getByRole("button", { name: /@bo_here/u }));
    expect(pane.getByRole("button", { name: "Message" })).toBeEnabled();
    expect(pane.getByRole("button", { name: "Share bots" })).toBeEnabled();
    expect(pane.queryByRole("button", { name: /^Stop sharing /u })).toBeNull();
    expect(pane.queryByText(/^(?:Inbox|Research)$/u)).toBeNull();
    await user.click(pane.getByRole("button", { name: "Back to Friends" }));
    const restored = pane.getByRole("searchbox", { name: "Search friends" });
    expect(restored).toHaveValue("@BO");
    await user.clear(restored);
    await user.type(restored, "Research");
    expect(pane.queryByRole("button", { name: /@bo_here/u })).toBeNull();
    expect(pane.queryByText("Research")).toBeNull();
  });

  const research = { bot_id: 1 };
  const inbox = { bot_id: 2 };

  const newcomer = { id: "e".repeat(32), name: "Eli" };
  const separate = "f".repeat(32);
  const known = [
    { user: guest.id, bot_ids: [7] },
    { user: profile.id, bot_ids: [] },
  ];

  function pendingResponse() {
    let finish!: (response: Response) => void;
    const pending = new Promise<Response>((resolve) => {
      finish = resolve;
    });
    return { pending, finish };
  }

  async function openAdditions(
    direct: boolean,
    includeInbox = false,
    sending?: Promise<Response>,
  ) {
    const user = userEvent.setup();
    const scout = { id: 7, name: "Scout" };
    const guide = { id: 8, name: "Guide" };
    const contacts = [
      { ...friend, bots: direct ? [scout, guide] : [], sharing: [research] },
      { ...friend, ...newcomer, username: "eli_here", sharing: [inbox] },
    ];
    const post = {
      id: "d".repeat(32),
      kind: "message",
      author: profile.id,
      via_bot: false,
      target: direct ? guest.id : null,
      text: "Earlier question",
      reply_to: null,
    };
    const me = { ...profile, bot: null, allow_bots: false };
    const owner = { ...guest, bot: scout.name, allow_bots: false };
    const original = {
      id: shared,
      host: guest.id,
      title: "Jo, Bo",
      direct,
      status: "active",
      members: [owner, me],
      messages: [post],
    };
    const local = {
      me: profile.id,
      local: true,
      bot_id: null,
      revision: 0,
      room: original,
    };
    const expanded = direct
      ? {
          ...local,
          room: {
            ...original,
            members: [
              {
                ...guest,
                bot: null,
                allow_bots: false,
                bots: [scout, guide].map((bot) => ({
                  ...bot,
                  allow_bots: false,
                })),
              },
              me,
            ],
            messages: [{ ...post, target_bot: scout.id }],
          },
        }
      : {
          ...local,
          bot_id: 1,
          room: {
            ...original,
            title: "Jo, Bo and Eli",
            members: [
              owner,
              {
                ...me,
                bots: [
                  { id: 1, name: "Research", allow_bots: false },
                  { id: 2, name: "Inbox", allow_bots: false },
                ],
              },
              { ...newcomer, bot: null, allow_bots: false },
            ],
          },
        };
    const group = {
      ...local,
      bot_id: includeInbox ? 2 : null,
      room: {
        ...original,
        id: separate,
        direct: false,
        members: [owner, includeInbox ? { ...me, bot: "Inbox" } : me],
        messages: [],
      },
    };
    const sent: unknown[] = [];
    let rooms: unknown[] = [local];
    const posts: unknown[] = [];
    const { pending, finish } = pendingResponse();
    vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
      if (path === "/api/people") {
        if (sending && typeof init.body === "string") {
          posts.push(JSON.parse(init.body));
          return sending.then((response) => {
            if (response.ok)
              original.messages.push({
                ...post,
                id: "1".repeat(32),
                text: "On my way",
              });
            return response;
          });
        }
        return Promise.resolve(Response.json({ profile, rooms, pending: [] }));
      }
      if (path === "/api/social" && typeof init.body === "string") {
        const body: unknown = JSON.parse(init.body);
        sent.push(body);
        if (sent.length === 1)
          return Promise.resolve(Response.json({ members: known }));
        return pending;
      }
      return directory(path, "member", contacts);
    });
    window.history.replaceState(null, "", `/chats/shared/${shared}`);
    render(<App />);
    const title = await screen.findByRole("heading", {
      name: direct ? "Scout" : "Bo · Scout",
    });
    const details = within(title).getByRole("button", {
      name: direct ? "Scout Chat details" : /Chat details/u,
    });
    if (sending) {
      await user.type(
        screen.getByRole("textbox", {
          name: direct ? "Message Scout" : "Message everyone",
        }),
        "On my way",
      );
      await user.click(screen.getByRole("button", { name: "Send message" }));
      expect(posts).toEqual([
        expect.objectContaining({
          op: "send",
          room: shared,
          text: "On my way",
        }),
      ]);
    }
    await user.click(details);
    const panel = within(screen.getByRole("region", { name: "Chat details" }));
    if (direct) {
      expect(panel.getByText(/Bot owner:/u)).toHaveTextContent("Bot owner: Bo");
    }
    await user.click(
      await panel.findByRole("button", { name: "Add people or bots" }),
    );
    return {
      user,
      title,
      sent,
      select: async (name: RegExp) => {
        const choice = await screen.findByRole("checkbox", { name });
        await user.click(choice);
        expect(choice).toBeChecked();
      },
      resolve: (outcome: "expand" | "chat" | "forbidden") => {
        if (outcome === "forbidden") {
          finish(Response.json({ error: "forbidden" }, { status: 403 }));
          return;
        }
        rooms = outcome === "chat" ? [local, group] : [expanded];
        finish(Response.json({ room: outcome === "chat" ? separate : shared }));
      },
    };
  }

  it("allows selection during a post but waits for a fresh click to add members", async () => {
    const { pending: sending, finish } = pendingResponse();
    const { user, select, sent, resolve } = await openAdditions(
      false,
      false,
      sending,
    );
    await select(/@eli_here/u);
    const dialog = within(
      screen.getByRole("dialog", { name: "Add people or bots" }),
    );
    const add = dialog.getByRole("button", { name: "Add" });
    expect(add).toBeDisabled();
    finish(Response.json({}));
    await waitFor(() => {
      expect(add).toBeEnabled();
    });
    expect(dialog.getByRole("checkbox", { name: /@eli_here/u })).toBeChecked();
    expect(sent).toEqual([{ op: "roster", room: shared }]);
    await user.dblClick(add);
    expect(sent.slice(1)).toEqual([
      {
        op: "expand",
        room: shared,
        known,
        members: [...known, { user: newcomer.id, bot_ids: [] }],
        history: true,
      },
    ]);
    resolve("forbidden");
    await screen.findByText(/^Everyone must be friends/u);
    await user.click(dialog.getByRole("button", { name: "Cancel" }));
    await user.click(screen.getByRole("button", { name: "Back to chat" }));
    expect(
      await screen.findByRole("log", { name: "Room messages" }),
    ).toHaveTextContent("On my way");
  });

  it("does not start a separate group when a pending private message fails", async () => {
    const { pending: sending, finish } = pendingResponse();
    const { user, select, sent } = await openAdditions(true, false, sending);
    await select(/Bo.*@bo_here/u);
    const start = screen.getByRole("button", { name: "Start new chat" });
    expect(start).toBeDisabled();
    finish(Response.json({ error: "forbidden" }, { status: 403 }));
    await waitFor(() => {
      expect(start).toBeEnabled();
    });
    expect(sent).toEqual([{ op: "roster", room: shared }]);
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    await user.click(screen.getByRole("button", { name: "Back to chat" }));
    expect(
      await screen.findByRole("textbox", { name: "Message Scout" }),
    ).toHaveValue("On my way");
  });

  it.each(["expand", "forbidden"] as const)(
    "adds a friend and two bots in one click with full history and room-only access (%s)",
    async (outcome) => {
      const { user, title, sent, select, resolve } = await openAdditions(false);
      const dialog = screen.getByRole("dialog", { name: "Add people or bots" });
      const add = await within(dialog).findByRole("button", { name: "Add" });
      expect(add).toBeDisabled();
      expect(dialog).not.toHaveTextContent(/full chat history/u);
      await select(/@eli_here/u);
      await select(/Research.*You/u);
      await select(/Inbox.*You/u);
      expect(dialog).toHaveAccessibleDescription(
        /New members can see the full chat history\./u,
      );
      expect(sent).toEqual([{ op: "roster", room: shared }]);
      await user.click(add);
      expect(sent.slice(1)).toEqual([
        {
          op: "expand",
          room: shared,
          known,
          members: [
            { user: guest.id, bot_ids: [7] },
            { user: profile.id, bot_ids: [1, 2] },
            { user: newcomer.id, bot_ids: [] },
          ],
          history: true,
        },
      ]);
      expect(title).toBeInTheDocument();
      expect(title).toHaveTextContent("Bo · Scout");
      resolve(outcome);
      if (outcome === "forbidden") {
        await screen.findByText(/^Everyone must be friends/u);
        expect(title).toBeInTheDocument();
        expect(title).toHaveTextContent("Bo · Scout");
        expect(sent).toHaveLength(2);
      } else {
        await screen.findByRole("textbox", { name: "Message everyone" });
        expect(
          screen.getByRole("heading", { name: "Jo, Bo and Eli" }),
        ).toBeVisible();
      }
      expect(window.location.pathname).toBe(`/chats/shared/${shared}`);
      expect(document.body).toHaveTextContent("Earlier question");
    },
  );

  it("adds a second bot from the same owner without inviting the owner to private Ask", async () => {
    const { user, sent, select, resolve } = await openAdditions(true);
    await select(/Guide.*@bo_here/u);
    const dialog = screen.getByRole("dialog", { name: "Add people or bots" });
    expect(dialog).toHaveAccessibleDescription(/Private chat/u);
    expect(dialog).not.toHaveTextContent(/full chat history/u);
    expect(
      within(dialog).getByRole("checkbox", { name: /Bo.*@bo_here/u }),
    ).not.toBeChecked();
    expect(sent).toEqual([{ op: "roster", room: shared }]);
    await user.click(within(dialog).getByRole("button", { name: "Add bots" }));
    expect(sent.slice(1)).toEqual([
      {
        op: "expand",
        room: shared,
        known,
        members: [
          { user: guest.id, bot_ids: [7, 8] },
          { user: profile.id, bot_ids: [] },
        ],
        history: true,
      },
    ]);
    resolve("expand");
    await screen.findByRole("textbox", { name: "Message all 2 bots" });
    expect(
      screen.getByRole("button", { name: "Scout, Guide 2 bots Chat details" }),
    ).toBeVisible();
    expect(window.location.pathname).toBe(`/chats/shared/${shared}`);
    expect(
      screen.getByRole("log", { name: "Direct messages" }),
    ).toHaveTextContent("Earlier question");
  });

  it.each([false, true])(
    "starts a fresh group in one step and leaves private Ask history behind (include my unshared bot: %s)",
    async (includeInbox) => {
      const { user, sent, select, resolve } = await openAdditions(
        true,
        includeInbox,
      );
      if (includeInbox) await select(/Inbox.*You/u);
      else await select(/Bo.*@bo_here/u);
      const dialog = screen.getByRole("dialog", { name: "Add people or bots" });
      expect(sent).toEqual([{ op: "roster", room: shared }]);
      await user.click(
        within(dialog).getByRole("button", { name: "Start new chat" }),
      );
      expect(sent.slice(1)).toEqual([
        {
          op: "chat",
          fresh: true,
          members: [{ user: guest.id, bot_id: 7 }],
          bot_id: includeInbox ? 2 : null,
          title: "",
        },
      ]);
      expect(window.location.pathname).toBe(`/chats/shared/${shared}`);
      resolve("chat");
      await screen.findByRole("textbox", { name: "Message everyone" });
      expect(window.location.pathname).toBe(`/chats/shared/${separate}`);
      expect(
        screen.getByRole("log", { name: "Room messages" }),
      ).not.toHaveTextContent("Earlier question");
    },
  );

  it.each(["direct", "reopen", "delegated"] as const)(
    "opens the right chat and identifies shared messages when asking a friend's bot (%s)",
    async (ask) => {
      const user = userEvent.setup();
      const contact = {
        ...friend,
        bots: [{ id: 7, name: "Scout" }],
        sharing: [research],
      };
      const sent: unknown[] = [];
      vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
        if (path === "/api/social" && typeof init.body === "string") {
          sent.push(JSON.parse(init.body));
          return Promise.resolve(Response.json({ room: shared }));
        }
        if (path === "/api/people") {
          if (ask === "reopen") {
            const etag = '"existing"';
            if (new Headers(init.headers).get("If-None-Match") === etag)
              return Promise.resolve(new Response(null, { status: 304 }));
            const response = friendChat([], "direct");
            response.headers.set("ETag", etag);
            return Promise.resolve(response);
          }
          if (sent.length > 0) return Promise.resolve(friendChat([], ask));
        }
        return directory(path, "member", [contact]);
      });
      window.history.replaceState(null, "", "/chats/people");
      render(<App />);
      const pane = within(screen.getByRole("main"));
      await user.click(await pane.findByRole("button", { name: /@bo_here/u }));
      const direct = ask !== "delegated";
      if (!direct) {
        await pickOption(
          user,
          pane.getByRole("combobox", { name: "Ask as" }),
          "Research",
        );
      }
      const button = pane.getByRole("button", {
        name: direct ? "Ask Scout 1:1" : "Ask Scout Shared chat",
      });
      await user.click(button);
      expect(
        await screen.findByRole("textbox", {
          name: direct ? "Message Scout" : "Message everyone",
        }),
      ).toBeVisible();
      expect(window.location.pathname).toBe(`/chats/shared/${shared}`);
      expect(sent).toEqual([
        {
          op: "chat",
          title: "",
          members: [{ user: guest.id, bot_id: 7 }],
          bot_id: direct ? null : 1,
          ...(direct ? { direct: true } : {}),
        },
      ]);
      if (direct) {
        expect(screen.getByRole("heading", { name: "Scout" })).toBeVisible();
        expect(
          screen.queryByRole("combobox", { name: "Ask a bot" }),
        ).toBeNull();
      }
    },
  );

  it("asks only the selected bots of one friend in a private chat by keyboard", async () => {
    const user = userEvent.setup();
    const scout = { id: 7, name: "Scout" };
    const guide = { id: 3, name: "Guide" };
    const contact = {
      ...friend,
      bots: [scout, { ...scout, id: 8 }, guide],
      sharing: [research],
    };
    const sent: unknown[] = [];
    vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
      if (path === "/api/social" && typeof init.body === "string") {
        sent.push(JSON.parse(init.body));
        return Promise.resolve(Response.json({ room: shared }));
      }
      if (path === "/api/people" && sent.length > 0)
        return Promise.resolve(
          Response.json({
            profile,
            rooms: [
              {
                me: profile.id,
                local: true,
                bot_id: null,
                revision: 0,
                room: {
                  id: shared,
                  host: profile.id,
                  direct: true,
                  title: "",
                  status: "active",
                  messages: [],
                  members: [
                    {
                      ...guest,
                      bot: null,
                      allow_bots: false,
                      bots: [guide, scout].map((bot) => ({
                        ...bot,
                        allow_bots: false,
                      })),
                    },
                    { ...profile, bot: null, allow_bots: false },
                  ],
                },
              },
            ],
            pending: [],
          }),
        );
      return directory(path, "member", [contact]);
    });
    window.history.replaceState(null, "", "/chats/people");
    render(<App />);
    const pane = within(screen.getByRole("main"));
    await user.click(await pane.findByRole("button", { name: /@bo_here/u }));
    const sender = pane.getByRole("combobox", { name: "Ask as" });
    await pickOption(user, sender, "Research");
    expect(
      pane.getByRole("button", { name: "Ask Scout (1) Shared chat" }),
    ).toBeEnabled();
    expect(
      pane.queryByRole("button", { name: "Ask multiple bots" }),
    ).toBeNull();
    await pickOption(user, sender, "Myself");
    expect(
      pane.getByRole("button", { name: "Ask Scout (1) 1:1" }),
    ).toBeEnabled();
    const open = pane.getByRole("button", { name: "Ask multiple bots" });
    expect(pane.getByText(/Private.*@bo_here/u)).toBeVisible();
    open.focus();
    await user.keyboard("{Enter}{Tab}[Space]");
    expect(
      pane.getByRole("button", { name: "Scout (1)", pressed: true }),
    ).toHaveFocus();
    expect(pane.getByRole("button", { name: "Start chat" })).toBeDisabled();
    await user.keyboard("{Tab}[Space][Space]{Tab}[Space]{Tab}");
    expect(
      pane.getByRole("button", { name: "Start chat with 2 bots" }),
    ).toHaveFocus();
    await user.keyboard("{Enter}");
    expect(
      await screen.findByRole("textbox", { name: "Message all 2 bots" }),
    ).toBeVisible();
    expect(window.location.pathname).toBe(`/chats/shared/${shared}`);
    expect(sent).toEqual([
      {
        op: "chat",
        direct: true,
        title: "",
        members: [{ user: guest.id, bot_id: null, bot_ids: [3, 7] }],
        bot_id: null,
      },
    ]);
  });

  it("cancels a private bot selection and refuses a stale subset after revocation", async () => {
    const user = userEvent.setup();
    const contact = {
      ...friend,
      bots: Array.from({ length: 9 }, (_, index) => ({
        id: index + 1,
        name: `Helper ${String(index + 1)}`,
      })),
    };
    const sent: unknown[] = [];
    vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
      if (path === "/api/social" && typeof init.body === "string")
        sent.push(JSON.parse(init.body));
      return directory(path, "member", [contact]);
    });
    window.history.replaceState(null, "", "/chats/people");
    render(<App />);
    const pane = within(screen.getByRole("main"));
    await user.click(await pane.findByRole("button", { name: /@bo_here/u }));
    const open = pane.getByRole("button", { name: "Ask multiple bots" });
    await user.click(open);
    await user.click(pane.getByRole("button", { name: "Helper 1" }));
    await user.keyboard("{Escape}");
    expect(open).toHaveFocus();
    await user.click(open);
    const picker = within(
      pane.getByRole("group", { name: "Ask multiple bots" }),
    );
    expect(
      picker.getByRole("button", { name: "Helper 1", pressed: false }),
    ).toBeEnabled();
    for (const { name } of contact.bots.slice(0, 8)) {
      await user.click(picker.getByRole("button", { name }));
    }
    expect(picker.getByRole("button", { name: "Helper 9" })).toBeDisabled();
    const start = picker.getByRole("button", {
      name: "Start chat with 8 bots",
    });
    expect(start).toBeEnabled();
    contact.bots.shift();
    fireEvent(document, new Event("visibilitychange"));
    expect(await picker.findByRole("alert")).toHaveTextContent(/changed/u);
    expect(start).toBeDisabled();
    await user.click(picker.getByRole("button", { name: "Cancel" }));
    expect(pane.queryByRole("button", { name: "Ask Helper 1 1:1" })).toBeNull();
    expect(
      pane.getByRole("button", { name: "Ask Helper 2 1:1" }),
    ).toBeEnabled();
    expect(sent).toEqual([]);
  });

  it.each([
    { status: 400, warning: /didn’t accept.*1:1/iu },
    { status: 403, warning: /no access.*refresh/iu },
    { status: 200, warning: /could not verify.*1:1/iu },
  ])(
    "keeps Ask on the contact rather than opening a shared chat when 1:1 fails (HTTP $status)",
    async ({ status, warning }) => {
      const user = userEvent.setup();
      const contact = {
        ...friend,
        bots: [{ id: 7, name: "Scout" }],
      };
      const direct = "d".repeat(32);
      const sent: unknown[] = [];
      vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
        if (path === "/api/social" && typeof init.body === "string") {
          sent.push(JSON.parse(init.body));
          if (sent.length > 1)
            return Promise.resolve(Response.json({ room: direct }));
          if (status === 200)
            return Promise.resolve(Response.json({ room: shared }));
          if (status === 403) contact.bots = [];
          // Engines that predate 1:1 reject the unknown `direct` field.
          const error = status === 400 ? "invalid" : "forbidden";
          return Promise.resolve(Response.json({ error }, { status }));
        }
        if (path === "/api/people") {
          if (sent.length > 1)
            return Promise.resolve(friendChat([], "direct", direct));
          if (status === 200) return Promise.resolve(friendChat([], "shared"));
        }
        return directory(path, "member", [contact]);
      });
      window.history.replaceState(null, "", "/chats/people");
      render(<App />);
      const pane = within(screen.getByRole("main"));
      await user.click(await pane.findByRole("button", { name: /@bo_here/u }));
      const ask = { name: "Ask Scout 1:1" };
      await user.click(pane.getByRole("button", ask));
      const alert = await screen.findByRole("alert");
      expect(alert).toHaveTextContent(warning);
      expect(window.location.pathname).toBe("/chats/people");
      expect(pane.getByRole("button", ask)).toBeEnabled();
      const request = {
        op: "chat",
        title: "",
        members: [{ user: guest.id, bot_id: 7 }],
        bot_id: null,
        direct: true,
      };
      expect(sent).toEqual([request]);

      if (status === 403) {
        await user.click(
          within(alert).getByRole("button", { name: "Refresh" }),
        );
        await waitFor(() => {
          expect(pane.queryByRole("button", ask)).toBeNull();
        });
        expect(pane.getByRole("button", { name: "Message" })).toBeEnabled();
        expect(sent).toEqual([request]);
        return;
      }

      await user.click(pane.getByRole("button", ask));
      expect(
        await screen.findByRole("textbox", { name: "Message Scout" }),
      ).toBeVisible();
      expect(window.location.pathname).toBe(`/chats/shared/${direct}`);
      expect(sent).toEqual([request, request]);
      expect(alert).not.toBeInTheDocument();
    },
  );

  async function openAccess(
    afterSave: Grant[],
    sharing: Grant[] = [research, inbox],
  ) {
    const user = userEvent.setup();
    const sent: unknown[] = [];
    const contact = {
      ...friend,
      bots: [{ id: 1, name: "Scout" }],
      sharing,
    };
    vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
      if (path === "/api/social" && typeof init.body === "string") {
        sent.push(JSON.parse(init.body));
        contact.sharing = afterSave;
        return Promise.resolve(Response.json({}));
      }
      return directory(path, "member", [contact]);
    });
    window.history.replaceState(null, "", "/chats/people");
    render(<App />);
    const pane = within(screen.getByRole("main"));
    await user.click(await pane.findByRole("button", { name: /@bo_here/u }));
    const stopSharing = (bot: string) =>
      pane.getByRole("button", { name: `Stop sharing ${bot}` });
    async function closeDialog(name: string) {
      await user.click(
        within(screen.getByRole("dialog")).getByRole("button", { name }),
      );
      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
    }
    return { user, pane, stopSharing, contact, sent, closeDialog };
  }

  it("shares only the selected bots from a friend's profile without starting a chat", async () => {
    listBots(
      { id: 3, name: "Helper", sessionId: 13n },
      { id: 4, name: "Helper", sessionId: 14n },
    );
    const { user, pane, stopSharing, sent, closeDialog } = await openAccess(
      [research, inbox, { bot_id: 4 }],
      [inbox],
    );
    async function choose() {
      await user.click(pane.getByRole("button", { name: "Share bots" }));
      const dialog = screen.getByRole("dialog", {
        name: "Share bots with @bo_here",
      });
      const picker = within(dialog);
      expect(picker.queryByRole("textbox")).toBeNull();
      const search = picker.getByRole("searchbox", { name: "Search bots" });
      expect(search).toHaveValue("");
      expect(picker.getByRole("status")).toHaveTextContent("0/8 selected");
      expect(
        picker.getByRole("button", { name: "Selected", pressed: false }),
      ).toBeDisabled();
      expect(picker.queryByRole("checkbox", { name: "Inbox" })).toBeNull();
      expect(picker.getByRole("button", { name: "Share" })).toBeDisabled();
      return { picker, search };
    }
    const first = await choose();
    await user.type(first.search, "helper");
    await user.click(
      first.picker.getByRole("checkbox", { name: "Helper (1)" }),
    );
    const selected = first.picker.getByRole("button", { name: "Selected" });
    await user.click(selected);
    expect(first.search).toHaveValue("");
    expect(first.picker.getAllByRole("checkbox")).toHaveLength(1);
    await user.click(
      first.picker.getByRole("checkbox", { name: "Helper (1)", checked: true }),
    );
    expect(selected).toBeDisabled();
    expect(selected).toHaveAttribute("aria-pressed", "false");
    await user.click(first.picker.getByRole("checkbox", { name: "Research" }));
    await user.click(selected);
    await user.click(first.picker.getByRole("button", { name: "Cancel" }));
    expect(sent).toEqual([]);
    const { picker, search } = await choose();
    await user.type(search, "research");
    expect(picker.queryByRole("checkbox", { name: "Helper (1)" })).toBeNull();
    await user.click(picker.getByRole("checkbox", { name: "Research" }));
    await user.clear(search);
    await user.type(search, "helper");
    expect(
      picker.getByRole("checkbox", { name: "Research", checked: true }),
    ).toBeVisible();
    expect(
      picker.getByRole("checkbox", { name: "Helper (1)", checked: false }),
    ).toBeEnabled();
    await user.click(picker.getByRole("checkbox", { name: "Helper (2)" }));
    await user.click(picker.getByRole("button", { name: "Selected" }));
    expect(picker.queryByRole("checkbox", { checked: false })).toBeNull();
    expect(picker.getByRole("status")).toHaveTextContent("2/8 selected");
    expect(sent).toEqual([]);
    await closeDialog("Share");
    expect(sent).toEqual([{ op: "grant", user: guest.id, bot_ids: [1, 4] }]);
    expect(window.location.pathname).toBe("/chats/people");
    expect(stopSharing("Inbox")).toBeEnabled();
    expect(stopSharing("Research")).toBeEnabled();
    expect(stopSharing("Helper (2)")).toBeEnabled();
    expect(pane.getByRole("button", { name: "Ask Scout 1:1" })).toBeEnabled();
    expect(pane.getByRole("button", { name: "Message" })).toBeEnabled();
  });

  it("limits sharing to eight bots and blocks the whole grant if one was shared elsewhere", async () => {
    const helpers = Array.from({ length: 7 }, (_, i) => ({
      id: i + 3,
      name: `Helper ${String(i + 1)}`,
      sessionId: BigInt(i + 13),
    }));
    listBots(...helpers);
    const { user, pane, contact, sent } = await openAccess([], []);
    await user.click(pane.getByRole("button", { name: "Share bots" }));
    const picker = within(
      screen.getByRole("dialog", { name: "Share bots with @bo_here" }),
    );
    await user.click(picker.getByRole("checkbox", { name: "Research" }));
    for (const { name } of helpers) {
      await user.click(picker.getByRole("checkbox", { name }));
    }
    expect(picker.getByRole("status")).toHaveTextContent("8/8 selected");
    expect(picker.getByRole("checkbox", { name: "Inbox" })).toBeDisabled();
    const share = picker.getByRole("button", { name: "Share" });
    expect(share).toBeEnabled();

    await user.click(picker.getByRole("button", { name: "Selected" }));
    contact.sharing = [research];
    fireEvent(document, new Event("visibilitychange"));
    expect(await picker.findByRole("alert")).toHaveTextContent(/changed/iu);
    expect(
      picker.getByRole("checkbox", { name: "Research", checked: true }),
    ).toBeDisabled();
    expect(share).toBeDisabled();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(sent).toEqual([]);
    expect(window.location.pathname).toBe("/chats/people");
  });

  it("keeps Message and Ask available without offering to share an empty roster", async () => {
    fake.set(makeEngine({ bots: [], tree: { chats: [], folders: [] } }));
    const { pane } = await openAccess([], []);
    expect(pane.queryByRole("button", { name: "Share bots" })).toBeNull();
    expect(pane.getByRole("button", { name: "Message" })).toBeEnabled();
    expect(pane.getByRole("button", { name: "Ask Scout 1:1" })).toBeEnabled();
  });

  it("restores focus on cancel and revokes only the bot confirmed next", async () => {
    const { user, pane, stopSharing, sent, closeDialog } = await openAccess([
      research,
    ]);
    expect(pane.queryByRole("button", { name: "Share bots" })).toBeNull();
    expect(pane.queryByRole("checkbox")).toBeNull();
    expect(pane.queryByRole("textbox")).toBeNull();
    expect(pane.queryByText(/Private instructions/iu)).toBeNull();
    expect(
      pane.queryByRole("button", { name: "Stop sharing Scout" }),
    ).toBeNull();

    const stop = stopSharing("Research");
    expect(stop).toBeVisible();
    expect(stop).toHaveTextContent("Stop sharing");
    expect(stop).not.toHaveAttribute("aria-haspopup", "menu");
    stop.focus();
    await user.keyboard("{Enter}");
    expect(
      screen.getByRole("dialog", {
        name: "Stop sharing Research with @bo_here?",
      }),
    ).toBeVisible();
    await closeDialog("Cancel");
    await waitFor(() => {
      expect(stop).toHaveFocus();
    });
    expect(sent).toEqual([]);

    await user.click(stopSharing("Inbox"));
    const dialog = screen.getByRole("dialog", {
      name: "Stop sharing Inbox with @bo_here?",
    });
    expect(dialog).toHaveTextContent(/chats that use this bot will close/iu);
    expect(within(dialog).queryByRole("textbox")).toBeNull();
    expect(sent).toEqual([]);
    await closeDialog("Stop sharing");
    expect(sent).toEqual([{ op: "revoke", user: guest.id, bot_id: 2 }]);
    expect(
      pane.queryByRole("button", { name: "Stop sharing Inbox" }),
    ).toBeNull();
    expect(stopSharing("Research")).toBeEnabled();
    expect(pane.getByRole("button", { name: "Ask Scout 1:1" })).toBeEnabled();
  });

  it.each([
    ["Accept", "accept"],
    ["Decline", "reject"],
  ])(
    "lets me %s a request inline and clears the pending badge",
    async (choice, op) => {
      const user = userEvent.setup();
      const sent: unknown[] = [];
      let contacts: Contact[] = [{ ...friend, relation: "incoming" }];
      vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
        if (path === "/api/social" && typeof init.body === "string") {
          sent.push(JSON.parse(init.body));
          contacts = op === "accept" ? [friend] : [];
          return Promise.resolve(Response.json({}));
        }
        return directory(path, "member", contacts);
      });
      window.history.replaceState(null, "", "/chats/people");
      render(<App />);
      const controls = within(
        screen.getByRole("group", { name: "App controls" }),
      );
      expect(
        await controls.findByRole("button", { name: "Friends, 1 pending" }),
      ).toHaveAttribute("aria-current", "page");
      const pane = within(screen.getByRole("main"));
      const request = await pane.findByRole("group", {
        name: "Request from @bo_here",
      });
      await user.click(within(request).getByRole("button", { name: choice }));
      await controls.findByRole("button", { name: "Friends" });
      expect(request).not.toBeInTheDocument();
      expect(sent).toEqual([{ op, user: guest.id }]);
      const row = pane.queryByRole("button", { name: /@bo_here/u });
      if (op === "accept") expect(row).toBeVisible();
      else expect(row).toBeNull();
    },
  );

  it("prefills a public friend address but only sends the request on confirmation", async () => {
    const user = userEvent.setup();
    const sent: unknown[] = [];
    vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
      if (path === "/api/social" && typeof init.body === "string") {
        sent.push(JSON.parse(init.body));
        return Promise.resolve(Response.json({}));
      }
      return directory(path, "member", []);
    });
    window.history.replaceState(
      null,
      "",
      "/chats/people#friend=bo_here@chat.example.com",
    );
    render(<App />);
    const request = within(
      await screen.findByRole("dialog", { name: "Add friend" }),
    );
    const field = request.getByRole("textbox", { name: "Username" });
    expect(field).toHaveValue("bo_here@chat.example.com");
    expect(sent).toEqual([]);
    await user.click(request.getByRole("button", { name: "Send request" }));
    expect(
      await screen.findByText(/Request queued for bo_here@chat\.example\.com/u),
    ).toBeVisible();
    expect(sent).toEqual([
      { op: "request", username: "bo_here@chat.example.com" },
    ]);
    expect(fake.get().pair).not.toHaveBeenCalled();
  });

  it("lets members request an existing account by handle but not create one", async () => {
    const user = userEvent.setup();
    const sent: unknown[] = [];
    vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
      if (path === "/api/social" && typeof init.body === "string") {
        sent.push(JSON.parse(init.body));
        return Promise.resolve(Response.json({}));
      }
      return directory(path, "member", []);
    });
    window.history.replaceState(null, "", "/chats/people");
    render(<App />);
    const pane = within(screen.getByRole("main"));
    await user.click(await pane.findByRole("button", { name: "Add friend" }));
    const request = within(
      await screen.findByRole("dialog", { name: "Add friend" }),
    );
    expect(
      request.queryByRole("button", { name: "Invite by link" }),
    ).toBeNull();
    await user.type(
      request.getByRole("textbox", { name: "Username" }),
      "@BO_here",
    );
    await user.click(request.getByRole("button", { name: "Send request" }));
    expect(sent).toEqual([{ op: "request", username: "bo_here" }]);
  });

  it.each(["owner", "admin"])(
    "lets an %s invite from Administration only, without choosing a profile, requesting friendship or pairing",
    async (role) => {
      const user = userEvent.setup();
      const sent: unknown[] = [];
      const token = "e".repeat(64);
      vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
        if (
          (path === "/api/accounts" || path === "/api/social") &&
          typeof init.body === "string"
        ) {
          sent.push([path, JSON.parse(init.body)]);
          return Promise.resolve(Response.json({ token }));
        }
        return directory(path, role, []);
      });
      window.history.replaceState(null, "", "/chats/people");
      render(<App />);
      const pane = within(screen.getByRole("main"));
      const add = await pane.findByRole("button", { name: "Add friend" });
      expect(
        pane.queryByText(/invite (?:member|by link)|new to this server/iu),
      ).toBeNull();
      await user.click(add);
      const request = within(
        await screen.findByRole("dialog", { name: "Add friend" }),
      );
      expect(
        request.queryByText(/invite (?:member|by link)|new to this server/iu),
      ).toBeNull();
      expect(
        request.getByRole("button", { name: "Send request" }),
      ).toBeVisible();
      await user.keyboard("{Escape}");

      await user.click(screen.getByRole("button", { name: "Settings" }));
      const admin = within(
        await screen.findByRole("list", { name: "Administration" }),
      );
      await user.click(admin.getByRole("button", { name: "Members" }));
      expect(window.location.pathname).toBe("/settings/members");
      await user.click(screen.getByRole("button", { name: "Invite member" }));
      const dialog = within(
        await screen.findByRole("dialog", { name: "Invite member" }),
      );
      const link = `${window.location.origin}/#pair=${token}`;
      const field = dialog.getByRole("textbox", { name: "Invitation link" });
      expect(field).toHaveAttribute("readonly");
      expect(field).toHaveValue(link);
      expect(dialog.queryByRole("button", { name: /request/iu })).toBeNull();
      await user.click(dialog.getByRole("button", { name: "Copy link" }));
      expect(await navigator.clipboard.readText()).toBe(link);
      expect(window.location.href).not.toContain(token);
      expect(
        JSON.stringify([window.history.state, localStorage, sessionStorage]),
      ).not.toContain(token);
      await user.click(dialog.getByRole("button", { name: "Done" }));
      expect(field).not.toBeInTheDocument();
      expect(fake.get().pair).not.toHaveBeenCalled();
      expect(sent).toEqual([["/api/accounts", { op: "invite" }]]);
    },
  );

  it("tells an admin when the server needs database access before inviting members", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
      if (path === "/api/accounts" && typeof init.body === "string") {
        return Promise.resolve(
          Response.json({ error: "member_setup_unavailable" }, { status: 503 }),
        );
      }
      return directory(path, "admin");
    });
    window.history.replaceState(null, "", "/settings/members");
    render(<App />);
    const invite = await screen.findByRole("button", {
      name: "Invite member",
    });
    await waitFor(() => {
      expect(invite).toBeEnabled();
    });
    await user.click(invite);
    expect(
      await screen.findByText(/operator to check database permissions/iu),
    ).toBeVisible();
    expect(screen.queryByRole("dialog", { name: "Invite member" })).toBeNull();
  });

  it("closes a linked Members page and discards its link when an admin loses access", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    let role = "admin";
    vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
      if (path === "/api/accounts" && typeof init.body === "string")
        return Promise.resolve(Response.json({ token: "e".repeat(64) }));
      return directory(path, role);
    });
    window.history.replaceState(null, "", "/settings/members");
    render(<App />);
    const invite = await screen.findByRole("button", {
      name: "Invite member",
    });
    await waitFor(() => {
      expect(invite).toBeEnabled();
    });
    await user.click(invite);
    const field = await screen.findByRole("textbox", {
      name: "Invitation link",
    });
    role = "member";
    fireEvent(document, new Event("visibilitychange"));
    await waitFor(() => {
      expect(window.location.pathname).toBe("/settings");
    });
    // Access checking temporarily replaces the settings navigation surface.
    const settings = within(await phoneSettings());
    expect(
      await settings.findByRole("button", { name: "Devices" }),
    ).toBeVisible();
    expect(field).not.toBeInTheDocument();
    expect(settings.queryByRole("button", { name: "Members" })).toBeNull();
  });

  it("keeps a failed attempt to leave open and returns to Chats on one successful press", async () => {
    const resize = stubViewport(false);
    const user = userEvent.setup();
    const sent: unknown[] = [];
    let departed = false;
    let left = false;
    vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
      if (path !== "/api/people") return directory(path);
      if (typeof init.body === "string") {
        sent.push(JSON.parse(init.body));
        if (!departed)
          return Promise.resolve(new Response(null, { status: 503 }));
        left = true;
        return Promise.resolve(Response.json({}));
      }
      const room = {
        id: shared,
        host: profile.id,
        title: "Weekend",
        status: left ? "closed" : "active",
        messages: [],
        members: [
          { ...profile, bot: null, allow_bots: false },
          { ...guest, bot: null, allow_bots: false },
          {
            ...newcomer,
            bot: "Scout",
            allow_bots: false,
            ...(departed ? { left_after: 0 } : {}),
          },
        ],
      };
      return Promise.resolve(
        Response.json({
          profile,
          pending: [],
          rooms: [
            {
              local: true,
              me: profile.id,
              bot_id: null,
              revision: 0,
              room,
            },
          ],
        }),
      );
    });
    window.history.replaceState(null, "", `/chats/shared/${shared}`);
    render(<App />);
    await user.click(
      await screen.findByRole("button", { name: /Chat details/u }),
    );
    const panel = within(screen.getByRole("region", { name: "Chat details" }));
    const close = { op: "close", room: shared };
    await user.click(panel.getByRole("button", { name: "Leave chat" }));
    expect(await panel.findByRole("alert")).toBeVisible();
    expect(sent).toEqual([close]);
    expect(window.location.pathname).toBe(`/chats/shared/${shared}`);
    departed = true;
    fireEvent(document, new Event("visibilitychange"));
    await panel.findByText(/Left the chat:/u);
    expect(panel.queryByText("Scout")).toBeNull();
    await user.click(panel.getByRole("button", { name: "Leave chat" }));
    await waitFor(() => {
      expect(window.location.pathname).toBe("/chats");
    });
    expect(sent).toEqual([close, close]);
    expect(phoneButton("Chats")).toHaveAttribute("aria-current", "page");
    expect(screen.queryByRole("region", { name: "Chat details" })).toBeNull();
    resize(true);
    expect(window.location.pathname).not.toContain("/shared/");
    expect(screen.queryByRole("log", { name: "Room messages" })).toBeNull();
  });

  it("returns from a pending room invitation to Friends", async () => {
    const user = userEvent.setup();
    vi.stubGlobal("fetch", (path: string) => directory(path, "member"));
    window.history.replaceState(null, "", "/chats/people/join");
    render(<App />);
    await screen.findByRole("textbox", { name: "One-use invite" });
    await user.click(screen.getByRole("button", { name: "Back to Friends" }));
    expect(window.location.pathname).toBe("/chats/people");
    expect(
      await screen.findByRole("button", { name: "Add friend" }),
    ).toBeVisible();
  });

  it("requires fresh consent and bot choices when an invite changes before joining", async () => {
    const user = userEvent.setup();
    const sent: unknown[] = [];
    vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
      if (path === "/api/people") {
        if (typeof init.body === "string") {
          sent.push(JSON.parse(init.body));
          return Promise.resolve(
            Response.json({ error: "forbidden" }, { status: 403 }),
          );
        }
        return Promise.resolve(
          Response.json({ profile, rooms: [], pending: [] }),
        );
      }
      return directory(path);
    });
    render(<App />);
    await user.click(screen.getByRole("button", { name: "Friends" }));
    const pane = within(screen.getByRole("main"));
    await user.click(await pane.findByRole("button", { name: "Add friend" }));
    const request = within(
      await screen.findByRole("dialog", { name: "Add friend" }),
    );
    await user.click(request.getByRole("button", { name: "Join room" }));
    expect(window.location.pathname).toBe("/chats/people/join");
    const input = screen.getByRole("textbox", { name: "One-use invite" });
    const submit = screen.getByRole("button", { name: "Join room" });
    const invite = (host: string) =>
      `https://${host}/#room=${shared}&key=${"f".repeat(64)}`;
    const paste = (host: string) =>
      fireEvent.change(input, { target: { value: invite(host) } });
    paste("first.example.com@other.example.com");
    expect(submit).toBeDisabled();
    expect(
      screen.queryByRole("checkbox", { name: /trust this host/u }),
    ).toBeNull();
    paste("first.example.com");
    const bot = screen.getByRole("combobox", { name: "Bring a bot" });
    await pickOption(user, bot, "Research");
    expect(screen.getAllByRole("checkbox")).toHaveLength(1);
    await user.click(
      screen.getByRole("checkbox", { name: /trust this host/u }),
    );
    expect(submit).toBeEnabled();
    paste("other.example.com");
    expect(screen.getByText("https://other.example.com")).toBeVisible();
    expect(submit).toBeDisabled();
    expect(bot).toHaveTextContent("No bot");
    expect(sent).toEqual([]);
    await user.click(
      screen.getByRole("checkbox", { name: /trust this host/u }),
    );
    await user.click(submit);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not join",
    );
    await pickOption(user, bot, "Research");
    await user.click(
      screen.getByRole("checkbox", { name: /trust this host/u }),
    );
    await user.click(submit);
    expect(sent).toEqual([
      {
        op: "join",
        code: invite("other.example.com"),
        bot_id: null,
        allow_bots: false,
      },
      {
        op: "join",
        code: invite("other.example.com"),
        bot_id: 1,
        allow_bots: true,
      },
    ]);
  });
});

describe("questions that waited for this device", () => {
  it("come back on reconnecting, in the list and in their chats, until answered", async () => {
    const user = userEvent.setup();
    const answers: unknown[] = [];
    const pending = [
      { request_id: "a".repeat(32), session_id: "21", bot_id: "1", title: "A" },
      { request_id: "b".repeat(32), session_id: "12", bot_id: "2", title: "B" },
    ].map(({ title, ...ids }) => ({
      ...ids,
      turn: "1",
      expires_at_ms: Date.now() + 15 * 60_000,
      prompt: {
        title: `Question ${title}`,
        presentation: "quick_reply",
        questions: [{ id: "go", type: "boolean", title: "Go on?" }],
      },
    }));
    vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
      if (path !== "/api/asking") {
        return Promise.reject(new TypeError("offline"));
      }
      if (typeof init.body === "string") {
        answers.push(JSON.parse(init.body));
        return Promise.resolve(new Response('{"ok":true}'));
      }
      return Promise.resolve(
        new Response(JSON.stringify({ requests: pending })),
      );
    });
    // The events that asked are older than what the log replays.
    fake.set(makeEngine({ status: "offline" }));
    window.history.replaceState(null, "", "/chats/21");
    render(<App />);
    const card = (name: string) => screen.queryByRole("article", { name });
    expect(card("Question A")).not.toBeInTheDocument();

    update({ status: "online" });
    expect(
      await screen.findByRole("article", { name: "Question A" }),
    ).toBeInTheDocument();
    expect(card("Question B")).not.toBeInTheDocument();
    const inbox = chatRow("Inbox", "General");
    expect(inbox).toHaveAccessibleName(/Needs your answer/u);
    expect(chatRow("Research", "General")).not.toHaveAccessibleName(
      /Needs your answer/u,
    );

    await user.click(inbox);
    const question = await screen.findByRole("article", { name: "Question B" });
    await user.click(within(question).getByRole("button", { name: "Yes" }));
    await waitFor(() => {
      expect(card("Question B")).not.toBeInTheDocument();
    });
    expect(answers).toEqual([
      {
        request_id: "b".repeat(32),
        status: "answered",
        answers: { go: { state: "answered", value: true } },
      },
    ]);
    expect(chatRow("Inbox", "General")).not.toHaveAccessibleName(
      /Needs your answer/u,
    );
    expect(chatRow("Research", "Plans")).toHaveAccessibleName(
      /Needs your answer/u,
    );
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

  it("keeps focus on the row for Enter, Space and simulated clicks", async () => {
    const user = userEvent.setup();
    render(<App />);

    const plans = chatRow("Research", "Plans");
    plans.focus();
    await user.keyboard("{Enter}");
    expect(openRows()).toEqual([plans]);
    expect(plans).toHaveFocus();

    const general = chatRow("Research", "General");
    general.focus();
    await user.keyboard(" ");
    expect(openRows()).toEqual([general]);
    expect(general).toHaveFocus();

    plans.focus();
    fireEvent.click(plans);
    expect(openRows()).toEqual([plans]);
    expect(plans).toHaveFocus();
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
    await user.keyboard("for plans{Home}");
    expect(field()).toHaveValue("for plans");

    await user.click(chatRow("Research", "General"));
    expect(field()).toHaveValue("");
    await user.type(field(), "hello{Enter}");
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(11n, "hello");

    await user.click(chatRow("Research", "Plans"));
    await user.keyboard(" tomorrow");
    expect(field()).toHaveValue("for plans tomorrow");

    // A refreshed tree keeps the open chat and its draft.
    const search = chatSearch();
    await user.click(search);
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
    expect(search).toHaveFocus();
    expect(field()).toHaveValue("for plans tomorrow");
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
    expect(messageField()).not.toHaveFocus();
  });

  it("creates a bot through the engine, then opens a new chat to it once listed", async () => {
    const user = userEvent.setup();
    const { changeTree } = pendingChange();
    const engine = makeEngine({ changeTree });
    fake.set(engine);
    render(<App />);
    await user.click(chatRow("Inbox", "General"));

    const setup = await openBotSetup(user);
    const field = within(setup).getByRole("textbox", { name: "Bot name" });
    expect(field).toHaveFocus();
    expect(chatRow("Inbox", "General")).toBeEnabled();
    expect(screen.queryByRole("log")).not.toBeInTheDocument();

    await user.click(within(setup).getByRole("button", { name: "Create bot" }));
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
    expect(setup).not.toBeInTheDocument();
    expect(window.location.pathname).toBe("/chats/12");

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
    expect(screen.getByRole("main")).toHaveTextContent(/^$/u);

    update({ status: "online" });
    expect(
      screen.getByRole("heading", { name: "No bots yet" }),
    ).toBeInTheDocument();
    await createBot(user, "Create a bot", "Helper");

    expect(engine.createBot).toHaveBeenCalledExactlyOnceWith(
      "Helper",
      expect.any(Function),
    );
  });

  it.each(["New bot", "Create a bot"])(
    "creates a bot on the account picked under %s, then opens a new chat to it",
    async (trigger) => {
      const user = userEvent.setup();
      vi.stubGlobal("fetch", (path: string) =>
        path === "/api/ai"
          ? Promise.resolve(
              new Response(
                JSON.stringify({
                  accounts: [
                    {
                      id: 3,
                      provider: "codex",
                      label: "Work",
                      status: "signed_in",
                      last_check: null,
                      account_label: null,
                    },
                  ],
                  bots: [],
                }),
                { headers: { "Content-Type": "application/json" } },
              ),
            )
          : Promise.reject(new TypeError("offline")),
      );
      const engine = makeEngine({ bots: [], tree: { folders: [], chats: [] } });
      fake.set(engine);
      render(<App />);

      const setup = within(await openBotSetup(user, trigger));
      await user.type(
        setup.getByRole("textbox", { name: "Bot name" }),
        "Scout",
      );
      await pickOption(
        user,
        await setup.findByRole("combobox", { name: "AI account" }),
        "Work (Codex)",
      );
      await user.click(setup.getByRole("button", { name: "Create bot" }));

      // Auto on a picked account is a choice of its own.
      expect(engine.createBot).toHaveBeenCalledExactlyOnceWith(
        "Scout",
        expect.any(Function),
        { accountId: 3, model: "" },
      );
      botCreated(engine, 13n);
      listBots({ id: 3, name: "Scout", sessionId: 13n });
      expect(recipients("Scout")).toBeInTheDocument();
      expect(messageField()).toHaveFocus();
    },
  );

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
    // On its way it shows as a message already, not in the field.
    expect(within(screen.getByRole("log")).getByText("hello")).toBeVisible();
    expect(messageField()).toHaveValue("");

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

    await switchDraftBot(user, "Research", "Inbox");
    await user.type(messageField(), "hello{Enter}");
    expect(await screen.findByRole("alert")).toHaveTextContent(/^Not sent\./);
    expect(messageField()).toHaveValue("hello");
    expect(screen.queryByRole("log")).not.toBeInTheDocument();
    expect(recipients("Inbox")).toBeEnabled();
    expect(window.location.pathname).toBe("/chats/new");
    expect(window.location.search).toBe("?bots=2");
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

  it("is to every bot of the open chat with Command+N, its lead first", async () => {
    vi.spyOn(navigator, "userAgent", "get").mockReturnValue(
      "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_0)",
    );
    const user = userEvent.setup();
    const { changeTree } = pendingChange();
    fake.set(trioEngine({ changeTree }));
    render(<App />);

    await user.click(chatRow("Inbox, Scout, Research", "Planning"));
    await user.keyboard("{Meta>}n{/Meta}");
    expect(recipients("Inbox, Scout, Research")).toBeInTheDocument();
    expect(messageField()).toHaveFocus();
    expect(changeTree).not.toHaveBeenCalled();

    await user.keyboard("hi all{Enter}");
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({
      op: "chat",
      bot_id: 2,
      members: [2, 3, 1],
      title: "New chat",
      folder_id: null,
    });
  });

  it("is to every bot of the chat left open behind the list on a phone", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    fake.set(trioEngine());
    render(<App />);

    await user.click(chatRow("Inbox, Scout, Research", "Planning"));
    await user.click(screen.getByRole("button", { name: "Back to chats" }));
    await startNew(user);
    expect(recipients("Inbox, Scout, Research")).toBeInTheDocument();
  });

  it("is to the lead alone when a link opens it without a chat before", () => {
    window.history.replaceState(null, "", "/chats/new");
    fake.set(trioEngine());
    render(<App />);

    expect(recipients("Inbox")).toBeInTheDocument();
    expect(window.location.pathname).toBe("/chats/new");
    expect(window.location.search).toBe("?bots=2");
  });

  it("keeps who a draft is to when asked for again, there or from a chat with other bots", async () => {
    const user = userEvent.setup();
    fake.set(trioEngine());
    render(<App />);

    await user.click(chatRow("Research", "Plans"));
    await startNew(user);
    await addBotToDraft(user, "Research", "Inbox");
    // Already there, it keeps the choice even without a text.
    await startNew(user);
    expect(recipients("Research, Inbox")).toBeInTheDocument();

    await user.type(messageField(), "for later");
    await user.click(chatRow("Inbox, Scout, Research", "Planning"));
    await startNew(user);
    expect(recipients("Research, Inbox")).toBeInTheDocument();
    expect(messageField()).toHaveValue("for later");
  });

  it("keeps an unsent draft when a created bot takes the place of who it was to", async () => {
    const user = userEvent.setup();
    const engine = makeEngine();
    fake.set(engine);
    render(<App />);

    await startNew(user);
    await addBotToDraft(user, "Research", "Inbox");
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

  it("offers only the latest visible private match and opens it without moving the draft", async () => {
    const user = userEvent.setup();
    const engine = trioEngine({
      tree: {
        folders: [{ id: 7, title: "Old", archived: true }],
        chats: [
          ...UNUSED_TREE.chats,
          room(21, 2, "Mail", { activity: 2 }),
          teamRoom(31, "Planning", { members: [1, 2], activity: 5 }),
          teamRoom(32, "Earlier", { activity: 3 }),
          teamRoom(33, "Archived", { archived: true, activity: 7 }),
          teamRoom(34, "Filed away", { folderId: 7, activity: 8 }),
          room(35, 1, "Different lead", { members: [1, 2], activity: 9 }),
          teamRoom(36, "Larger", { members: [2, 3, 1], activity: 10 }),
        ],
      },
    });
    fake.set(engine);
    render(<App />);
    await startNew(user);
    await user.type(messageField(), "Unsent draft");
    await user.click(screen.getByRole("button", { name: "Add people" }));
    const picker = within(screen.getByRole("dialog", { name: "New chat" }));
    const open = { name: /Open existing chat/u };
    const research = picker.getByRole("checkbox", { name: "Research" });
    await user.click(research);
    expect(picker.queryByRole("button", open)).toBeNull();
    await user.click(research);
    await user.click(picker.getByRole("checkbox", { name: "Inbox" }));
    expect(picker.getByRole("button", open)).toHaveAccessibleName(/Mail/u);
    await user.click(research);
    expect(picker.getByRole("button", open)).toHaveAccessibleName(/Planning/u);
    await user.click(picker.getByRole("button", { name: "Write message" }));
    expect(messageField()).toHaveValue("Unsent draft");
    const again = await openRecipients(user, "Inbox, Research");
    await user.click(again.getByRole("button", open));
    expect(window.location.pathname).toBe("/chats/31");
    expect(messageField()).toHaveValue("");
    expect(engine.changeTree).not.toHaveBeenCalled();
    expect(engine.send).not.toHaveBeenCalled();
    await startNew(user);
    expect(messageField()).toHaveValue("Unsent draft");
  });

  it("starts a chat of its own with the bots chosen, the first leading", async () => {
    const user = userEvent.setup();
    const { changeTree } = pendingChange();
    fake.set(makeEngine({ tree: TEAM_TREE, changeTree }));
    render(<App />);

    await startNew(user);
    await user.click(screen.getByRole("button", { name: "Add people" }));
    const picker = within(screen.getByRole("dialog", { name: "New chat" }));
    // Private bots are offered individually, never a previous chat's group.
    const bots = within(picker.getByRole("list", { name: "My bots" }));
    expect(bots.getAllByRole("checkbox", { checked: false })).toHaveLength(2);
    const write = picker.getByRole("button", { name: "Write message" });
    expect(write).toBeDisabled();
    const research = bots.getByRole("checkbox", { name: "Research" });
    await user.click(research);
    expect(research).toBeChecked();
    await user.click(research);
    expect(write).toBeDisabled();
    await user.click(research);
    await user.click(bots.getByRole("checkbox", { name: "Inbox" }));
    await user.click(write);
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
    await user.click(
      list.getByRole("checkbox", { name: "Research", checked: true }),
    );
    await user.type(
      list.getByRole("searchbox", { name: "Search friends and bots" }),
      "inb{Enter}",
    );
    expect(list.getByRole("checkbox", { name: "Inbox" })).toBeChecked();
    await user.click(list.getByRole("button", { name: "Write message" }));
    expect(
      screen.queryByRole("dialog", { name: "New chat" }),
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
    expect(phoneNavigation()).toBeNull();
    await user.click(screen.getByRole("button", { name: "Back to chats" }));
    expect(newChat()).not.toBeInTheDocument();
    expect(phoneButton("Chats")).toHaveAttribute("aria-current", "page");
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

describe("HTTP tab notifications", () => {
  const binding = "a".repeat(32);
  const reply = {
    binding,
    session_id: "21",
    kind: "reply_finished",
    title: "Research · Plans",
    body: "The itinerary is ready.",
  };
  const question = {
    binding,
    session_id: "12",
    kind: "answer_needed",
    title: "Scout · Answer needed",
    body: "Which day works best?",
  };

  function alerts(
    preview: (body: string) => Promise<Response>,
    photos?: ReadonlyMap<number, string>,
  ) {
    const requests: string[] = [];
    vi.stubGlobal("fetch", (path: string, init: RequestInit = {}) => {
      if (
        new Headers(init.headers).get("Authorization") !== `Bearer ${FAKE_KEY}`
      ) {
        return Promise.resolve(new Response(null, { status: 401 }));
      }
      if (
        path === "/api/notifications/preview" &&
        init.method === "POST" &&
        typeof init.body === "string"
      ) {
        requests.push(init.body);
        return preview(init.body);
      }
      if (
        photos &&
        path === "/api/bots/profile" &&
        typeof init.body === "string"
      ) {
        const { bot_id, op } = JSON.parse(init.body) as {
          bot_id: number;
          op: string;
        };
        if (op === "photo")
          return Promise.resolve(
            Response.json({ photo: photos.get(bot_id) ?? "", look: "" }),
          );
      }
      if (path === "/api/notifications/binding") {
        return Promise.resolve(Response.json({ binding }));
      }
      if (path === "/api/notifications/security") {
        return Promise.resolve(Response.json({ enabled: false }));
      }
      if (path === "/api/chat/auto-organize") {
        return Promise.resolve(Response.json({ enabled: true }));
      }
      if (path === "/api/inbox") {
        return Promise.resolve(Response.json({ items: [] }));
      }
      if (path === "/api/inbox/alerts") {
        const view =
          typeof init.body === "string" && init.body.includes('"view"');
        return Promise.resolve(
          Response.json(
            view
              ? { ok: true }
              : {
                  important: true,
                  replies: true,
                  scheduled: false,
                  phone_after: 3,
                  chats: {},
                },
          ),
        );
      }
      return Promise.resolve(new Response(null, { status: 404 }));
    });
    return requests;
  }

  it("shows the same lead-first photos in a chat row and its alert even for identically named bots", async () => {
    localStorage.setItem("croffle.tab-notifications", "true");
    window.history.replaceState(null, "", "/chats/11");
    fake.set(
      makeEngine({
        bots: makeEngine().bots.map((bot) => ({ ...bot, name: "Scout" })),
        tree: {
          folders: [],
          chats: [...TREE.chats, teamRoom(31, "Planning", { members: [1, 2] })],
        },
      }),
    );
    alerts(
      () =>
        Promise.resolve(
          Response.json({
            ...reply,
            session_id: "31",
            title: "Scout · Planning",
          }),
        ),
      new Map([
        [1, "/9j/AAAA"],
        [2, "/9j/BBBB"],
      ]),
    );
    render(<App />);
    act(() => {
      notifyLive(1n);
    });
    const alert = await screen.findByRole("button", {
      name: /Open chat.*itinerary/u,
    });
    const row = chatRow("Scout, Scout", "Planning");
    await waitFor(() => {
      for (const target of [row, alert]) {
        expect(
          within(target)
            .getAllByAltText("")
            .map((image) => image.getAttribute("src")),
        ).toEqual([
          "data:image/jpeg;base64,/9j/BBBB",
          "data:image/jpeg;base64,/9j/AAAA",
        ]);
      }
    });
  });

  it("fetches only opted-in live cursors, dismisses alerts and opens their own chat", async () => {
    const user = userEvent.setup();
    const requestPermission = vi.fn();
    vi.stubGlobal("Notification", { requestPermission });
    const requests = alerts((body) =>
      Promise.resolve(
        Response.json(body === '{"cursor":"3"}' ? question : reply),
      ),
    );
    render(<App />);
    act(() => {
      notifyLive(1n);
    });
    expect(requests).toEqual([]);

    await user.click(screen.getByRole("button", { name: "Settings" }));
    const dialog = await screen.findByRole("region", { name: "Settings" });
    await user.click(
      within(dialog).getByRole("button", { name: "Notifications" }),
    );
    await user.click(
      within(dialog).getByRole("switch", {
        name: "Notify this device",
      }),
    );
    await user.click(within(dialog).getByRole("button", { name: "Close" }));
    act(() => {
      notifyLive(9007199254740993n);
    });
    expect(await screen.findByText(reply.title)).toBeVisible();
    expect(screen.getByText(reply.body)).toBeVisible();
    expect(requests).toEqual(['{"cursor":"9007199254740993"}']);
    await user.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(screen.queryByText(reply.body)).not.toBeInTheDocument();

    act(() => {
      notifyLive(2n);
    });
    await user.click(await screen.findByText(reply.body));
    expect(window.location.pathname).toBe("/chats/21");
    expect(screen.queryByText(reply.title)).not.toBeInTheDocument();

    act(() => {
      notifyLive(3n);
    });
    expect(await screen.findByText("Scout")).toBeVisible();
    expect(screen.getByText("Answer needed")).toBeVisible();
    expect(screen.getByText(question.body)).toBeVisible();
    update({ status: "unpaired", key: "" });
    expect(screen.queryByText(question.body)).not.toBeInTheDocument();
    expect(requestPermission).not.toHaveBeenCalled();
  });

  it("keeps the open chat and Inbox quiet but not a chat behind a dialog", async () => {
    vi.spyOn(document, "hasFocus").mockReturnValue(true);
    localStorage.setItem("croffle.tab-notifications", "enabled");
    window.history.replaceState(null, "", "/chats/21");
    const requests = alerts(() => Promise.resolve(Response.json(reply)));
    const user = userEvent.setup();
    render(<App />);
    await act(async () => {
      notifyLive(1n);
      await Promise.resolve();
    });
    expect(requests).toEqual(['{"cursor":"1"}']);
    expect(screen.queryByText(reply.body)).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Open Inbox" }));
    await act(async () => {
      notifyLive(2n);
      await Promise.resolve();
    });
    expect(requests).toEqual(['{"cursor":"1"}']);
    expect(screen.queryByText(reply.body)).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Close Inbox" }));
    await user.click(
      screen.getByRole("button", { name: "Chat notifications" }),
    );
    await screen.findByRole("dialog", { name: "Chat notifications" });
    act(() => {
      notifyLive(3n);
    });
    expect(await screen.findByText(reply.body)).toBeInTheDocument();
  });

  it("shows previews immediately after reload and clears the banner when alerts turn off", async () => {
    localStorage.setItem("croffle.tab-notifications", "true");
    const requests = alerts(() => Promise.resolve(Response.json(reply)));
    const user = userEvent.setup();
    render(<App />);
    act(() => {
      notifyLive(1n);
    });
    expect(await screen.findByText(reply.body)).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Settings" }));
    const dialog = await screen.findByRole("region", { name: "Settings" });
    await user.click(
      within(dialog).getByRole("button", { name: "Notifications" }),
    );
    await user.click(
      within(dialog).getByRole("switch", {
        name: "Notify this device",
      }),
    );
    await user.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(screen.queryByText(reply.body)).not.toBeInTheDocument();
    act(() => {
      notifyLive(2n);
    });
    expect(requests).toEqual(['{"cursor":"1"}']);
    expect(screen.queryByText(reply.title)).not.toBeInTheDocument();
  });

  it("never restores an older preview after a refusal, a newer alert or re-pairing", async () => {
    localStorage.setItem("croffle.tab-notifications", "true");
    alerts((body) => {
      if (body === '{"cursor":"2"}')
        return Promise.resolve(Response.json(question));
      if (body === '{"cursor":"3"}')
        return Promise.resolve(new Response(null, { status: 400 }));
      return Promise.resolve().then(() => Response.json(reply));
    });
    render(<App />);
    act(() => {
      notifyLive(1n);
      notifyLive(2n);
    });
    expect(await screen.findByText(question.body)).toBeVisible();
    expect(screen.queryByText(reply.body)).not.toBeInTheDocument();
    await act(async () => {
      notifyLive(3n);
      await Promise.resolve();
    });
    expect(screen.queryByText(question.body)).not.toBeInTheDocument();
    act(() => {
      notifyLive(4n);
    });
    update({ key: "another-fake-pairing" });
    await act(async () => {
      await Promise.resolve();
    });
    expect(screen.queryByText(reply.body)).not.toBeInTheDocument();
    expect(screen.queryByText(question.body)).not.toBeInTheDocument();
  });

  /** A reply being written while `question`, the newest alert, arrives. */
  async function draftOverNewer(user: UserEvent) {
    localStorage.setItem("croffle.tab-notifications", "true");
    const requests = alerts((body) =>
      Promise.resolve(
        Response.json(
          body === '{"cursor":"1"}'
            ? reply
            : body === '{"cursor":"2"}'
              ? { ...reply, body: "An alert that waits in vain." }
              : question,
        ),
      ),
    );
    render(<App />);
    act(() => {
      notifyLive(1n);
    });
    await user.click(await screen.findByRole("button", { name: "Reply" }));
    await user.keyboard("On my way");
    for (const cursor of [2n, 3n]) {
      await act(async () => {
        notifyLive(cursor);
        await new Promise((resolve) => setTimeout(resolve));
      });
    }
    expect(requests).toHaveLength(3);
    expect(replyField()).toHaveValue("On my way");
    expect(replyField()).toHaveFocus();
    expect(screen.getByText(reply.body)).toBeVisible();
    expect(screen.queryByText(question.body)).not.toBeInTheDocument();
  }

  function replyField() {
    return screen.queryByRole("textbox", { name: `Reply to ${reply.title}` });
  }

  it.each([
    ["sent", "{Enter}"],
    ["cancelled", "{Escape}"],
  ])(
    "keeps a reply being written over newer alerts, and shows the latest once it is %s",
    async (_, key) => {
      const user = userEvent.setup();
      await draftOverNewer(user);
      await user.keyboard(key);
      expect(await screen.findByText(question.body)).toBeVisible();
      expect(replyField()).not.toBeInTheDocument();
      expect(screen.queryByText(reply.body)).not.toBeInTheDocument();
      expect(vi.mocked(fake.get().send).mock.calls).toEqual(
        key === "{Enter}" ? [[21n, "On my way"]] : [],
      );
    },
  );

  it("drops the draft and the alerts behind it with the pairing", async () => {
    await draftOverNewer(userEvent.setup());
    update({ key: "another-fake-pairing" });
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve));
    });
    expect(replyField()).not.toBeInTheDocument();
    expect(screen.queryByText(question.body)).not.toBeInTheDocument();
    expect(fake.get().send).not.toHaveBeenCalled();
  });
});

describe("workspace shortcuts", () => {
  // The usual ones are also kept as they are for the system of the test.
  afterEach(() => {
    act(resetShortcuts);
  });

  it("shows and opens Settings with Command+comma on a Mac", async () => {
    vi.spyOn(navigator, "userAgent", "get").mockReturnValue(
      "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_0)",
    );
    const user = userEvent.setup();
    render(<App />);
    const button = screen.getByRole("button", { name: "Settings" });
    expect(button).toHaveAccessibleDescription("⌘,");
    expect(button).toHaveAttribute("aria-keyshortcuts", "Meta+,");
    await user.hover(button);
    expect(screen.getByRole("tooltip")).toHaveTextContent("Settings⌘,");

    await user.type(messageField(), "for later");
    await user.keyboard("{Control>},{/Control}");
    expect(window.location.pathname).toBe("/chats/11");
    expect(document.title).toBe("Research — Croffle");
    await user.keyboard("{Meta>},{/Meta}");
    const dialog = await screen.findByRole("region", { name: "Settings" });
    expect(document.title).toBe("General — Settings — Croffle");

    // Open, it stays on its page, and nothing opens behind it.
    await user.click(within(dialog).getByRole("button", { name: "Devices" }));
    await user.keyboard("{Meta>},n{Shift>}O{/Shift}{/Meta}");
    expect(window.location.pathname).toBe("/settings/devices");
    expect(document.title).toBe("Devices — Settings — Croffle");
    await user.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(window.location.pathname).toBe("/chats/11");
    expect(document.title).toBe("Research — Croffle");
    expect(messageField()).toHaveValue("for later");
  });

  it.each(["Close", "Escape"])(
    "opens wide Settings without exposing the background chat and restores its draft and focus with %s",
    async (dismiss) => {
      stubViewport(true);
      window.history.replaceState(null, "", "/chats/21");
      const user = userEvent.setup();
      const engine = makeEngine({ error: "A pending server problem" });
      fake.set(engine);
      render(<App />);
      expect(screen.getByText("A pending server problem")).toHaveAttribute(
        "role",
        "alert",
      );
      const composer = messageField() as HTMLTextAreaElement;
      await user.type(composer, "keep this draft");
      composer.setSelectionRange(5, 9);

      await user.keyboard("{Control>},{/Control}");
      const settings = await screen.findByRole("region", { name: "Settings" });
      expect(screen.queryByRole("dialog", { name: "Settings" })).toBeNull();
      expect(screen.queryByRole("textbox", { name: "Message" })).toBeNull();
      expect(screen.queryByRole("navigation", { name: "Chats" })).toBeNull();
      expect(screen.queryByText("A pending server problem")).toBeNull();
      expect(composer).toBeInTheDocument();
      expect(composer).toHaveValue("keep this draft");
      expect(composer.closest("main")).toHaveAttribute("aria-hidden", "true");
      expect(composer.closest("main")).toHaveAttribute("inert");
      await user.click(
        within(settings).getByRole("button", { name: "Devices" }),
      );

      if (dismiss === "Escape") await user.keyboard("{Escape}");
      else
        await user.click(
          within(settings).getByRole("button", { name: "Close" }),
        );

      await waitFor(() => {
        expect(settings).not.toBeInTheDocument();
        expect(messageField()).toBe(composer);
        expect(composer).toHaveFocus();
      });
      expect(window.location.pathname).toBe("/chats/21");
      expect(openRows()).toEqual([chatRow("Research", "Plans")]);
      expect(composer).toHaveValue("keep this draft");
      expect(composer.selectionStart).toBe(5);
      expect(composer.selectionEnd).toBe(9);
      expect(composer.closest("main")).not.toHaveAttribute("aria-hidden");
      expect(composer.closest("main")).not.toHaveAttribute("inert");
      expect(screen.getByText("A pending server problem")).toHaveAttribute(
        "role",
        "alert",
      );
      expect(engine.send).not.toHaveBeenCalled();
    },
  );

  it("keeps a pending problem off the phone's Settings header and shows it on return", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    fake.set(makeEngine({ error: "A pending server problem" }));
    render(<App />);
    expect(screen.getByText("A pending server problem")).toHaveAttribute(
      "role",
      "alert",
    );

    await user.click(phoneButton("Settings"));
    const settings = await phoneSettings();
    expect(screen.queryByText("A pending server problem")).toBeNull();
    await user.click(within(settings).getByRole("button", { name: "Devices" }));
    await user.click(
      within(settings).getByRole("button", { name: "Back to settings" }),
    );
    await user.click(phoneButton("Chats"));

    expect(screen.getByText("A pending server problem")).toHaveAttribute(
      "role",
      "alert",
    );
  });

  it("searches chats with Ctrl+K from a draft, replacing the last search", async () => {
    const user = userEvent.setup();
    render(<App />);
    expect(chatSearch()).toHaveAttribute("aria-keyshortcuts", "Control+K");

    await user.click(chatRow("Research", "Plans"));
    await user.click(chatRow("Inbox", "General"));
    await user.type(messageField(), "for later");
    await user.keyboard("{Control>}k{/Control}");
    expect(chatSearch()).toHaveFocus();
    expect(
      chatResults().getByRole("option", { name: /^Inbox Draft/u }),
    ).toBeVisible();
    expect(chatResults().getByRole("option", { name: /Plans/u })).toBeVisible();

    await user.keyboard("plans");
    expect(chatSearch()).toHaveValue("plans");
    expect(chatResults().getByRole("option", { name: /Plans/u })).toBeVisible();
    expect(chatResults().queryByRole("option", { name: /^Inbox/u })).toBeNull();
    expect(openRows()).toEqual([chatRow("Inbox", "General")]);
    await user.keyboard("{Control>}k{/Control}inbox");
    expect(chatSearch()).toHaveValue("inbox");
    expect(chatResults().queryByRole("option", { name: /Plans/u })).toBeNull();
    expect(chatRow("Research", "Plans")).toBeVisible();

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("region", { name: "Chat search" })).toBeNull();
    expect(messageField()).toHaveValue("for later");
    await user.click(chatSearch());
    await user.click(screen.getByRole("button", { name: "Recent places" }));
    expect(chatResults().getByRole("option", { name: /Plans/u })).toBeVisible();
    expect(chatResults().queryByRole("option", { name: /Draft/u })).toBeNull();
    await user.click(messageField());
    expect(screen.queryByRole("region", { name: "Chat search" })).toBeNull();
  });

  it("lets the input method finish before navigating to a search result", async () => {
    const user = userEvent.setup();
    fake.set(
      makeEngine({
        tree: {
          ...TREE,
          chats: [
            ...TREE.chats,
            room(31, 1, "회의 일정", { activity: 2 }),
            room(32, 1, "회의 기록", { activity: 1 }),
          ],
        },
      }),
    );
    render(<App />);
    const search = chatSearch();
    await user.click(search);
    fireEvent.compositionStart(search);
    fireEvent.change(search, { target: { value: "회의" } });
    fireEvent.keyDown(search, { key: "ArrowDown", isComposing: true });
    fireEvent.keyDown(search, { key: "Enter", isComposing: true });
    fireEvent.compositionEnd(search, { data: "회의" });
    expect(window.location.pathname).toBe("/chats/11");
    expect(
      chatResults().getByRole("option", {
        name: /^회의 일정 Research/u,
        selected: true,
      }),
    ).toBeVisible();

    await user.keyboard("{ArrowDown}{Enter}");
    expect(openRows()).toEqual([chatRow("Research", "회의 기록")]);
    expect(screen.queryByRole("region", { name: "Chat search" })).toBeNull();
  });

  it("opens a found message at its own page", async () => {
    const user = userEvent.setup();
    const hits = [
      {
        cursor: 8n,
        sessionId: 21,
        botId: 1,
        role: "user",
        createdAtMs: 0,
        snippet: "the budget",
      },
    ] as const;
    fake.set(
      makeEngine({
        searchMessages: () =>
          Promise.resolve({ hits, next: null, partial: false }),
      }),
    );
    render(<App />);
    await user.type(chatSearch(), "budget");
    await user.click(
      await chatResults().findByRole("option", { name: /^Plans,\s*You/u }),
    );
    expect(window.location.pathname).toBe("/chats/21/messages/8");
    expect(screen.queryByRole("region", { name: "Chat search" })).toBeNull();
  });

  it("expands unread chats and filters them separately from drafts", async () => {
    const user = userEvent.setup();
    const chats = Array.from({ length: 16 }, (_, index) =>
      room(31 + index, 1, `Review ${String(index)}`, { activity: 1 }),
    );
    fake.set(
      makeEngine({ tree: { ...TREE, chats: [...TREE.chats, ...chats] } }),
    );
    render(<App />);
    update({
      events: chats.map(({ id }) =>
        create(EventSchema, {
          kind: "assistant",
          cursor: BigInt(id),
          sessionId: BigInt(id),
          botId: 1n,
          text: "Reply",
        }),
      ),
    });
    await user.click(chatSearch());
    const unread = () =>
      chatResults().getAllByRole("option", {
        name: /^Review \d+ Research 1 unread/u,
      });
    const hidden = chats.length - unread().length;
    await user.click(
      chatResults().getByRole("option", {
        name: `Show ${String(hidden)} more`,
      }),
    );
    expect(unread()).toHaveLength(chats.length);

    await user.click(screen.getByRole("button", { name: "Search filters" }));
    await user.click(screen.getByRole("button", { name: "Drafts" }));
    expect(chatResults().getByText("No matching chats")).toBeVisible();
    expect(chatResults().queryByRole("option")).toBeNull();
  });

  it("switches from the Settings tab to chat search and a new draft by keyboard", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    render(<App />);
    await user.keyboard("{Control>},{/Control}");
    const settings = await phoneSettings();
    expectCurrentTab("Settings");
    await user.keyboard("{Control>}k{/Control}");
    expect(settings).not.toBeInTheDocument();
    expectCurrentTab("Chats");
    expect(chatSearch()).toHaveFocus();

    await user.click(phoneButton("Settings"));
    const pane = await phoneSettings();
    await user.click(within(pane).getByRole("button", { name: "Devices" }));
    await user.keyboard("{Control>}n{/Control}");
    expect(pane).not.toBeInTheDocument();
    expect(window.location.pathname).toBe("/chats/new");
    expect(newChat()).toBeInTheDocument();
    expect(phoneNavigation()).toBeNull();
  });

  it("shows the list to search it on a phone", async () => {
    stubViewport(false);
    window.history.replaceState(null, "", "/chats/21");
    const user = userEvent.setup();
    render(<App />);

    await user.type(messageField(), "for later");
    await user.keyboard("{Control>}k{/Control}");
    expect(window.location.pathname).toBe("/chats");
    const search = within(explorer()).getByRole("searchbox", {
      name: "Search chats",
    });
    expect(search).toHaveFocus();
    await user.keyboard("Plans{Enter}");
    expect(search).toHaveFocus();
    document.documentElement.toggleAttribute("data-keyboard-open", true);
    onTestFinished(() => {
      document.documentElement.removeAttribute("data-keyboard-open");
    });
    fireEvent.compositionStart(search);
    fireEvent.keyDown(search, { key: "Enter", isComposing: true });
    fireEvent.compositionEnd(search);
    expect(search).toHaveFocus();
    fireEvent.keyDown(search, { key: "Enter", keyCode: 229 });
    expect(search).toHaveFocus();
    await user.keyboard("{Enter}");
    expect(search).not.toHaveFocus();
    expect(search).toHaveValue("Plans");
    await user.click(chatRow("Research", "Plans"));
    expect(messageField()).toHaveValue("for later");
  });

  it.each([
    [
      "⌘N / ⇧⌘O",
      "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_0)",
      "Meta+N Meta+Shift+O",
      "Meta",
    ],
    [
      "Ctrl+N / Ctrl+Shift+O",
      "Mozilla/5.0 (X11; Linux x86_64)",
      "Control+N Control+Shift+O",
      "Control",
    ],
  ])(
    "starts a new chat with %s, keeping both drafts",
    async (hint, userAgent, aria, mod) => {
      vi.spyOn(navigator, "userAgent", "get").mockReturnValue(userAgent);
      const user = userEvent.setup();
      render(<App />);
      const button = within(explorer()).getByRole("button", {
        name: "New chat",
      });
      expect(button).toHaveAccessibleDescription(hint);
      expect(button).toHaveAttribute("aria-keyshortcuts", aria);

      await user.click(chatRow("Inbox", "General"));
      await user.type(messageField(), "in the chat");
      await user.keyboard(`{${mod}>}n{/${mod}}`);
      expect(recipients("Inbox")).toBeInTheDocument();
      expect(messageField()).toHaveFocus();
      await user.keyboard("in the new one");
      await user.keyboard(`{${mod}>}n{/${mod}}`);
      expect(messageField()).toHaveValue("in the new one");
      expect(messageField()).toHaveFocus();

      await user.click(chatRow("Inbox", "General"));
      expect(messageField()).toHaveValue("in the chat");

      // The alternative, for browsers that keep the first one.
      await user.keyboard(`{${mod}>}{Shift>}O{/Shift}{/${mod}}`);
      expect(newChat()).toBeInTheDocument();
      expect(messageField()).toHaveValue("in the new one");
      expect(messageField()).toHaveFocus();
    },
  );

  it("leaves the workspace alone behind another dialog", async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(screen.getByRole("button", { name: "Chat list options" }));
    await user.click(screen.getByRole("button", { name: "New folder" }));
    const name = screen.getByRole("textbox", { name: "Folder name" });
    await user.type(name, "Scout");

    await user.keyboard("{Control>}k,n{Shift>}O{/Shift}{/Control}");
    expect(name).toHaveFocus();
    expect(name).toHaveValue("Scout");
    expect(window.location.pathname).toBe("/chats/11");
  });

  it("focuses the message field on Backspace instead of going back", async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.type(messageField(), "for later");
    const row = chatRow("Inbox", "General");
    for (const from of [row, document.body]) {
      row.focus();
      if (from === document.body) row.blur();
      expect(document.activeElement).toBe(from);
      // False: the browser's own action, going back, is prevented.
      expect(fireEvent.keyDown(from, { key: "Backspace" })).toBe(false);
      expect(messageField()).toHaveFocus();
      expect(messageField()).toHaveValue("for later");
    }

    // In a field it deletes, as ever.
    await user.keyboard("{Backspace}");
    expect(messageField()).toHaveValue("for late");
    await user.click(chatSearch());
    await user.keyboard("ab{Backspace}");
    expect(chatSearch()).toHaveFocus();
    expect(chatSearch()).toHaveValue("a");
  });

  it("neither goes back nor leaves an open dialog on Backspace", async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(screen.getByRole("button", { name: "Chat list options" }));
    await user.click(screen.getByRole("button", { name: "New folder" }));
    const cancel = within(screen.getByRole("dialog")).getByRole("button", {
      name: "Cancel",
    });
    cancel.focus();
    expect(fireEvent.keyDown(cancel, { key: "Backspace" })).toBe(false);
    expect(cancel).toHaveFocus();
  });

  it("starts no new chat while its button is disabled", async () => {
    const user = userEvent.setup();
    fake.set(makeEngine({ status: "offline" }));
    render(<App />);
    expect(
      within(explorer()).getByRole("button", { name: "New chat" }),
    ).toBeDisabled();

    await user.click(messageField());
    await user.keyboard("{Control>}n{Shift>}O{/Shift}{/Control}");
    expect(newChat()).not.toBeInTheDocument();
    expect(window.location.pathname).toBe("/chats/11");
  });

  it.each([
    { key: "n", code: "KeyN", shiftKey: false, korean: "ㅜ" },
    { key: "O", code: "KeyO", shiftKey: true, korean: "ㅒ" },
  ])(
    "ignores composition and other modifiers with $code, but not another layout",
    ({ korean, ...keys }) => {
      render(<App />);
      const press = { ...keys, ctrlKey: true };
      for (const other of [
        { isComposing: true },
        { key: "Process" },
        { shiftKey: !keys.shiftKey },
        { altKey: true },
        { metaKey: true },
        { ctrlKey: false, metaKey: true },
      ]) {
        fireEvent.keyDown(messageField(), { ...press, ...other });
        expect(newChat()).not.toBeInTheDocument();
      }

      // The same key on a Korean layout.
      fireEvent.keyDown(messageField(), { ...press, key: korean });
      expect(newChat()).toBeInTheDocument();
    },
  );

  /**
   * From the top: Inbox, pinned; the folder Weekly with Retro in it; Research,
   * which is open; and Plans.
   */
  const LISTED: ChatTree = {
    folders: [{ id: 7, title: "Weekly", archived: false }],
    chats: [
      room(11, 1, "General", { activity: 9 }),
      room(12, 2, "General", { activity: 1, pinned: true }),
      room(21, 1, "Plans"),
      room(22, 1, "Retro", { folderId: 7 }),
    ],
    order: [
      { kind: "folder", id: 7 },
      { kind: "chat", id: 22 },
      { kind: "chat", id: 11 },
      { kind: "chat", id: 21 },
      { kind: "chat", id: 12 },
    ],
  };
  const openPath = () => window.location.pathname;
  const weekly = () =>
    within(explorer()).getByRole("button", { name: /^Weekly/u, hidden: true });

  it("goes through the chats in the order of the list, from one message field to the next", async () => {
    const user = userEvent.setup();
    fake.set(makeEngine({ tree: LISTED }));
    render(<App />);
    await user.type(messageField(), "for later");
    const visited = [];
    for (const key of ["ArrowDown", "ArrowDown", "ArrowDown", "ArrowDown"]) {
      await user.keyboard(`{Alt>}{${key}}{/Alt}`);
      visited.push(openPath());
      expect(messageField()).toHaveFocus();
    }
    // Around the end, and into the open folder.
    expect(visited).toEqual([
      "/chats/21",
      "/chats/12",
      "/chats/22",
      "/chats/11",
    ]);
    expect(messageField()).toHaveValue("for later");
    await user.keyboard("{Alt>}{ArrowUp}{/Alt}");
    expect(openPath()).toBe("/chats/22");

    // Closed around the open chat, the folder still marks where to go on.
    await user.click(weekly());
    await user.click(messageField());
    await user.keyboard("{Alt>}{ArrowDown}{/Alt}");
    expect(openPath()).toBe("/chats/11");
    await user.keyboard("{Alt>}{ArrowUp}{/Alt}");
    expect(openPath()).toBe("/chats/12");
    expect(weekly()).toHaveAttribute("aria-expanded", "false");
  });

  it("opens the chat with the number of its row", async () => {
    const user = userEvent.setup();
    fake.set(makeEngine({ tree: LISTED }));
    render(<App />);
    await user.click(messageField());
    await user.keyboard("{Alt>}2{/Alt}");
    expect(openPath()).toBe("/chats/22");
    await user.click(weekly());
    await user.keyboard("{Alt>}3{/Alt}");
    expect(openPath()).toBe("/chats/21");
    expect(messageField()).toHaveFocus();
    await user.keyboard("{Alt>}9{/Alt}");
    expect(openPath()).toBe("/chats/21");
    expect(messageField()).toHaveValue("");
  });

  it("finds the next unread chat, also in a closed folder", async () => {
    const user = userEvent.setup();
    fake.set(makeEngine({ tree: LISTED }));
    render(<App />);
    await user.click(weekly());
    update({
      events: [21, 22].map((id) =>
        create(EventSchema, {
          kind: "assistant",
          cursor: BigInt(id),
          sessionId: BigInt(id),
          botId: 1n,
          text: "Reply",
        }),
      ),
    });
    await user.click(messageField());
    await user.keyboard("{Alt>}{Shift>}{ArrowDown}{/Shift}{/Alt}");
    expect(openPath()).toBe("/chats/21");
    await user.keyboard("{Alt>}{Shift>}{ArrowDown}{/Shift}{/Alt}");
    expect(openPath()).toBe("/chats/22");
    expect(weekly()).toHaveAttribute("aria-expanded", "true");
    await user.keyboard("{Alt>}{Shift>}{ArrowDown}{/Shift}{/Alt}");
    expect(openPath()).toBe("/chats/22");
  });

  it("goes to another chat from the Inbox and, on a phone, from Settings", async () => {
    const setWide = stubViewport(true);
    const user = userEvent.setup();
    fake.set(makeEngine({ tree: LISTED }));
    render(<App />);
    await user.click(messageField());
    await user.keyboard("{Control>}{Shift>}A{/Shift}{/Control}");
    expect(openPath()).toBe("/chats/inbox");
    await user.keyboard("{Alt>}{ArrowDown}{/Alt}");
    expect(openPath()).toBe("/chats/12");
    expect(messageField()).toHaveFocus();

    setWide(false);
    await user.keyboard("{Control>},{/Control}");
    const settings = await phoneSettings();
    await user.keyboard("{Alt>}{ArrowUp}{/Alt}");
    expect(settings).not.toBeInTheDocument();
    expect(openPath()).toBe("/chats/21");
    expect(messageField()).toHaveFocus();
  });

  it.each([true, false])(
    "opens the Inbox and goes back to the chat with the same keys (wide: %s)",
    async (wide) => {
      stubViewport(wide);
      window.history.replaceState(null, "", "/chats/21");
      const user = userEvent.setup();
      render(<App />);
      await user.click(messageField());
      await user.keyboard("{Control>}{Shift>}A{/Shift}{/Control}");
      expect(openPath()).toBe("/chats/inbox");
      await user.keyboard("{Control>}{Shift>}A{/Shift}{/Control}");
      expect(openPath()).toBe("/chats/21");
      expect(messageField()).toHaveFocus();
    },
  );

  it("pins, archives and compacts from the message field, on any layout but never while composing", async () => {
    const user = userEvent.setup();
    const engine = makeEngine({ tree: LISTED });
    fake.set(engine);
    render(<App />);
    const press = (key: string, code: string, isComposing = false) => {
      fireEvent.keyDown(messageField(), {
        key,
        code,
        isComposing,
        ctrlKey: true,
        shiftKey: true,
      });
    };
    press("L", "KeyL", true);
    press("H", "KeyH", true);
    expect(engine.changeTree).not.toHaveBeenCalled();

    press("ㅣ", "KeyL");
    expect(engine.changeTree).toHaveBeenLastCalledWith({
      op: "pin",
      id: 11,
      pinned: true,
    });
    press("ㅗ", "KeyH");
    expect(engine.changeTree).toHaveBeenLastCalledWith({
      op: "archive",
      kind: "chat",
      id: 11,
      archived: true,
    });
    expect(await screen.findByText("Archived Research")).toBeVisible();
    expect(screen.getByRole("button", { name: "Undo" })).toBeEnabled();

    const row = chatRow("Research", "Plans");
    expect(within(row).getByText("No messages yet")).toBeInTheDocument();
    await user.click(messageField());
    await user.keyboard("{Control>}{Shift>}S{/Shift}{/Control}");
    expect(within(row).queryByText("No messages yet")).toBeNull();
    await user.keyboard("{Control>}{Shift>}S{/Shift}{/Control}");
    expect(within(row).getByText("No messages yet")).toBeInTheDocument();
  });

  it("changes no chat offline, or one that is not on screen", async () => {
    const setWide = stubViewport(true);
    const user = userEvent.setup();
    const engine = makeEngine({ tree: LISTED, status: "offline" });
    fake.set(engine);
    render(<App />);
    await user.click(messageField());
    const press = () => user.keyboard("{Control>}{Shift>}LH{/Shift}{/Control}");
    await press();
    update({ status: "online" });
    setWide(false);
    await user.click(screen.getByRole("button", { name: "Back to chats" }));
    await press();
    expect(engine.changeTree).not.toHaveBeenCalled();
  });

  it("opens and closes the screen of the chat", async () => {
    const user = userEvent.setup();
    fake.set(makeEngine({ nodes: [{ id: 9, scopes: SCREEN, online: true }] }));
    render(<App />);
    await user.click(messageField());
    await user.keyboard("{Control>}{Shift>}D{/Shift}{/Control}");
    expect(previewButton()).toHaveFocus();
    await user.keyboard("{Control>}{Shift>}D{/Shift}{/Control}");
    expect(previewButton()).toBeNull();
    expect(screenButton()).toHaveFocus();
  });

  it("shows and takes changed keys at once", async () => {
    const user = userEvent.setup();
    render(<App />);
    const button = within(explorer()).getByRole("button", { name: "New chat" });
    act(() => {
      changeShortcuts({
        newChat: [{ key: "J", code: "KeyJ", mod: true }],
        searchChats: [],
      });
    });
    expect(button).toHaveAccessibleDescription("Ctrl+J");
    expect(button).toHaveAttribute("aria-keyshortcuts", "Control+J");
    expect(chatSearch()).not.toHaveAttribute("aria-keyshortcuts");
    expect(screen.queryByText("Ctrl+K")).toBeNull();

    await user.click(messageField());
    await user.keyboard("{Control>}kn{/Control}");
    expect(messageField()).toHaveFocus();
    expect(newChat()).toBeNull();
    await user.keyboard("{Control>}j{/Control}");
    expect(newChat()).toBeInTheDocument();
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

    expect(screen.getByRole("main")).toHaveTextContent(/^$/u);
    expect(
      within(explorer()).queryByRole("button", { name: /^Research/ }),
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

describe("hidden chats", () => {
  const hiding = (id: number): ChatTree => ({
    ...TREE,
    chats: TREE.chats.map((chat) =>
      chat.id === id ? { ...chat, hidden: true } : chat,
    ),
  });

  it("opens one from its link, but none by itself", () => {
    const tree = {
      ...TREE,
      chats: [...TREE.chats, room(40, 2, "Nightly", { activity: 99 })].map(
        (chat) => (chat.id === 40 ? { ...chat, hidden: true } : chat),
      ),
    };
    fake.set(makeEngine({ tree }));
    window.history.replaceState(null, "", "/chats/40");
    const page = render(<App />);
    expect(window.location.pathname).toBe("/chats/40");
    expect(
      screen.getByRole("heading", { name: "Nightly, Inbox" }),
    ).toBeInTheDocument();
    page.unmount();

    window.history.replaceState(null, "", "/");
    render(<App />);
    expect(window.location.pathname).toBe("/chats/11");
  });

  it("leaves the open chat once it is hidden, and opens it again when asked", async () => {
    const user = userEvent.setup();
    fake.set(makeEngine());
    render(<App />);
    await user.click(chatRow("Research", "Plans"));
    expect(window.location.pathname).toBe("/chats/21");

    update({ tree: hiding(21) });
    expect(window.location.pathname).toBe("/chats/11");

    act(() => {
      navigate("chat", "21");
    });
    expect(window.location.pathname).toBe("/chats/21");
    expect(
      screen.getByRole("heading", { name: "Plans, Research" }),
    ).toBeInTheDocument();
  });

  it("offers a new chat when the only chat is hidden while open", async () => {
    const user = userEvent.setup();
    const only = room(21, 1, "Plans", { activity: 3 });
    fake.set(makeEngine({ tree: { folders: [], chats: [only] } }));
    render(<App />);
    await user.click(chatRow("Research", "Plans"));
    update({ tree: { folders: [], chats: [{ ...only, hidden: true }] } });
    expect(newChat()).toBeInTheDocument();
    expect(screen.queryByRole("log")).not.toBeInTheDocument();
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
    expect(document.title).toBe("Beta feedback — Croffle");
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
    expect(document.title).toBe("Beta survey — Croffle");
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
    await user.click(screen.getByRole("button", { name: "Add people" }));
    const list = within(screen.getByRole("dialog", { name: "New chat" }));
    await user.click(list.getByRole("checkbox", { name: "Atlas" }));
    await user.click(list.getByRole("checkbox", { name: "Quill" }));
    await user.click(list.getByRole("button", { name: "Write message" }));
    await user.type(messageField(), "night shift{Enter}");

    // Listed under its first message until it is named.
    expect(
      await screen.findByRole("log", { name: "Conversation in night shift" }),
    ).toBeInTheDocument();
    expect(openRows()).toEqual([chatRow("Atlas, Quill", "night shift")]);

    // The next one is to both already.
    await startNew(user);
    expect(recipients("Atlas, Quill")).toBeInTheDocument();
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
 * only the Settings split on a tablet, none on a phone. Nothing else
 * (motion, colour scheme) ever matches.
 * Returns a resize that notifies the listeners as a browser would.
 */
function stubViewport(wide: boolean | "tablet") {
  let current = wide;
  const listeners = new Set<() => void>();
  vi.stubGlobal("matchMedia", (media: string) => ({
    get matches() {
      return current === "tablet"
        ? media === "(min-width: 48rem)"
        : current && media.includes("min-width");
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

/** The open Screen's offer to open the node's. */
function previewButton() {
  return screen.queryByRole("button", { name: "Open" });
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

    await user.pointer({ keys: "[TouchA]", target: research });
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
    expect(messageField()).toHaveFocus();
    expect(phoneNavigation()).toBeNull();
    await user.keyboard("plan{Enter}");
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(21n, "plan");

    await user.click(screen.getByRole("button", { name: "Back to chats" }));
    expect(plans).toHaveFocus();
    expect(plans).toHaveAttribute("aria-current", "true");

    const general = chatRow("Research", "General");
    general.focus();
    await user.keyboard("{Enter}");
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
      screen.getByRole("log", {
        name: "Conversation with Research",
        hidden: true,
      }),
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

  it.each([
    { layout: "wide", wide: true },
    { layout: "narrow", wide: false },
  ])(
    "opens a live browser again back in its chat on a $layout screen",
    async ({ wide }) => {
      const sockets: string[] = [];
      vi.stubGlobal(
        "WebSocket",
        class {
          onopen: (() => void) | null = null;
          onmessage: ((event: { data: ArrayBuffer }) => void) | null = null;
          path: string | undefined;
          constructor(url: string) {
            expect(new URL(url).pathname).toBe("/rpc/media");
            queueMicrotask(() => {
              this.onopen?.();
              const data = new ArrayBuffer(5);
              new Uint8Array(data).set(new TextEncoder().encode("ready"));
              this.onmessage?.({ data });
            });
          }
          send(data: Uint8Array) {
            if (this.path === undefined) {
              this.path = mediaTarget(data);
              sockets.push(`+${this.path}`);
            }
          }
          close() {
            if (this.path !== undefined) sockets.push(`-${this.path}`);
          }
        },
      );
      stubViewport(wide);
      const user = userEvent.setup();
      update({ defaultBrowser: true, nodes: [] });
      render(<App />);
      await user.click(chatRow("Research", "Plans"));
      await user.click(screen.getByRole("button", { name: "Screen" }));
      await user.click(screen.getByRole("button", { name: "Open" }));
      const view = () => screen.queryByLabelText("Screen preview");
      expect(view()).toHaveTextContent("Default browser");
      expect(window.location.pathname).toBe("/chats/21/browser/default");

      if (!wide) {
        await user.click(screen.getByRole("button", { name: "Back to chats" }));
        expect(view()).toBeNull();
      }
      await user.click(chatRow("Research", "General"));
      expect(view()).toBeNull();
      if (!wide) {
        await user.click(screen.getByRole("button", { name: "Back to chats" }));
      }
      const { length } = window.history;
      await user.click(chatRow("Research", "Plans"));
      expect(view()).toHaveTextContent("Default browser");
      expect(sockets.filter((path) => path.includes("browser"))).toEqual([
        "+/api/browser/1",
        "-/api/browser/1",
        "+/api/browser/1",
      ]);
      expect(window.location.pathname).toBe("/chats/21");
      expect(window.history).toHaveLength(length + 1);
      if (wide) {
        // The press on the chat put the cursor in its field, as ever.
        expect(messageField()).toHaveFocus();
      }
    },
  );

  it("stays with its chat when a wide screen narrows, and closes with the list", async () => {
    const resize = stubViewport(true);
    const user = userEvent.setup();
    render(<App />);
    expect(phoneNavigation()).toBeNull();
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

    expect(phoneButton("Chats")).toHaveAttribute("aria-current", "page");
    resize(true);
    expect(phoneNavigation()).toBeNull();
    expect(screenButton()).toBeInTheDocument();
    expect(previewButton()).not.toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Message" })).toHaveValue(
      "half a thought",
    );
  });
});

describe.each(["web", "ios", "android"] as const)(
  "back swipes on top-level tabs in %s",
  (platform) => {
    beforeEach(() => {
      if (platform === "ios") {
        document.documentElement.dataset["croffleIos"] = "true";
      } else if (platform === "android") {
        document.documentElement.dataset["croffleAndroid"] = "true";
      }
    });

    afterEach(() => {
      delete document.documentElement.dataset["croffleIos"];
      delete document.documentElement.dataset["croffleAndroid"];
    });

    it.each([
      ["Friends", "/chats/people"],
      ["Chats", "/chats"],
      ["Open Inbox", "/chats/inbox"],
      ["Settings", "/settings"],
    ])("keeps %s in place after a back swipe", async (tab, path) => {
      stubViewport(false);
      const user = userEvent.setup();
      render(<App />);
      // Leave real chat history behind each root, as in the native host.
      await user.click(chatRow("Research", "General"));
      await user.click(screen.getByRole("button", { name: "Back to chats" }));
      await user.click(phoneButton(tab));
      const pane =
        tab === "Settings"
          ? await phoneSettings()
          : tab === "Chats"
            ? explorer().closest<HTMLElement>(
                '[data-slot="workspace-list"] [tabindex="-1"]',
              )
            : screen.getByRole("main");
      if (pane === null) throw new Error("the tab has no pane");
      const length = window.history.length;
      expect(document.documentElement).toHaveAttribute("data-croffle-tab-root");

      swipeFromEdge(pane, RETURNED);
      swipeFromEdge(pane, ACROSS, () => {
        expect(pane).not.toHaveAttribute("data-edge-back");
        expect(pane.style.transform).toBe("");
      });
      expect(window.location.pathname).toBe(path);
      expect(window.history).toHaveLength(length);
      expectCurrentTab(tab);
    });
  },
);

describe("a swipe back in the iOS app", () => {
  beforeEach(() => {
    document.documentElement.dataset["croffleIos"] = "true";
  });

  afterEach(() => {
    delete document.documentElement.dataset["croffleIos"];
  });

  it("does not treat a tab covered by a modal as the Android Back destination", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    const view = render(<App />);
    await user.click(phoneButton("Chats"));
    expect(document.documentElement).toHaveAttribute("data-croffle-tab-root");
    await user.click(screen.getByRole("button", { name: "New folder" }));
    expect(screen.getByRole("dialog")).toBeVisible();
    await waitFor(() => {
      expect(document.documentElement).not.toHaveAttribute(
        "data-croffle-tab-root",
      );
    });
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(document.documentElement).toHaveAttribute("data-croffle-tab-root");
    });
    view.unmount();
    expect(document.documentElement).not.toHaveAttribute(
      "data-croffle-tab-root",
    );
  });

  it("leaves a chat for the list, which does not move in again, the draft kept", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    render(<App />);
    const research = chatRow("Research", "General");
    await user.click(research);
    await user.type(messageField(), "half a thought");

    const chat = screen.getByRole("main");
    swipeFromEdge(chat, ACROSS, () => {
      expect(chat).toHaveAttribute("data-edge-back");
      expect(window.location.pathname).toBe("/chats/11");
    });
    expect(window.location.pathname).toBe("/chats");
    expect(chat).not.toHaveAttribute("data-edge-back");
    expect(chat).toHaveClass("pane-away");
    const listPane = explorer().closest<HTMLElement>(
      '[data-slot="workspace-list"] [tabindex="-1"]',
    );
    expect(listPane).not.toHaveAttribute("aria-hidden");
    expect(listPane?.style.transform).toBe("");
    expect(research).toHaveFocus();

    await user.click(research);
    expect(messageField()).toHaveValue("half a thought");
  });

  it("leaves a new chat only when the finger does not return", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    render(<App />);
    await startNew(user);

    swipeFromEdge(screen.getByRole("main"), RETURNED);
    expect(newChat()).toBeInTheDocument();
    expect(window.location.pathname).toBe("/chats/new");

    swipeFromEdge(screen.getByRole("main"), ACROSS);
    expect(newChat()).not.toBeInTheDocument();
    expect(window.location.pathname).toBe("/chats");
  });

  it("reveals the filtered Inbox while swiping a question, not for its Chats shortcut", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    const question: Item = {
      id: "question:21",
      kind: "question",
      title: "Research · Plans",
      body: "Can you meet?",
      at: 1000,
      count: 1,
      read: true,
      pending: true,
      session: "21",
      cursor: "8",
      room: null,
      target: "c".repeat(32),
      sender: { kind: "bot", id: "1", name: "Research" },
      chat: "Plans",
      unread: 0,
      action: null,
    };
    vi.stubGlobal("fetch", (path: string) =>
      path === "/api/inbox"
        ? Promise.resolve(Response.json({ items: [question] }))
        : Promise.reject(new TypeError("offline")),
    );
    render(<App />);
    const chat = screen.getByRole("main", { hidden: true });
    await user.click(
      await screen.findByRole("button", {
        name: /Question waiting Plans · Research/u,
      }),
    );
    expect(window.location.pathname).toBe("/chats/21");
    expect(screen.getByRole("button", { name: "Back to chats" })).toBeVisible();
    swipeFromEdge(chat, ACROSS);
    expectCurrentTab("Chats");
    await user.click(phoneButton("Open Inbox"));
    await user.click(screen.getByRole("button", { name: /^Needs attention/u }));
    const inbox = screen.getByRole("region", { name: "Inbox" });
    inbox.scrollTop = 120;
    await user.click(
      screen.getByRole("button", { name: /Question.*Plans Research/u }),
    );
    expect(window.location.pathname).toBe("/chats/21");
    const back = screen.getByRole("button", { name: "Back to Inbox" });
    swipeFromEdge(chat, RETURNED, () => {
      expect(screen.queryByRole("region", { name: "Inbox" })).toBeNull();
      expect(inbox.closest("[aria-hidden=true]")).toBeVisible();
      expect(inbox.scrollTop).toBe(120);
    });
    expect(screen.queryByRole("region", { name: "Inbox" })).toBeNull();
    expect(back).toBeVisible();
    swipeFromEdge(chat, ACROSS);
    expectCurrentTab("Open Inbox");
    expect(screen.getByRole("region", { name: "Inbox" })).toBe(inbox);
    expect(inbox.scrollTop).toBe(120);
    expect(
      screen.getByRole("button", { name: /^Needs attention/u }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(fake.get().send).not.toHaveBeenCalled();
  });

  it("returns from a Settings detail and keeps the root tab until another tab is chosen", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    render(<App />);
    await user.click(phoneButton("Open Inbox"));
    await user.click(phoneButton("Settings"));
    const settings = await phoneSettings();
    const entry = within(settings).getByRole("button", { name: "Devices" });
    await user.click(entry);
    const page = within(settings)
      .getByRole("button", { name: "Back to settings" })
      .closest<HTMLElement>('[data-slot="settings-detail"]');
    if (!page) throw new Error("the page has no pane");
    expect(document.documentElement).not.toHaveAttribute(
      "data-croffle-tab-root",
    );

    swipeFromEdge(page, ACROSS);
    expect(window.location.pathname).toBe("/settings");
    expect(document.documentElement).toHaveAttribute("data-croffle-tab-root");
    expect(entry).toHaveFocus();
    expectCurrentTab("Settings");
    swipeFromEdge(settings, RETURNED);
    expectCurrentTab("Settings");
    swipeFromEdge(settings, ACROSS);
    expect(window.location.pathname).toBe("/settings");
    expectCurrentTab("Settings");
    await user.click(phoneButton("Open Inbox"));
    expect(window.location.pathname).toBe("/chats/inbox");
    swipeFromEdge(screen.getByRole("main"), ACROSS);
    expectCurrentTab("Open Inbox");
  });

  it("does nothing where the list shows beside the chat", async () => {
    stubViewport(true);
    const user = userEvent.setup();
    render(<App />);
    await user.click(chatRow("Research", "Plans"));

    swipeFromEdge(screen.getByRole("main"), ACROSS);
    expect(window.location.pathname).toBe("/chats/21");
  });
});

it.each(["Open Inbox", "Friends"])(
  "keeps the focus on %s as the layout changes",
  async (tab) => {
    const resize = stubViewport(false);
    const user = userEvent.setup();
    render(<App />);
    await user.click(phoneButton(tab));
    screen.getByRole("main").focus();
    resize(true);
    // The Inbox is beside the pane then.
    expect(
      tab === "Friends"
        ? screen.getByRole("main")
        : screen.getByRole("region", { name: "Inbox" }),
    ).toHaveFocus();
    resize(false);
    expect(screen.getByRole("main")).toHaveFocus();
  },
);

describe("the slide between panes on a phone", () => {
  let slides: ReturnType<typeof stubSlides>;

  beforeEach(() => {
    slides = stubSlides();
  });

  afterEach(() => {
    slides.restore();
  });

  function setUp() {
    stubViewport(false);
    render(<App />);
    return {
      user: userEvent.setup(),
      research: chatRow("Research", "General"),
    };
  }

  /** With the keyboard: a mouse puts the focus in the message field. */
  async function openChat(user: UserEvent, row: HTMLElement) {
    row.focus();
    await user.keyboard("{Enter}");
  }

  function listPane() {
    const pane = document.querySelector<HTMLElement>(
      '[data-slot="workspace-list"] [tabindex="-1"]',
    );
    if (pane === null) throw new Error("the list has no pane");
    return pane;
  }

  /**
   * Neither pane is off its place or left marked, and only the one not shown
   * is out of use, in no way that every element in it inherits.
   */
  function expectAtRest(shown: "list" | "chat") {
    expect(slides.playing()).toEqual([]);
    expect(document.querySelector("[data-edge-back]")).toBeNull();
    const chat = document.querySelector("main");
    expect(chat?.classList.contains("pane-away")).toBe(shown === "list");
    for (const [pane, covered] of [
      [chat, shown === "list"],
      [listPane(), shown === "chat"],
    ] as const) {
      expect(pane?.getAttribute("aria-hidden")).toBe(covered ? "true" : null);
      expect(pane).not.toHaveAttribute("inert");
    }
  }

  /** A step of the browser's history, which says whether it was animated. */
  async function travel(delta: 1 | -1, animated: boolean | undefined) {
    const tell = (event: PopStateEvent) => {
      if (animated === undefined) return;
      Object.defineProperty(event, "hasUAVisualTransition", {
        value: animated,
      });
    };
    window.addEventListener("popstate", tell, { capture: true, once: true });
    await act(async () => {
      const arrived = new Promise((resolve) => {
        window.addEventListener("popstate", resolve, { once: true });
      });
      window.history.go(delta);
      await arrived;
    });
  }

  it("brings a chat over the list and takes it off again with Back", async () => {
    const { user, research } = setUp();
    await openChat(user, research);
    const chat = screen.getByRole("main");
    expect(slides.of(chat)).toMatchObject({
      from: "translate3d(100%, 0px, 0px)",
      to: "translate3d(0%, 0px, 0px)",
      duration: 300,
    });
    expect(slides.of(listPane())).toMatchObject({
      from: "translate3d(0%, 0px, 0px)",
      to: "translate3d(-25%, 0px, 0px)",
    });
    expect(listPane()).toHaveAttribute("aria-hidden", "true");
    slides.finish();
    expectAtRest("chat");
    const back = screen.getByRole("button", { name: "Back to chats" });
    expect(back).toHaveFocus();

    await user.click(back);
    expect(slides.of(chat)).toMatchObject({
      from: "translate3d(0%, 0px, 0px)",
      to: "translate3d(100%, 0px, 0px)",
    });
    // Still to be seen as it was, but gone for everything else.
    expect(chat).not.toHaveClass("pane-away");
    expect(chat).toContainElement(back);
    expect(chat).toHaveAttribute("aria-hidden", "true");
    expect(research).toHaveFocus();
    back.focus();
    expect(research).toHaveFocus();
    expectCurrentTab("Chats");
    slides.finish();
    expectAtRest("list");
  });

  it("keeps the keyboard and stray clicks out of the list under a chat", async () => {
    const { user, research } = setUp();
    await openChat(user, research);
    slides.finish();
    const back = screen.getByRole("button", { name: "Back to chats" });
    const other = chatRow("Research", "Plans");
    act(() => {
      other.focus();
    });
    expect(back).toHaveFocus();
    fireEvent.click(other);
    expect(window.location.pathname).toBe("/chats/11");

    fireEvent.keyDown(back, { key: "Tab" });
    expect(listPane().inert).toBe(true);
    await user.click(back);
    slides.finish();
    expect(listPane().inert).toBe(false);
    expect(research).toHaveFocus();
    fireEvent.click(other);
    expect(window.location.pathname).toBe("/chats/21");
  });

  it("turns around where it is when the user changes their mind", async () => {
    const { user, research } = setUp();
    await openChat(user, research);
    const chat = screen.getByRole("main");
    const at = (left: number) => {
      vi.spyOn(chat, "getBoundingClientRect").mockReturnValue(
        new DOMRect(left, 0, 400, 800),
      );
    };
    at(100);
    await user.click(screen.getByRole("button", { name: "Back to chats" }));
    expect(slides.of(chat)).toMatchObject({
      from: "translate3d(25%, 0px, 0px)",
      to: "translate3d(100%, 0px, 0px)",
    });
    at(300);
    await openChat(user, research);
    expect(slides.of(chat)).toMatchObject({
      from: "translate3d(75%, 0px, 0px)",
      to: "translate3d(0%, 0px, 0px)",
    });
    // One each for the chat, the list, and its tabs.
    expect(slides.playing()).toHaveLength(3);
    slides.finish();
    expectAtRest("chat");
    expect(screen.getByRole("button", { name: "Back to chats" })).toHaveFocus();
  });

  it("lets another tab end it at once", async () => {
    const { user, research } = setUp();
    await openChat(user, research);
    slides.finish();
    const chat = screen.getByRole("main");
    await user.click(screen.getByRole("button", { name: "Back to chats" }));
    await user.click(phoneButton("Friends"));
    expect(slides.playing()).toEqual([]);
    expect(document.querySelector("[data-edge-back]")).toBeNull();
    await user.click(phoneButton("Chats"));
    await openChat(user, research);
    slides.finish();
    await user.click(screen.getByRole("button", { name: "Back to chats" }));
    await user.click(phoneButton("Open Inbox"));
    expect(slides.of(chat)).toBeUndefined();
    expect(chat).toHaveClass("pane-away");
    expect(screen.getByRole("main")).toContainElement(
      screen.getByRole("region", { name: "Inbox" }),
    );
  });

  it("brings the Inbox over the list from the left and takes it off to there", async () => {
    const { user } = setUp();
    await user.click(phoneButton("Open Inbox"));
    const pane = screen.getByRole("main");
    const inbox = screen.getByRole("region", { name: "Inbox" });
    expect(slides.of(pane)).toMatchObject({
      from: "translate3d(-100%, 0px, 0px)",
      to: "translate3d(0%, 0px, 0px)",
    });
    // The list stays in place under it.
    expect(slides.playing()).toHaveLength(1);
    expect(pane).toHaveFocus();
    expect(listPane()).toHaveAttribute("data-parked");
    slides.finish();
    expect(slides.playing()).toEqual([]);
    expect(pane).not.toHaveAttribute("data-edge-back");

    await user.click(phoneButton("Chats"));
    expect(slides.of(pane)).toMatchObject({
      from: "translate3d(0%, 0px, 0px)",
      to: "translate3d(-100%, 0px, 0px)",
    });
    // Still to be seen, but the list is what is in use.
    expect(inbox).toBeInTheDocument();
    expect(pane).toHaveAttribute("aria-hidden", "true");
    expect(listPane()).toContainElement(
      document.activeElement as HTMLElement | null,
    );
    expect(listPane()).not.toHaveAttribute("data-parked");
    slides.finish();
    expect(inbox).not.toBeInTheDocument();
    expectAtRest("list");
  });

  it("goes with the last of several quick taps on the tabs", async () => {
    const { user } = setUp();
    await user.click(phoneButton("Friends"));
    const friends = screen.getByRole("main");
    await user.click(phoneButton("Open Inbox"));
    // Friends is what the Inbox covers.
    expect(friends).toBeInTheDocument();
    expect(friends).toHaveAttribute("aria-hidden", "true");
    await user.click(phoneButton("Chats"));
    expect(friends).not.toBeInTheDocument();
    await user.click(phoneButton("Open Inbox"));
    await user.click(phoneButton("Friends"));
    expect(slides.playing()).toHaveLength(1);
    slides.finish();
    expect(slides.playing()).toEqual([]);
    expect(document.querySelector("[data-edge-back]")).toBeNull();
    const main = screen.getByRole("main");
    expect(main).not.toHaveAttribute("data-parked");
    expect(main).toHaveTextContent("Friends");
    expect(screen.queryByRole("region", { name: "Inbox" })).toBeNull();

    await user.click(phoneButton("Settings"));
    await user.click(phoneButton("Open Inbox"));
    // Settings lies over the tabs, which do not move under it.
    expect(slides.playing()).toEqual([]);
  });

  it("keeps the Inbox under a chat only while that slides over it", async () => {
    vi.stubGlobal("fetch", (path: string) =>
      path === "/api/inbox"
        ? Promise.resolve(
            Response.json({
              items: [
                {
                  id: "reply:21",
                  kind: "reply",
                  title: "Research · Plans",
                  body: "A reservation",
                  at: 1000,
                  count: 1,
                  read: true,
                  pending: false,
                  session: "21",
                  cursor: null,
                  room: null,
                  target: null,
                  sender: { kind: "bot", id: "1", name: "Research" },
                  chat: "Plans",
                  unread: 0,
                  action: null,
                },
              ],
            }),
          )
        : Promise.reject(new TypeError("offline")),
    );
    const { user } = setUp();
    await user.click(phoneButton("Open Inbox"));
    const list = screen.getByRole("region", { name: "Inbox" });
    await user.click(
      await screen.findByRole("button", { name: /Plans.*A reservation/u }),
    );
    const pane = list.closest('[tabindex="-1"]');
    if (pane === null) throw new Error("the Inbox has no pane");
    expect(slides.of(pane)?.to).toBe("translate3d(-25%, 0px, 0px)");
    expect(pane).toHaveAttribute("aria-hidden", "true");
    slides.finish();
    expect(list).not.toBeInTheDocument();

    const chat = screen.getByRole("main");
    await user.click(screen.getByRole("button", { name: "Back to Inbox" }));
    // The chat slides off as it is.
    expect(chat).toBeVisible();
    expect(chat.querySelector('[role="log"]')).not.toBeNull();
    expect(screen.getByRole("main")).toHaveFocus();
    expect(screen.getByRole("region", { name: "Inbox" })).toBeVisible();
    slides.finish();
    // It stays, parked, for the way back to it or to the list.
    expect(chat).toHaveClass("pane-away");
    expect(chat).toHaveAttribute("aria-hidden", "true");
    expect(slides.playing()).toEqual([]);
  });

  it("slides for Back and Forward unless the browser moved the page itself", async () => {
    const { user, research } = setUp();
    await openChat(user, research);
    slides.finish();
    const chat = screen.getByRole("main");

    await travel(-1, false);
    expect(slides.of(chat)?.to).toBe("translate3d(100%, 0px, 0px)");
    slides.finish();
    expectAtRest("list");
    await travel(1, false);
    expect(slides.of(chat)?.to).toBe("translate3d(0%, 0px, 0px)");
    // A gesture of the browser during a slide ends that too.
    await travel(-1, true);
    expectAtRest("list");
    await travel(1, true);
    expectAtRest("chat");
    // A browser that cannot tell may have.
    await travel(-1, undefined);
    expectAtRest("list");
  });

  it("goes on from the finger without a slide of its own", async () => {
    document.documentElement.dataset["croffleIos"] = "true";
    onTestFinished(() => {
      delete document.documentElement.dataset["croffleIos"];
    });
    const { user, research } = setUp();
    await openChat(user, research);
    const chat = screen.getByRole("main");
    // The finger may catch the chat on its way in.
    swipeFromEdge(chat, ACROSS, () => {
      expect(slides.playing()).toEqual([]);
      expect(listPane()).toHaveStyle({
        transform: "translate3d(-8.75px, 0px, 0px)",
      });
    });
    expect(window.location.pathname).toBe("/chats");
    expectAtRest("list");
    expect(listPane().style.transform).toBe("");
    expect(research).toHaveFocus();
  });

  it("changes panes at once with reduced motion", async () => {
    const { user, research } = setUp();
    vi.stubGlobal("matchMedia", (media: string) => ({
      matches: media.includes("reduced-motion"),
      media,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }));
    await openChat(user, research);
    expectAtRest("chat");
    await user.click(screen.getByRole("button", { name: "Back to chats" }));
    expectAtRest("list");
    expect(research).toHaveFocus();
  });

  it("mounts a chat opened by touch after the first frame, with the focus kept", async () => {
    document.documentElement.toggleAttribute("data-touch-focus", true);
    onTestFinished(() => {
      document.documentElement.removeAttribute("data-touch-focus");
    });
    const { research } = setUp();
    const other = chatRow("Research", "Plans");
    fireEvent.click(other);
    expect(screen.queryByRole("log")).toBeNull();
    expect(screen.getByRole("button", { name: "Back to chats" })).toHaveFocus();
    await screen.findByRole("log", { name: "Conversation with Research" });
    expect(screen.getByRole("button", { name: "Back to chats" })).toHaveFocus();
    slides.finish();
    expectAtRest("chat");
    expect(research).not.toHaveAttribute("aria-current");
  });

  it("takes a press on Back that the chat came in under", async () => {
    document.documentElement.toggleAttribute("data-touch-focus", true);
    onTestFinished(() => {
      document.documentElement.removeAttribute("data-touch-focus");
    });
    setUp();
    fireEvent.click(chatRow("Research", "Plans"));
    const first = screen.getByRole("button", { name: "Back to chats" });
    fireEvent.pointerDown(first);
    await screen.findByRole("log", { name: "Conversation with Research" });
    const back = screen.getByRole("button", { name: "Back to chats" });
    expect(back).not.toBe(first);
    const over = vi.fn(() => back);
    Object.defineProperty(document, "elementFromPoint", {
      configurable: true,
      value: over,
    });
    onTestFinished(() => {
      Reflect.deleteProperty(document, "elementFromPoint");
    });
    fireEvent.pointerUp(window);
    expect(window.location.pathname).toBe("/chats");
    fireEvent.pointerUp(window);
    expect(over).toHaveBeenCalledTimes(1);
  });

  it("slides the details off a chat that is back in use at once", async () => {
    fake.set(
      makeEngine({
        tree: {
          folders: [],
          chats: [room(15, 1, "Launch crew", { members: [1, 2] })],
        },
      }),
    );
    stubViewport(false);
    render(<App />);
    const user = userEvent.setup();
    await openChat(
      user,
      within(explorer()).getByRole("button", { name: /^Launch crew/ }),
    );
    slides.finish();
    const trigger = screen.getByRole("button", { name: /Chat actions/u });
    await user.click(trigger);
    await user.click(screen.getByRole("menuitem", { name: "Chat details" }));
    const page = screen.getByRole("region", { name: "Chat details" });
    expect(slides.of(page)?.from).toBe("translate3d(100%, 0px, 0px)");
    slides.finish();

    await user.click(
      within(page).getByRole("button", { name: "Back to chat" }),
    );
    await waitFor(() => {
      expect(slides.of(page)?.to).toBe("translate3d(100%, 0px, 0px)");
    });
    expect(page).toHaveAttribute("inert");
    expect(page).toHaveAttribute("aria-hidden", "true");
    expect(trigger).toHaveFocus();
    slides.finish();
    expect(page).not.toBeInTheDocument();
    expectAtRest("chat");
  });

  it("slides a Settings page over the list and off it", async () => {
    const { user } = setUp();
    await user.click(phoneButton("Settings"));
    const settings = await phoneSettings();
    expect(slides.playing()).toEqual([]);
    const entry = within(settings).getByRole("button", { name: "Devices" });
    await user.click(entry);
    const back = within(settings).getByRole("button", {
      name: "Back to settings",
    });
    const page = back.closest('[data-slot="settings-detail"]');
    if (page === null) throw new Error("the page has no pane");
    expect(slides.of(page)?.from).toBe("translate3d(100%, 0px, 0px)");
    slides.finish();
    expect(slides.playing()).toEqual([]);

    await user.click(back);
    expect(slides.of(page)?.to).toBe("translate3d(100%, 0px, 0px)");
    expect(page).toHaveAttribute("aria-hidden", "true");
    expect(entry).toHaveFocus();
    slides.finish();
    expect(slides.playing()).toEqual([]);
    expect(page).not.toHaveAttribute("data-edge-back");
  });
});

describe("tool calls of the open chat", () => {
  beforeEach(() => {
    const log: readonly (readonly [kind: string, text: string])[] = [
      ["ai_started", ""],
      ["ai_tool", "/schedule list"],
      ["result", "ok"],
      ["assistant", "Nothing is planned."],
    ];
    update({
      events: log.map(([kind, text], index) =>
        create(EventSchema, {
          cursor: BigInt(index + 1),
          kind,
          text,
          botId: 1n,
          sessionId: 11n,
          actorId: 7n,
        }),
      ),
    });
  });

  /** The list of the one run of calls, open or not. */
  function calls() {
    return screen.getByTitle("1 tool call").parentElement;
  }

  it("are folded again after a look at the list on a phone, the draft kept", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    render(<App />);
    await user.click(chatRow("Research", "General"));
    expect(calls()).not.toHaveAttribute("open");
    await user.click(screen.getByTitle("1 tool call"));
    await user.type(messageField(), "half a thought");
    expect(calls()).toHaveAttribute("open");

    await user.click(screen.getByRole("button", { name: "Back to chats" }));
    await user.click(chatRow("Research", "General"));
    expect(calls()).not.toHaveAttribute("open");
    expect(messageField()).toHaveValue("half a thought");
  });

  it("are folded again once Settings over the chat closes, the draft kept", async () => {
    const user = userEvent.setup();
    render(<App />);
    expect(calls()).not.toHaveAttribute("open");
    await user.click(screen.getByTitle("1 tool call"));
    await user.type(messageField(), "half a thought");
    expect(calls()).toHaveAttribute("open");

    const dialog = await openDevices(user);
    await user.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(calls()).not.toHaveAttribute("open");
    expect(messageField()).toHaveValue("half a thought");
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

  it("leaves New bot in one Back from import and restores the unsent chat", async () => {
    const user = userEvent.setup();
    openAt("/chats/21");
    await user.type(messageField(), "still writing");

    const setup = await openBotSetup(user);
    const name = within(setup).getByRole("textbox", { name: "Bot name" });
    await user.type(name, "Private draft");
    await user.click(
      within(explorer()).getByRole("button", { name: "New bot" }),
    );
    expect(name).toHaveValue("Private draft");
    await user.click(
      within(setup).getByRole("button", { name: /Import a bot/ }),
    );
    expect(
      within(setup).getByRole("heading", { name: "Import a bot", level: 1 }),
    ).toBeVisible();
    expect(
      within(setup).queryByRole("textbox", { name: "Bot name" }),
    ).toBeNull();
    expect(address()).toBe("/chats/new-bot");

    await travel(-1);
    expect(address()).toBe("/chats/21");
    expect(openRows()).toEqual([chatRow("Research", "Plans")]);
    expect(messageField()).toHaveValue("still writing");
    await travel(1);
    expect(address()).toBe("/chats/new-bot");
    expect(screen.getByRole("textbox", { name: "Bot name" })).toHaveValue("");
    expect(fake.get().createBot).not.toHaveBeenCalled();
  });

  it("returns from New bot to a group draft with Cancel", async () => {
    const user = userEvent.setup();
    openAt("/chats/new?bots=2,1");
    await user.type(messageField(), "for both");
    const setup = await openBotSetup(user);
    expect(address()).toBe("/chats/new-bot");
    expect(newChat()).not.toBeInTheDocument();
    await user.click(within(setup).getByRole("button", { name: "Cancel" }));

    expect(
      await screen.findByRole("button", { name: "To Inbox, Research" }),
    ).toBeEnabled();
    expect(address()).toBe("/chats/new?bots=2,1");
    expect(messageField()).toHaveValue("for both");
    expect(fake.get().createBot).not.toHaveBeenCalled();
  });

  it("opens New bot directly on a phone without restoring fields from the link", () => {
    stubViewport(false);
    openAt("/chats/new-bot?bots=2&name=Private");
    expect(address()).toBe("/chats/new-bot");
    expect(phoneNavigation()).toBeNull();
    expect(screen.queryByRole("dialog")).toBeNull();
    const setup = within(screen.getByRole("region", { name: "New bot" }));
    expect(setup.getByRole("textbox", { name: "Bot name" })).toHaveValue("");
    expect(setup.getByRole("button", { name: "Cancel" })).toBeEnabled();
    expect(fake.get().createBot).not.toHaveBeenCalled();
  });

  it("keeps a newer New bot form when a submission left with Back succeeds", async () => {
    const user = userEvent.setup();
    let finish!: (result: null) => void;
    const pending = new Promise<null>((resolve) => {
      finish = resolve;
    });
    const engine = fake.get();
    vi.mocked(engine.createBot).mockReturnValueOnce(pending);
    openAt("/chats/21");
    await createBot(user, "New bot", "Scout");
    expect(engine.createBot).toHaveBeenCalledOnce();
    expect(address()).toBe("/chats/new-bot");
    await travel(-1);
    expect(address()).toBe("/chats/21");
    const setup = await openBotSetup(user);
    const name = within(setup).getByRole("textbox", { name: "Bot name" });
    await user.type(name, "Atlas");

    botCreated(engine, 13n);
    await act(async () => {
      finish(null);
      await pending;
    });
    listBots({ id: 3, name: "Scout", sessionId: 13n });
    expect(address()).toBe("/chats/new-bot");
    expect(name).toBeVisible();
    expect(name).toHaveValue("Atlas");
    expect(engine.createBot).toHaveBeenCalledOnce();
  });

  it("goes back and forward between a chat and Inbox", async () => {
    const user = userEvent.setup();
    openAt("/chats/21");
    const back = screen.getByRole("button", { name: "Go back" });
    const forward = screen.getByRole("button", { name: "Go forward" });
    expect(back).toBeDisabled();

    await user.click(screen.getByRole("button", { name: "Open Inbox" }));
    expect(address()).toBe("/chats/inbox");
    await user.click(back);
    await screen.findByRole("log", { name: "Conversation with Research" });
    expect(openRows()).toEqual([chatRow("Research", "Plans")]);
    expect(address()).toBe("/chats/21");
    expect(back).toBeDisabled();

    await user.click(forward);
    expect(await screen.findByRole("heading", { name: "Inbox" })).toBeVisible();
    expect(address()).toBe("/chats/inbox");
    expect(forward).toBeDisabled();
  });

  it("calls a chat by its title first in the list, its header and the tab", async () => {
    const user = userEvent.setup();
    openAt("/chats/21");
    const [plans] = openRows();
    expect(plans).toHaveAccessibleName(/^Plans,\s*Research$/u);
    expect(
      screen.getByRole("heading", { name: "Plans, Research" }),
    ).toBeVisible();
    expect(document.title).toBe("Plans — Croffle");

    await user.click(chatRow("Research", "General"));
    const [general] = openRows();
    expect(general).toHaveAccessibleName("Research");
    expect(screen.getByRole("heading", { name: "Research" })).toBeVisible();
    expect(document.title).toBe("Research — Croffle");
  });

  it("jumps to a recent chat and drops the forward pages on a new branch", async () => {
    const user = userEvent.setup();
    openAt("/chats/21");
    await user.click(screen.getByRole("button", { name: "Friends" }));
    await user.click(chatRow("Inbox", "General"));
    expect(screen.getByRole("log")).toHaveAccessibleName(
      "Conversation with Inbox",
    );

    const showRecent = async () => {
      await user.click(chatSearch());
      await user.click(screen.getByRole("button", { name: "Recent places" }));
    };
    await showRecent();
    expect(
      chatResults().getByRole("option", { name: "Friends" }),
    ).toBeVisible();
    await user.click(chatResults().getByRole("option", { name: /Plans/u }));
    await screen.findByRole("log", { name: "Conversation with Research" });
    expect(openRows()).toEqual([chatRow("Research", "Plans")]);
    expect(address()).toBe("/chats/21");
    expect(screen.getByRole("button", { name: "Go back" })).toBeDisabled();
    const forward = screen.getByRole("button", { name: "Go forward" });
    expect(forward).toBeEnabled();

    await user.click(chatRow("Research", "General"));
    expect(address()).toBe("/chats/11");
    expect(forward).toBeDisabled();
    await showRecent();
    expect(chatResults().queryByRole("option", { name: "Friends" })).toBeNull();
    expect(chatResults().getByRole("option", { name: /Plans/u })).toBeVisible();

    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("button", { name: "Go back" }));
    await waitFor(() => {
      expect(openRows()).toEqual([chatRow("Research", "Plans")]);
    });
    expect(address()).toBe("/chats/21");
  });

  it("opens Inbox on a phone, links one exact reply, and returns to Inbox after Back and reload", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    const entry: Item = {
      id: "reply:21:8",
      kind: "reply",
      title: "Research · Plans",
      body: "A reservation",
      at: 123,
      count: 2,
      read: false,
      pending: false,
      session: "21",
      cursor: "8",
      room: null,
      target: null,
      sender: { kind: "bot", id: "1", name: "Research" },
      chat: "Plans",
      unread: 2,
      action: null,
    };
    const writes: unknown[] = [];
    vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
      if (path !== "/api/inbox")
        return Promise.reject(new TypeError("offline"));
      if (typeof init.body === "string") {
        writes.push(JSON.parse(init.body));
        return Promise.resolve(Response.json({ ok: true }));
      }
      return Promise.resolve(
        Response.json({
          items: [
            writes.length > 0 ? { ...entry, read: true, unread: 0 } : entry,
          ],
        }),
      );
    });
    fake.set(
      makeEngine({
        events: [8n, 9n].map((cursor) =>
          create(EventSchema, {
            cursor,
            botId: 1n,
            sessionId: 21n,
            kind: "assistant",
            text: cursor === 8n ? "A reservation" : "Another message",
          }),
        ),
      }),
    );
    const page = openAt("/chats");
    await user.click(screen.getByRole("button", { name: "Open Inbox" }));
    expect(address()).toBe("/chats/inbox");
    expect(screen.queryByRole("log")).toBeNull();
    const item = await screen.findByRole("button", {
      name: /2 unread.*Plans.*A reservation/u,
    });
    expect(phoneButton("Open Inbox")).toHaveAccessibleDescription("1 unread");
    await user.click(screen.getByRole("button", { name: "Replies" }));
    await user.click(screen.getByRole("button", { name: "Unread only" }));
    expect(writes).toEqual([]);
    await user.click(item);
    expect(writes).toEqual([{ read: [entry.id] }]);
    expect(address()).toBe("/chats/21/messages/8");
    expect(document.activeElement).toHaveAttribute("aria-current", "true");
    expect(document.activeElement).toHaveTextContent("A reservation");

    await travel(-1);
    expect(address()).toBe("/chats/inbox");
    expect(screen.getByText("No unread items")).toBeVisible();
    await travel(1);
    expect(address()).toBe("/chats/21/messages/8");
    expect(document.activeElement).toHaveTextContent("A reservation");
    await user.click(screen.getByRole("button", { name: "Back to Inbox" }));
    expectCurrentTab("Open Inbox");
    expect(screen.getByRole("button", { name: "Replies" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(screen.getByRole("button", { name: "Unread only" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(screen.getByText("No unread items")).toBeVisible();
    const listed = { name: /Plans.*A reservation/u };
    expect(screen.queryByRole("button", listed)).toBeNull();
    expect(writes).toEqual([{ read: [entry.id] }]);
    page.unmount();
    render(<App />);
    expect(await screen.findByRole("button", listed)).toBeVisible();
    expect(phoneButton("Open Inbox")).toHaveAttribute("aria-current", "page");
    await user.click(phoneButton("Chats"));
    expect(address()).toBe("/chats");
    expect(phoneButton("Chats")).toHaveAttribute("aria-current", "page");
  });

  it.each([null, "8"])(
    "returns from an unavailable Inbox chat at cursor %s to the saved list position",
    async (cursor) => {
      stubViewport(false);
      const user = userEvent.setup();
      const entry: Item = {
        id: "reply:404",
        kind: "reply",
        title: "Missing chat",
        body: "A reservation",
        at: 1000,
        count: 1,
        read: true,
        pending: false,
        session: "404",
        cursor,
        room: null,
        target: null,
        sender: { kind: "bot", id: "1", name: "Research" },
        chat: "Missing chat",
        unread: 0,
        action: null,
      };
      vi.stubGlobal("fetch", (path: string) =>
        path === "/api/inbox"
          ? Promise.resolve(Response.json({ items: [entry] }))
          : Promise.reject(new TypeError("offline")),
      );
      openAt("/chats/inbox");
      const item = await screen.findByRole("button", { name: /Missing chat/u });
      const list = screen.getByRole("region", { name: "Inbox" });
      list.scrollTop = 320;
      await user.click(item);
      expect(list).not.toBeInTheDocument();
      expect(
        screen.getByRole("region", { name: "Message unavailable" }),
      ).toBeVisible();
      expect(screen.queryByRole("log")).toBeNull();
      await user.click(screen.getByRole("button", { name: "Back to Inbox" }));
      expect(screen.getByRole("region", { name: "Inbox" }).scrollTop).toBe(320);
      expect(screen.getByRole("main")).toHaveFocus();
    },
  );

  describe("Inbox in the chat list's place on a wide screen", () => {
    const REPLY: Item = {
      id: "reply:8",
      kind: "reply",
      title: "Plans · Research",
      body: "A reservation",
      at: 2000,
      count: 1,
      read: false,
      pending: false,
      session: "21",
      cursor: "8",
      room: null,
      target: null,
      sender: { kind: "bot", id: "1", name: "Research" },
      chat: "Plans",
      unread: 1,
      action: null,
    };
    const APPROVAL: Item = {
      ...REPLY,
      id: "approval:9",
      kind: "approval",
      title: "General · Research",
      body: "Review the approval request.",
      at: 1000,
      pending: true,
      session: "11",
      cursor: "9",
      target: "5",
      chat: "General",
      action: "/run date",
    };

    /** The engine's feed, which keeps what was read. */
    function serve(items: readonly Item[]) {
      const read = new Set<string>();
      vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
        if (path !== "/api/inbox")
          return Promise.reject(new TypeError("offline"));
        if (typeof init.body === "string") {
          const change = JSON.parse(init.body) as { read: string[] };
          for (const id of change.read) read.add(id);
          return Promise.resolve(Response.json({ ok: true }));
        }
        return Promise.resolve(
          Response.json({
            items: items.map((item) =>
              read.has(item.id) ? { ...item, read: true, unread: 0 } : item,
            ),
          }),
        );
      });
    }

    const EVENTS = [
      { cursor: 8n, sessionId: 21n, kind: "assistant", text: "A reservation" },
      {
        cursor: 9n,
        sessionId: 11n,
        kind: "approval_requested",
        approvalId: 5n,
        text: "/run date",
      },
    ].map((event) => create(EventSchema, { botId: 1n, ...event }));

    const inbox = () => screen.getByRole("region", { name: "Inbox" });
    const row = (name: RegExp) => within(inbox()).getByRole("button", { name });
    const shownList = () => screen.queryByRole("navigation", { name: "Chats" });
    const open = { name: "Open Inbox" };
    const close = { name: "Close Inbox" };

    it("keeps the list beside the chat of an item until the user goes back to the chats", async () => {
      serve([REPLY, APPROVAL]);
      fake.set(makeEngine({ events: EVENTS }));
      const user = userEvent.setup();
      const page = openAt("/chats/12");
      await user.click(screen.getByRole("button", open));
      expect(inbox()).toHaveFocus();
      expect(shownList()).toBeNull();
      expect(screen.queryByRole("log")).toBeNull();
      await user.click(screen.getByRole("button", { name: "Unread only" }));

      const list = inbox();
      list.scrollTop = 40;
      await within(list).findByText("A reservation");
      const reply = row(/Plans/u);
      await user.click(reply);
      expect(address()).toBe("/chats/21/messages/8");
      expect(screen.getByRole("log")).toHaveTextContent("A reservation");
      expect(messageField()).toBeEnabled();
      // Read now, yet still listed while it is open.
      expect(inbox()).toBe(list);
      expect(list.scrollTop).toBe(40);
      expect(reply).toHaveAttribute("aria-current", "true");
      expect(reply).toHaveFocus();
      expect(document.title).toBe("Plans — Croffle");

      page.unmount();
      render(<App />);
      expect(await within(inbox()).findByText("A reservation")).toBeVisible();
      expect(row(/Plans/u)).toHaveAttribute("aria-current", "true");
      expect(screen.getByRole("log")).toHaveTextContent("A reservation");

      await user.click(screen.getByRole("button", close));
      expect(shownList()).toBeVisible();
      expect(address()).toBe("/chats/21/messages/8");
      expect(openRows()).toEqual([chatRow("Research", "Plans")]);
      expect(chatRow("Research", "Plans")).toHaveFocus();
      await travel(-1);
      expect(row(/Plans/u)).toHaveAttribute("aria-current", "true");
      await travel(-1);
      expect(address()).toBe("/chats/inbox");
      expect(
        within(inbox()).queryByRole("button", { current: true }),
      ).toBeNull();
      expect(screen.queryByRole("log")).toBeNull();
    });

    it("slides over the list and off it again, out of use on its way", async () => {
      const slides = stubSlides();
      onTestFinished(() => {
        slides.restore();
      });
      const resize = stubViewport(true);
      serve([REPLY]);
      const user = userEvent.setup();
      openAt("/chats/12");
      const list = explorer().closest<HTMLElement>('[tabindex="-1"]');
      expect(slides.playing()).toEqual([]);
      await user.click(screen.getByRole("button", open));
      const region = inbox();
      expect(region).toHaveFocus();
      expect(slides.playing()).toMatchObject([
        { from: "translate3d(-100%, 0px, 0px)" },
      ]);
      // The list is still to be seen under it, but not in use.
      expect(list).not.toHaveClass("invisible");
      expect(list).toHaveAttribute("data-parked");
      expect(shownList()).toBeNull();
      slides.finish();
      expect(list).toHaveClass("invisible");
      expect(list).toHaveAttribute("data-parked");

      // The bell works during a slide, whichever way that goes.
      await user.click(screen.getByRole("button", close));
      expect(region).toBeInTheDocument();
      expect(region.closest("[aria-hidden=true]")).not.toBeNull();
      expect(shownList()).toBeVisible();
      expect(list).not.toHaveAttribute("data-parked");
      expect(chatRow("Inbox", "General")).toHaveFocus();
      await user.click(screen.getByRole("button", open));
      expect(inbox()).toBe(region);
      expect(region).toHaveFocus();
      await user.click(screen.getByRole("button", close));
      expect(slides.playing()).toHaveLength(1);
      slides.finish();
      expect(region).not.toBeInTheDocument();
      expect(slides.playing()).toEqual([]);
      expect(document.querySelector("[data-edge-back]")).toBeNull();
      expect(list).not.toHaveAttribute("data-parked");

      // Another layout ends it at once.
      await user.click(screen.getByRole("button", open));
      const again = inbox();
      await user.click(screen.getByRole("button", close));
      resize(false);
      expect(slides.playing()).toEqual([]);
      expect(again).not.toBeInTheDocument();
      expect(document.querySelector("[data-edge-back]")).toBeNull();
    });

    it("goes back to the chat from before when nothing was chosen, and searches the chats", async () => {
      serve([REPLY]);
      const user = userEvent.setup();
      openAt("/chats/12");
      await user.click(screen.getByRole("button", open));
      await user.click(screen.getByRole("button", { name: "Back to chats" }));
      expect(address()).toBe("/chats/12");
      expect(chatRow("Inbox", "General")).toHaveFocus();

      await user.click(screen.getByRole("button", open));
      await user.keyboard("{Control>}k{/Control}");
      expect(shownList()).toBeVisible();
      expect(chatSearch()).toHaveFocus();
    });

    it("leaves deciding to the open chat's card, and lets other items be decided in the list", async () => {
      serve([REPLY, APPROVAL]);
      const engine = makeEngine({ events: EVENTS });
      fake.set(engine);
      const user = userEvent.setup();
      openAt("/chats/inbox");
      await within(
        await screen.findByRole("region", { name: "Inbox" }),
      ).findByText("Run command on any online node with the scope");
      const approve = { name: "Approve" };
      expect(within(inbox()).getByRole("button", approve)).toBeEnabled();
      await user.click(row(/Approval/u));
      expect(within(inbox()).queryByRole("button", approve)).toBeNull();
      const chat = within(screen.getByRole("main"));
      expect(chat.getByRole("button", approve)).toBeEnabled();
      await user.click(row(/Plans/u));
      await user.click(within(inbox()).getByRole("button", { name: "Deny" }));
      expect(engine.decide).toHaveBeenCalledExactlyOnceWith(5n, false);
      expect(within(inbox()).getByRole("button", approve)).toBeDisabled();
      expect(address()).toBe("/chats/21/messages/8");
    });

    it("carries the open item and the filter across the layouts", async () => {
      const resize = stubViewport(true);
      serve([REPLY, APPROVAL]);
      fake.set(makeEngine({ events: EVENTS }));
      const user = userEvent.setup();
      openAt("/chats/inbox");
      await user.click(screen.getByRole("button", { name: "Replies" }));
      await user.click(
        await screen.findByRole("button", { name: /Plans.*Research/u }),
      );
      resize(false);
      expect(screen.queryByRole("region", { name: "Inbox" })).toBeNull();
      expect(screen.getByRole("log")).toHaveTextContent("A reservation");
      resize(true);
      expect(row(/Plans/u)).toHaveAttribute("aria-current", "true");
      resize(false);
      await user.click(screen.getByRole("button", { name: "Back to Inbox" }));
      expectCurrentTab("Open Inbox");
      expect(screen.getByRole("button", { name: "Replies" })).toHaveAttribute(
        "aria-pressed",
        "true",
      );
      resize(true);
      expect(inbox()).toBeVisible();
      expect(shownList()).toBeNull();
    });
  });

  it("opens a blocking approval from Chats and keeps it there until resolved, not just read", async () => {
    const user = userEvent.setup();
    const approval: Item = {
      id: "approval:9",
      kind: "approval",
      at: 1000,
      title: "A linked channel",
      body: "A decision is needed",
      session: "0",
      cursor: "8",
      target: "9",
      room: null,
      count: 1,
      pending: true,
      read: false,
      sender: null,
      chat: null,
      unread: 1,
      action: null,
    };
    const reply: Item = {
      ...approval,
      id: "reply:21:10",
      kind: "reply",
      at: 2000,
      title: "Travel plans",
      body: "A reservation",
      session: "21",
      cursor: "10",
      target: null,
      pending: false,
    };
    const writes: unknown[] = [];
    let pending = true;
    vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
      if (path !== "/api/inbox")
        return Promise.reject(new TypeError("offline"));
      if (typeof init.body === "string") {
        writes.push(JSON.parse(init.body));
        return Promise.resolve(Response.json({ ok: true }));
      }
      return Promise.resolve(
        Response.json({
          items: [
            reply,
            {
              ...approval,
              pending,
              read: writes.length > 0,
              unread: writes.length > 0 ? 0 : 1,
            },
          ],
        }),
      );
    });
    const request = create(EventSchema, {
      cursor: 8n,
      sessionId: 0n,
      kind: "approval_requested",
      approvalId: 9n,
      text: "/run date",
    });
    fake.set(makeEngine({ events: [request] }));
    openAt("/chats");
    const shortcut = { name: /^Approval waiting A linked channel/u };
    const button = await screen.findByRole("button", shortcut);
    expect(screen.queryByText("A reservation")).toBeNull();
    expect(writes).toEqual([]);
    await user.click(button);
    const dialog = await screen.findByRole("dialog", {
      name: "Channel approvals",
    });
    expect(within(dialog).getByRole("article")).toHaveTextContent("date");
    expect(writes).toEqual([{ read: [approval.id] }]);

    await travel(-1);
    expect(screen.getByRole("button", shortcut)).toBeVisible();
    pending = false;
    update({
      events: [
        request,
        create(EventSchema, {
          cursor: 11n,
          sessionId: 0n,
          kind: "approval_approved",
          approvalId: 9n,
        }),
      ],
    });
    await waitFor(() => {
      expect(screen.queryByRole("button", shortcut)).toBeNull();
    });
    expect(screen.queryByText("A reservation")).toBeNull();
  });

  it("keeps channel actions off Inbox and opens only the requested approval", async () => {
    const user = userEvent.setup();
    const approval: Item = {
      id: "approval:9",
      kind: "approval",
      at: 1000,
      title: "A linked channel",
      body: "A decision is needed",
      session: "0",
      cursor: "8",
      target: "9",
      room: null,
      count: 1,
      pending: true,
      read: true,
      sender: null,
      chat: null,
      unread: 0,
      action: null,
    };
    vi.stubGlobal("fetch", (path: string) =>
      path === "/api/inbox"
        ? Promise.resolve(Response.json({ items: [approval] }))
        : Promise.reject(new TypeError("offline")),
    );
    const engine = makeEngine({
      events: [8n, 9n].map((cursor) =>
        create(EventSchema, {
          cursor,
          sessionId: 0n,
          kind: "approval_requested",
          approvalId: cursor + 1n,
          text: cursor === 8n ? "/run date" : "/run pwd",
        }),
      ),
    });
    fake.set(engine);
    openAt("/chats/inbox");
    const inbox = await screen.findByRole("region", { name: "Inbox" });
    const item = await within(inbox).findByRole("button", {
      name: /A linked channel/u,
    });
    expect(screen.queryByRole("button", { name: "Approve" })).toBeNull();
    expect(screen.queryByText(/\b(date|pwd)\b/u)).toBeNull();
    const entries = window.history.length;
    await user.click(item);
    const dialog = await screen.findByRole("dialog", {
      name: "Channel approvals",
    });
    const card = within(dialog).getByRole("article");
    expect(card).toHaveFocus();
    expect(card).toHaveTextContent("date");
    expect(dialog).not.toHaveTextContent("pwd");
    expect(address()).toBe("/chats/inbox");
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(item).toBeVisible();
    expect(window.history.length).toBe(entries);
    expect(engine.decide).not.toHaveBeenCalled();
  });

  it("opens its chat once the tree loads, and again after a reload", () => {
    const pushed = vi.spyOn(window.history, "pushState");
    const { bots } = makeEngine();
    const loading = makeEngine({ status: "connecting", bots: [] });
    delete loading.tree;
    fake.set(loading);
    const page = openAt("/chats/16");

    // Neither the bots nor the wait for the tree gives the chat up.
    update({ status: "online", bots });
    expect(screen.getByRole("main")).toHaveTextContent(/^$/u);
    expect(address()).toBe("/chats/16");
    update({ tree: { ...TREE, chats: [...TREE.chats, room(16, 2, "Trip")] } });
    expect(openRows()).toEqual([chatRow("Inbox", "Trip")]);
    expect(address()).toBe("/chats/16");
    expect(messageField()).not.toHaveFocus();

    page.unmount();
    render(<App />);
    expect(openRows()).toEqual([chatRow("Inbox", "Trip")]);
    expect(address()).toBe("/chats/16");
    expect(pushed).not.toHaveBeenCalled();
  });

  // The development server passes queries on to the app.
  it("drops the query of a chat and keeps the fragment", async () => {
    const user = userEvent.setup();
    const pushed = vi.spyOn(window.history, "pushState");
    openAt("/chats/21?chat=11&bots=2&from=mail#design-preview-app");
    // Nothing in the query opens another page.
    expect(openRows()).toEqual([chatRow("Research", "Plans")]);
    expect(address()).toBe("/chats/21#design-preview-app");
    expect(pushed).not.toHaveBeenCalled();

    await user.click(chatRow("Inbox", "General"));
    expect(address()).toBe("/chats/12#design-preview-app");
  });

  it("drops the query of linked Settings, but not the chat behind them", async () => {
    const user = userEvent.setup();
    window.history.replaceState(
      { backgroundChat: "21" },
      "",
      "/settings/devices?from=mail",
    );
    render(<App />);
    const dialog = await screen.findByRole("region", { name: "Settings" });
    expect(address()).toBe("/settings/devices");

    await user.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(address()).toBe("/chats/21");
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
    expect(address()).toBe("/chats/new?bots=1");
    await user.type(messageField(), "for later");

    await travel(-1);
    expect(newChat()).not.toBeInTheDocument();
    expect(openRows()).toEqual([chatRow("Research", "Plans")]);
    await travel(-1);
    expect(openRows()).toEqual([chatRow("Research", "General")]);
    expect(address()).toBe("/chats/11");

    await travel(1);
    expect(openRows()).toEqual([chatRow("Research", "Plans")]);
    expect(messageField()).not.toHaveFocus();
    await travel(1);
    expect(newChat()).toBeInTheDocument();
    expect(openRows()).toEqual([]);
    expect(messageField()).toHaveValue("for later");
    expect(address()).toBe("/chats/new?bots=1");
    expect(pushed).toHaveBeenCalledTimes(2);
  });

  it("keeps in-app Forward available after opening Settings by shortcut and closing it", async () => {
    stubViewport(true);
    const user = userEvent.setup();
    openAt("/chats/21");
    await user.click(chatRow("Inbox", "General"));
    const entries = window.history.length;
    await user.click(screen.getByRole("button", { name: "Go back" }));
    await waitFor(() => {
      expect(address()).toBe("/chats/21");
    });
    expect(screen.getByRole("button", { name: "Go forward" })).toBeEnabled();

    await user.keyboard("{Control>},{/Control}");
    const settings = await screen.findByRole("region", { name: "Settings" });
    await user.click(within(settings).getByRole("button", { name: "Devices" }));
    expect(address()).toBe("/settings/devices");
    await user.keyboard("{Escape}");
    expect(settings).not.toBeInTheDocument();
    expect(address()).toBe("/chats/21");
    expect(window.history.length).toBe(entries);
    await user.click(screen.getByRole("button", { name: "Go forward" }));
    await waitFor(() => {
      expect(address()).toBe("/chats/12");
    });
    expect(screen.queryByRole("region", { name: "Settings" })).toBeNull();
  });

  it("leaves a deleted bot's open group without opening another conversation", async () => {
    const user = userEvent.setup();
    fake.set(makeEngine({ tree: TEAM_TREE }));
    openAt("/chats/12");
    await user.type(messageField(), "kept");
    await user.click(chatRow("Inbox, Research", "Planning"));
    await user.type(messageField(), "only for the group");
    update({
      bots: [{ id: 2, name: "Inbox", sessionId: 12n }],
      tree: { folders: [], chats: [room(12, 2, "General", { activity: 1 })] },
    });
    expect(address()).toBe("/chats");
    expect(openRows()).toEqual([]);
    expect(screen.queryByRole("textbox", { name: "Message" })).toBeNull();
    await user.click(chatRow("Inbox", "General"));
    expect(messageField()).toHaveValue("kept");
  });

  it("opens the new chat over a used one, then names the chat it creates", async () => {
    const user = userEvent.setup();
    const pushed = vi.spyOn(window.history, "pushState");
    const { changeTree, finish } = pendingChange();
    const engine = makeEngine({ changeTree });
    delete engine.tree;
    fake.set(engine);
    openAt("/chats/new");
    expect(address()).toBe("/chats/new");

    update({ tree: TREE });
    expect(newChat()).toBeInTheDocument();
    expect(recipients("Research")).toBeEnabled();
    expect(openRows()).toEqual([]);

    await user.type(messageField(), "hello{Enter}");
    expect(address()).toBe("/chats/new?bots=1");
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
    expect(document.title).toBe("Chats — Croffle");
    expect(screenButton()).not.toBeInTheDocument();
    await travel(-1);
    expect(address()).toBe("/chats/21");
    expect(document.title).toBe("Plans — Croffle");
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

  it("keeps the chat behind Settings through a reload without revisiting the dialog", async () => {
    stubViewport(true);
    const user = userEvent.setup();
    window.history.replaceState(null, "", "/chats/12");
    window.history.pushState(null, "", "/chats/21");
    const page = render(<App />);
    await openDevices(user);
    expect(address()).toBe("/settings/devices");

    page.unmount();
    render(<App />);
    const dialog = await screen.findByRole("region", { name: "Settings" });
    expect(address()).toBe("/settings/devices");
    await user.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(dialog).not.toBeInTheDocument();
    expect(address()).toBe("/chats/21");
    expect(openRows()).toEqual([chatRow("Research", "Plans")]);

    await travel(-1);
    expect(address()).toBe("/chats/12");
    expect(screen.queryByRole("region", { name: "Settings" })).toBeNull();
    await travel(1);
    expect(address()).toBe("/chats/21");
    expect(screen.queryByRole("region", { name: "Settings" })).toBeNull();
  });

  it("closes linked Settings on desktop and shows the chat used last", async () => {
    stubViewport(true);
    const user = userEvent.setup();
    openAt("/settings/general");

    const dialog = await screen.findByRole("region", { name: "Settings" });
    // What stands in behind it never takes the address of the page open.
    expect(address()).toBe("/settings/general");
    await user.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(dialog).not.toBeInTheDocument();
    expect(address()).toBe("/chats/11");
  });

  it("returns from a linked phone page through Settings to the list", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    openAt("/settings/general");
    const settings = await phoneSettings();
    expect(address()).toBe("/settings/general");
    expect(phoneNavigation()).toBeNull();
    await user.click(
      within(settings).getByRole("button", { name: "Back to settings" }),
    );
    expect(address()).toBe("/settings");
    expectCurrentTab("Settings");
    await user.keyboard("{Escape}");
    expect(settings).not.toBeInTheDocument();
    expect(address()).toBe("/chats");
    expectCurrentTab("Chats");
  });

  it("keeps a direct Settings tab in Back and Forward history", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    openAt("/settings");
    await phoneSettings();
    expectCurrentTab("Settings");
    await user.click(phoneButton("Friends"));
    expect(address()).toBe("/chats/people");
    expectCurrentTab("Friends");

    await travel(-1);
    expect(address()).toBe("/settings");
    await phoneSettings();
    expectCurrentTab("Settings");
    await travel(1);
    expect(address()).toBe("/chats/people");
    expectCurrentTab("Friends");
  });

  it("keeps the tab bar with split Settings below the desktop width", async () => {
    stubViewport("tablet");
    const user = userEvent.setup();
    openAt("/settings/devices");
    const pane = within(await phoneSettings());
    expect(pane.getByRole("region", { name: "Devices" })).toBeVisible();
    expect(pane.getByRole("button", { name: "Devices" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    expectCurrentTab("Settings");
    await user.click(phoneButton("Chats"));
    expect(address()).toBe("/chats");
    expectCurrentTab("Chats");
  });

  it.each([
    ["a chat that is gone", "/chats/99"],
    ["an archived chat", "/chats/22"],
    ["a chat in an archived folder", "/chats/23"],
    ["no chat's ID", "/chats/021"],
    ["a page below the new chat", "/chats/new/bots/2"],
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

  /** A folder in the archive, and a chat there by itself or in it. */
  const ARCHIVE_TREE: ChatTree = {
    folders: [{ id: 5, title: "Old", archived: true }],
    chats: [
      ...TREE.chats,
      room(22, 2, "Ideas", { archived: true, activity: 9 }),
      room(23, 2, "Notes", { folderId: 5, activity: 8 }),
    ],
  };

  describe("of a new chat", () => {
    function unavailable() {
      return screen.queryByRole("region", { name: "Bot unavailable" });
    }

    it("opens it to the bots named once the tree loads, and again after a reload", async () => {
      const user = userEvent.setup();
      const pushed = vi.spyOn(window.history, "pushState");
      const { changeTree } = pendingChange();
      const loaded = trioEngine({ changeTree });
      const loading: Engine = { ...loaded, status: "connecting", bots: [] };
      delete loading.tree;
      fake.set(loading);
      const link = "/chats/new?bots=2,3,1";
      const page = openAt(link);
      expect(address()).toBe(link);

      update(loaded);
      expect(recipients("Inbox, Scout, Research")).toBeInTheDocument();
      expect(openRows()).toEqual([]);

      page.unmount();
      render(<App />);
      expect(recipients("Inbox, Scout, Research")).toBeInTheDocument();
      expect(address()).toBe(link);
      expect(pushed).not.toHaveBeenCalled();

      await user.type(messageField(), "hi all{Enter}");
      expect(changeTree).toHaveBeenCalledExactlyOnceWith(
        expect.objectContaining({ bot_id: 2, members: [2, 3, 1] }),
      );
    });

    it.each([
      "?from=mail&bots=2,1&chat=21",
      "?bots=2%2C1",
      "?bots=2%2c1&from=mail",
    ])("keeps only the bots of %s, with plain commas", (query) => {
      const pushed = vi.spyOn(window.history, "pushState");
      openAt(`/chats/new${query}#design-preview-app`);

      expect(recipients("Inbox, Research")).toBeInTheDocument();
      expect(openRows()).toEqual([]);
      expect(address()).toBe("/chats/new?bots=2,1#design-preview-app");
      expect(pushed).not.toHaveBeenCalled();
    });

    it("follows each choice of bots, also Back and Forward, and keeps the text", async () => {
      const user = userEvent.setup();
      const pushed = vi.spyOn(window.history, "pushState");
      const { changeTree } = pendingChange();
      fake.set(makeEngine({ changeTree }));
      openAt("/chats/new");
      expect(address()).toBe("/chats/new?bots=1");
      await user.type(messageField(), "for later");
      expect(pushed).not.toHaveBeenCalled();

      await switchDraftBot(user, "Research", "Inbox");
      expect(address()).toBe("/chats/new?bots=2");
      await user.click(screen.getByRole("button", { name: "Add people" }));
      await user.click(screen.getByRole("checkbox", { name: "Inbox" }));
      await user.click(screen.getByRole("checkbox", { name: "Research" }));
      expect(address()).toBe("/chats/new?bots=2");
      await user.click(screen.getByRole("button", { name: "Write message" }));
      expect(address()).toBe("/chats/new?bots=2,1");
      expect(pushed).toHaveBeenCalledTimes(2);

      await travel(-1);
      await travel(-1);
      expect(address()).toBe("/chats/new?bots=1");
      expect(recipients("Research")).toBeInTheDocument();
      expect(messageField()).toHaveValue("for later");
      await travel(1);
      expect(address()).toBe("/chats/new?bots=2");
      expect(recipients("Inbox")).toBeInTheDocument();
      expect(messageField()).toHaveValue("for later");

      // It goes to the bot shown, not to the ones chosen last.
      await user.click(screen.getByRole("button", { name: "Send message" }));
      expect(changeTree).toHaveBeenCalledExactlyOnceWith(
        expect.objectContaining({ bot_id: 2, members: [] }),
      );
    });

    it("steps through the bots on Tab with the text and caret kept and no entry added", async () => {
      const user = userEvent.setup();
      const { changeTree } = pendingChange();
      fake.set(trioEngine({ changeTree }));
      openAt("/chats/21");
      const composer = messageField();
      composer.focus();
      await user.tab();
      expect(composer).not.toHaveFocus();
      expect(address()).toBe("/chats/21");

      await startNew(user);
      const start = address();
      const field = screen.getByRole<HTMLTextAreaElement>("textbox", {
        name: "Message",
      });
      await user.type(field, "for later");
      field.setSelectionRange(3, 3);
      const pushed = vi.spyOn(window.history, "pushState");

      await user.keyboard("{Tab}");
      const next = address();
      expect(next).not.toBe(start);
      expect(messageField()).toBe(field);
      expect(field).toHaveFocus();
      expect(field).toHaveValue("for later");
      expect(field.selectionStart).toBe(3);
      expect(field.selectionEnd).toBe(3);
      const announced = within(newChat() ?? document.body).getByRole("status");
      expect(recipients(announced.textContent.slice(3))).toBeEnabled();

      await user.keyboard("{Tab}{Tab}");
      expect(address()).toBe(start);
      await user.keyboard("{Shift>}{Tab}{Tab}{/Shift}");
      expect(address()).toBe(next);
      expect(pushed).not.toHaveBeenCalled();

      await user.keyboard("{Enter}");
      expect(changeTree).toHaveBeenCalledExactlyOnceWith(
        expect.objectContaining({
          op: "chat",
          bot_id: Number(next.split("=")[1]),
          members: [],
        }),
      );
      await travel(-1);
      expect(address()).toBe("/chats/21");
    });

    it("keeps the attached image when Tab changes the bot", async () => {
      const user = userEvent.setup();
      fake.set(trioEngine({ uploadImage: vi.fn() }));
      openAt("/chats/new?bots=1");
      const bytes = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1];
      const picture = new File([Uint8Array.from(bytes)], "a.png", {
        type: "image/png",
      });
      const chooser =
        document.querySelector<HTMLInputElement>("input[type=file]");
      await user.upload(chooser ?? document.body, picture);
      const remove = { name: "Remove image 1" };
      await screen.findByRole("button", remove);
      expect(messageField()).toHaveFocus();

      await user.keyboard("{Tab}");
      expect(address()).toBe("/chats/new?bots=2");
      expect(screen.getByRole("button", remove)).toBeEnabled();
    });

    it("names the bots of the group it is started from, or of the draft that waits", async () => {
      const user = userEvent.setup();
      const pushed = vi.spyOn(window.history, "pushState");
      fake.set(trioEngine());
      openAt("/chats/31");

      await startNew(user);
      await startNew(user);
      expect(address()).toBe("/chats/new?bots=2,3,1");
      expect(pushed).toHaveBeenCalledOnce();

      await user.type(messageField(), "for later");
      await user.click(chatRow("Research", "Plans"));
      expect(address()).toBe("/chats/21");
      await startNew(user);
      expect(address()).toBe("/chats/new?bots=2,3,1");
      expect(messageField()).toHaveValue("for later");
    });

    it("stays behind temporary desktop Settings through a reload", async () => {
      stubViewport(true);
      const user = userEvent.setup();
      const link = "/chats/new?bots=2,1";
      window.history.replaceState(null, "", "/chats/12");
      window.history.pushState(null, "", "/chats/new?from=mail&bots=2,1");
      const page = render(<App />);
      expect(address()).toBe(link);
      await openDevices(user);
      expect(address()).toBe("/settings/devices");

      page.unmount();
      render(<App />);
      const dialog = await screen.findByRole("region", { name: "Settings" });
      await user.click(within(dialog).getByRole("button", { name: "Close" }));
      expect(address()).toBe(link);
      expect(recipients("Inbox, Research")).toBeInTheDocument();

      await travel(-1);
      expect(address()).toBe("/chats/12");
      expect(screen.queryByRole("region", { name: "Settings" })).toBeNull();
      await travel(1);
      expect(address()).toBe(link);
      expect(recipients("Inbox, Research")).toBeInTheDocument();
      expect(screen.queryByRole("region", { name: "Settings" })).toBeNull();
    });

    it("holds the bots of a message on its way, then names the chat created", async () => {
      const user = userEvent.setup();
      const { changeTree, finish } = pendingChange();
      const engine = makeEngine({ changeTree });
      fake.set(engine);
      openAt("/chats/new?bots=1");
      await switchDraftBot(user, "Research", "Inbox");
      await user.type(messageField(), "hello{Enter}");

      // The page to another bot never shows the message sent to this one.
      await travel(-1);
      expect(address()).toBe("/chats/new?bots=2");
      expect(recipients("Inbox")).toBeDisabled();

      await finish(
        { ...TREE, chats: [...TREE.chats, room(40, 2, "hello")] },
        40,
      );
      expect(address()).toBe("/chats/40");
      expect(engine.send).toHaveBeenCalledExactlyOnceWith(40n, "hello");
    });

    it("leaves the page alone that Back opened before the chat was created", async () => {
      const user = userEvent.setup();
      const { changeTree, finish } = pendingChange();
      const engine = makeEngine({ changeTree });
      fake.set(engine);
      openAt("/chats/21");
      await startNew(user);
      await user.type(messageField(), "hello{Enter}");

      await travel(-1);
      await finish(
        { ...TREE, chats: [...TREE.chats, room(40, 1, "hello")] },
        40,
      );
      expect(engine.send).toHaveBeenCalledExactlyOnceWith(40n, "hello");
      expect(address()).toBe("/chats/21");
      expect(openRows()).toEqual([chatRow("Research", "Plans")]);

      await travel(1);
      expect(address()).toBe("/chats/new?bots=1");
      expect(messageField()).toHaveValue("");
    });

    it("names a bot created here, unless Back left before it was listed", async () => {
      const user = userEvent.setup();
      const engine = makeEngine();
      fake.set(engine);
      openAt("/chats/21");
      const pushed = vi.spyOn(window.history, "pushState");

      await createBot(user, "New bot", "Scout");
      botCreated(engine, 13n);
      listBots({ id: 3, name: "Scout", sessionId: 13n });
      expect(address()).toBe("/chats/new?bots=3");
      expect(pushed).toHaveBeenCalledOnce();

      await createBot(user, "New bot", "Atlas");
      await travel(-1);
      botCreated(engine, 14n);
      listBots({ id: 4, name: "Atlas", sessionId: 14n });
      expect(address()).toBe("/chats/new?bots=3");
      expect(recipients("Scout")).toBeInTheDocument();

      await travel(-1);
      expect(address()).toBe("/chats/21");
      expect(newChat()).not.toBeInTheDocument();
    });

    it("says so when no bot named exists, and starts one only when asked", async () => {
      const user = userEvent.setup();
      const link = "/chats/new?bots=8,9";
      openAt(link);

      expect(unavailable()).toBeInTheDocument();
      expect(newChat()).not.toBeInTheDocument();
      expect(screen.queryByRole("log")).not.toBeInTheDocument();
      expect(openRows()).toEqual([]);
      expect(address()).toBe(link);

      await user.click(
        screen.getByRole("button", { name: "Choose another bot" }),
      );
      expect(address()).toBe("/chats/new?bots=1");
      expect(recipients("Research")).toBeEnabled();
      await travel(-1);
      expect(unavailable()).toBeInTheDocument();
      expect(address()).toBe(link);
    });

    it("leaves out only the bots that are gone", () => {
      const pushed = vi.spyOn(window.history, "pushState");
      openAt("/chats/new?bots=9,2");

      expect(recipients("Inbox")).toBeEnabled();
      expect(address()).toBe("/chats/new?bots=2");
      expect(pushed).not.toHaveBeenCalled();
    });

    it("keeps a group draft off a different audience after deleting a recipient", async () => {
      const user = userEvent.setup();
      openAt("/chats/new?bots=1,2");
      await user.type(messageField(), "for both");
      await user.click(chatRow("Research", "Plans"));
      update({
        bots: [{ id: 1, name: "Research", sessionId: 11n }],
        tree: {
          folders: [],
          chats: TREE.chats.filter(({ botId }) => botId === 1),
        },
      });
      await startNew(user);
      expect(unavailable()).toBeInTheDocument();
      expect(screen.queryByRole("textbox", { name: "Message" })).toBeNull();
      await user.click(
        screen.getByRole("button", { name: "Choose another bot" }),
      );
      expect(recipients("Research")).toBeEnabled();
      expect(messageField()).toHaveValue("for both");
    });

    it("does not give the deleted last bot's draft to a later first bot", async () => {
      const user = userEvent.setup();
      openAt("/chats/new?bots=1");
      await user.type(messageField(), "only for Research");
      update({ bots: [], tree: { chats: [], folders: [] } });
      expect(
        screen.getByRole("heading", { name: "No bots yet" }),
      ).toBeInTheDocument();
      listBots({ id: 3, name: "Scout", sessionId: 13n });
      expect(recipients("Scout")).toBeEnabled();
      expect(messageField()).toHaveValue("");
    });

    it("never hands the text to another bot by itself once its bot is gone", async () => {
      const user = userEvent.setup();
      openAt("/chats/new?bots=2");
      await user.type(messageField(), "for Inbox");

      update({ bots: [{ id: 1, name: "Research", sessionId: 11n }] });
      expect(unavailable()).toBeInTheDocument();
      expect(address()).toBe("/chats/new?bots=2");

      await user.click(
        screen.getByRole("button", { name: "Choose another bot" }),
      );
      expect(recipients("Research")).toBeEnabled();
      expect(messageField()).toHaveValue("for Inbox");
    });

    it.each([
      ["a bot listed twice", "?bots=2,2"],
      ["two lists", "?bots=2&bots=2,1"],
      ["an empty list", "?bots="],
      ["something other than an ID", "?bots=2,Inbox"],
    ])("starts with the usual bot instead of %s", (_what, query) => {
      const pushed = vi.spyOn(window.history, "pushState");
      openAt(`/chats/new${query}`);

      expect(newChat()).toBeInTheDocument();
      expect(recipients("Research")).toBeEnabled();
      expect(unavailable()).not.toBeInTheDocument();
      expect(openRows()).toEqual([]);
      expect(address()).toBe("/chats/new?bots=1");
      expect(pushed).not.toHaveBeenCalled();
    });
  });

  describe("of a screen", () => {
    function unavailable() {
      return screen.queryByRole("region", { name: "Screen unavailable" });
    }

    it("opens its chat once the tree loads", () => {
      const loading = makeEngine();
      delete loading.tree;
      fake.set(loading);
      openAt("/chats/21/screen/9");
      expect(unavailable()).not.toBeInTheDocument();

      update({ tree: TREE });
      expect(unavailable()).not.toBeInTheDocument();
      expect(openRows()).toEqual([chatRow("Research", "Plans")]);
      expect(address()).toBe("/chats/21/screen/9");
    });

    it.each([
      ["a chat that is gone", "/chats/99/screen/9"],
      ["an archived chat", "/chats/22/browser/default"],
      ["a chat in an archived folder", "/chats/23/browser/9/bots/1"],
    ])("says so for %s and opens no other", async (_what, link) => {
      const user = userEvent.setup();
      update({ tree: ARCHIVE_TREE });
      openAt(link);

      expect(unavailable()).toBeInTheDocument();
      expect(screen.queryByRole("log")).not.toBeInTheDocument();
      expect(screenButton()).not.toBeInTheDocument();
      expect(openRows()).toEqual([]);
      expect(address()).toBe(link);

      await user.click(chatRow("Research", "General"));
      expect(unavailable()).not.toBeInTheDocument();
      expect(address()).toBe("/chats/11");
      await travel(-1);
      expect(unavailable()).toBeInTheDocument();
      expect(address()).toBe(link);
    });

    it("says so on a phone, with the way back to the list", async () => {
      stubViewport(false);
      const user = userEvent.setup();
      openAt("/chats/99/browser/default");

      expect(unavailable()).toBeInTheDocument();
      await user.click(screen.getByRole("button", { name: "Back to chats" }));
      expect(unavailable()).not.toBeInTheDocument();
      expect(address()).toBe("/chats");
    });

    it("closes with its chat once that is gone while open", () => {
      openAt("/chats/21/screen/9");
      update({
        tree: { ...TREE, chats: TREE.chats.filter((chat) => chat.id !== 21) },
      });

      expect(unavailable()).not.toBeInTheDocument();
      expect(openRows()).toEqual([chatRow("Research", "General")]);
      expect(address()).toBe("/chats/11");
    });
  });

  describe("of a message", () => {
    /** No JavaScript number holds this cursor exactly. */
    const CURSOR = 9_007_199_254_740_993n;
    const MESSAGE = `/chats/21/messages/${String(CURSOR)}`;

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

    it("stays behind temporary desktop Settings through a reload", async () => {
      stubViewport(true);
      const user = userEvent.setup();
      window.history.replaceState(null, "", "/chats/12");
      window.history.pushState(null, "", MESSAGE);
      const page = render(<App />);
      const linked = linkedMessages();
      await openDevices(user);
      expect(address()).toBe("/settings/devices");
      expect(linked.current).toEqual({ general: null, plans: CURSOR });

      page.unmount();
      render(<App />);
      const dialog = await screen.findByRole("region", { name: "Settings" });
      expect(linked.current).toEqual({ general: null, plans: CURSOR });
      await user.click(within(dialog).getByRole("button", { name: "Close" }));
      expect(address()).toBe(MESSAGE);
      expect(openRows()).toEqual([chatRow("Research", "Plans")]);

      await travel(-1);
      expect(address()).toBe("/chats/12");
      expect(linked.current).toEqual({ general: null, plans: null });
      expect(screen.queryByRole("region", { name: "Settings" })).toBeNull();
      await travel(1);
      expect(address()).toBe(MESSAGE);
      expect(linked.current).toEqual({ general: null, plans: CURSOR });
      expect(screen.queryByRole("region", { name: "Settings" })).toBeNull();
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

    it.each([
      { id: 22, reason: /this chat is archived/i, kind: "chat", name: "Ideas" },
      {
        id: 23,
        reason: /in an archived folder/i,
        kind: "folder",
        name: "Old",
      },
    ])("offers $kind restore in Settings on a phone", async (item) => {
      const { id, reason, kind, name } = item;
      stubViewport(false);
      const user = userEvent.setup();
      update({ tree: ARCHIVE_TREE });
      openAt(`/chats/${String(id)}/messages/5`);

      expect(unavailable()).toHaveTextContent(reason);
      expect(unavailable()).not.toHaveTextContent(/Ideas|Old|Notes/);
      await user.click(
        screen.getByRole("button", { name: "Open archived chats" }),
      );
      expect(address()).toBe("/settings/archived-chats");
      await user.click(
        await screen.findByRole("button", {
          name: new RegExp(`^${name} (?:Chat|Folder)\\b`, "u"),
        }),
      );
      const restore = await screen.findByRole("button", {
        name: `Restore ${name}`,
      });
      expect(fake.get().changeTree).not.toHaveBeenCalled();
      await user.click(restore);
      expect(fake.get().changeTree).toHaveBeenCalledExactlyOnceWith({
        op: "archive",
        kind,
        id: kind === "folder" ? 5 : id,
        archived: false,
      });
    });

    it.each([
      ["an absent chat", 99],
      ["an unknown bot", 24],
    ])("offers the list without guessing why for %s", async (_what, id) => {
      stubViewport(false);
      const user = userEvent.setup();
      update({
        tree: {
          ...TREE,
          chats: [...TREE.chats, room(24, 7, "Private", { archived: true })],
        },
      });
      openAt(`/chats/${String(id)}/messages/5`);

      expect(unavailable()).toHaveTextContent(/can’t find this chat/i);
      expect(unavailable()).not.toHaveTextContent(/deleted|archived|Private/i);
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

describe("what a bot was allowed to do on this page", () => {
  async function allow(body: unknown) {
    await act(async () => {
      await applyLocal(body);
    });
  }

  /** The action fails with `problem` and leaves the page where it is. */
  async function expectRefused(body: unknown, problem: string) {
    const before = window.location.href;
    await expect(allow(body)).rejects.toThrow(problem);
    expect(window.location.href).toBe(before);
  }

  it("changes how croffle looks here, as the user's own choice", async () => {
    render(<App />);
    await allow({ op: "theme", theme: "dark" });
    expect(document.documentElement).toHaveClass("dark");
    expect(localStorage.getItem("croffle.theme")).toBe("dark");
    // Asked again it stays dark: a choice, not a switch.
    await allow({ op: "theme", theme: "dark" });
    expect(document.documentElement).toHaveClass("dark");

    await allow({ op: "compact_chats", compact: false });
    expect(localStorage.getItem("croffle.compact-chats")).toBe("false");
  });

  it("keeps the list's width within the window, which a narrow one lacks", async () => {
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(1200);
    vi.stubGlobal("ResizeObserver", undefined);
    document.documentElement.style.fontSize = "16px";
    const resize = stubViewport(true);
    render(<App />);
    const divider = screen.getByRole("separator", { name: "Resize bot list" });
    const usual = divider.getAttribute("aria-valuenow");
    await allow({ op: "pane_width", width: 9000 });
    expect(divider).toHaveAttribute(
      "aria-valuenow",
      divider.getAttribute("aria-valuemax"),
    );
    await allow({ op: "pane_width", width: null });
    expect(divider).toHaveAttribute("aria-valuenow", usual);

    resize(false);
    await expectRefused({ op: "pane_width", width: 300 }, "narrow window");
    expect(localStorage.getItem("croffle.pane-widths")).toBeNull();
  });

  it("opens a chat over open Settings, but none that is gone or archived", async () => {
    fake.set(
      makeEngine({
        tree: {
          folders: [],
          chats: [...TREE.chats, room(40, 1, "Old", { archived: true })],
        },
      }),
    );
    render(<App />);
    await allow({ op: "open_settings", page: "bot-settings", id: 2 });
    expect(window.location.pathname).toBe("/settings/bot-settings/2");
    await allow({ op: "open_chat", chat_id: 21, cursor: 900 });
    expect(window.location.pathname).toBe("/chats/21/messages/900");

    await expectRefused({ op: "open_chat", chat_id: 40 }, "archived or gone");
    await expectRefused({ op: "open_chat", chat_id: 41 }, "archived or gone");
  });

  it("opens only pages that Settings has", async () => {
    render(<App />);
    await allow({
      op: "open_settings",
      page: "channels",
      id: "new",
      view: "slack",
    });
    expect(window.location.pathname).toBe("/settings/channels/new/slack");
    await allow({
      op: "open_settings",
      page: "bot-settings",
      id: 2,
      view: "channels",
    });
    expect(window.location.pathname).toBe("/settings/bot-settings/2/channels");
    await expectRefused(
      { op: "open_settings", page: "bot-settings", id: 2, view: "general" },
      "no such page",
    );
    await expectRefused(
      { op: "open_settings", page: "secrets" },
      "no such page",
    );
    await expectRefused(
      { op: "open_settings", page: "bot-settings", id: 99 },
      "bot is gone",
    );
    await allow({ op: "close_settings" });
    expect(window.location.pathname).toBe("/chats/11");
  });

  it("opens only a screen that is there to watch", async () => {
    fake.set(
      makeEngine({
        nodes: [
          { id: 9, scopes: SCREEN, effective: SCREEN, online: true },
          { id: 10, scopes: SCREEN, effective: 0, online: false },
        ],
      }),
    );
    render(<App />);
    await expectRefused(
      { op: "open_screen", chat_id: 21, node_id: 10 },
      "offers no screen",
    );
    await expectRefused({ op: "open_browser", chat_id: 21 }, "not available");
    await allow({ op: "open_screen", chat_id: 21, node_id: 9 });
    expect(window.location.pathname).toBe("/chats/21/screen/9");
  });

  it("opens a node's browser only for a bot that may use the node", async () => {
    const scopes = SCREEN | BROWSER;
    fake.set(
      makeEngine({
        nodes: [
          { id: 9, scopes, effective: scopes, online: true, bot_ids: [] },
        ],
      }),
    );
    render(<App />);
    await expectRefused(
      { op: "open_browser", chat_id: 21, node_id: 9 },
      "may not use that node",
    );
    await allow({ op: "open_screen", chat_id: 21, node_id: 9 });
    expect(window.location.pathname).toBe("/chats/21/screen/9");
  });

  it("opens the browser of a guest only where it has answered", async () => {
    fake.set(makeEngine({ defaultBrowser: true }));
    render(<App />);
    const open = { op: "open_browser", chat_id: 21, bot_id: 2 };
    await expectRefused(open, "not in this chat");
    const said = (cursor: bigint, kind: string, text = "") =>
      create(EventSchema, { cursor, kind, text, sessionId: 21n, botId: 2n });
    update({
      events: [
        said(1n, "user", "@Inbox look"),
        said(2n, "ai_started"),
        said(3n, "assistant", "Done."),
      ],
    });
    await expectRefused({ ...open, chat_id: 11 }, "not in this chat");
    await allow(open);
    expect(window.location.pathname).toBe("/chats/21/browser/default/bots/2");
    expect(await screen.findByLabelText("Screen preview")).toHaveTextContent(
      "Inbox · Default browser",
    );
    // Asked for again, what is open already comes forward.
    expect(
      screen.getByRole("button", { name: "Expand screen" }),
    ).toBeInTheDocument();
    await allow(open);
    expect(
      screen.queryByRole("button", { name: "Expand screen" }),
    ).not.toBeInTheDocument();
    expect(screen.getByLabelText("Screen preview")).toHaveTextContent(
      "Inbox · Default browser",
    );
  });

  it("drafts a new chat without creating or sending anything", async () => {
    const user = userEvent.setup();
    const engine = makeEngine();
    fake.set(engine);
    render(<App />);
    await allow({ op: "new_chat", bot_ids: [2, 1] });
    expect(recipients("Inbox, Research")).toBeInTheDocument();
    await user.type(messageField(), "half a thought");

    // To somebody else, what the user wrote stays.
    await allow({ op: "new_chat", bot_ids: [1] });
    expect(recipients("Research")).toBeInTheDocument();
    expect(messageField()).toHaveValue("half a thought");
    await expectRefused({ op: "new_chat", bot_ids: [1, 99] }, "is gone");
    expect(engine.changeTree).not.toHaveBeenCalled();
    expect(engine.send).not.toHaveBeenCalled();
  });

  it("finds a chat in a closed folder without changing the sidebar on a requested search", async () => {
    fake.set(makeEngine({ tree: TEAM_TREE }));
    render(<App />);
    await allow({ op: "folder", folder_id: 7, open: false });
    await allow({ op: "search_chats", query: "retro" });
    expect(chatSearch()).toHaveValue("retro");
    expect(
      chatResults().getByRole("option", { name: /^Retro/u }),
    ).toBeVisible();
    expect(
      within(explorer()).queryByRole("button", { name: /^Retro,/u }),
    ).toBeNull();
    expect(
      chatResults().queryByRole("option", { name: /^Research/u }),
    ).toBeNull();
    expect(openRows()).toEqual([chatRow("Research", "General")]);
  });

  it("filters the list and folds a folder, showing the list on a phone", async () => {
    stubViewport(false);
    fake.set(makeEngine({ tree: TEAM_TREE }));
    window.history.replaceState(null, "", "/chats/21");
    render(<App />);
    await allow({ op: "folder", folder_id: 7, open: false });
    expect(window.location.pathname).toBe("/chats");
    expect(
      within(explorer()).queryByRole("button", { name: /^Retro,/ }),
    ).not.toBeInTheDocument();
    await allow({ op: "search_chats", query: "retro" });
    expect(
      within(explorer()).getByRole("button", { name: /^Retro,/ }),
    ).toBeInTheDocument();
    await expectRefused({ op: "folder", folder_id: 8, open: true }, "gone");
  });

  it("drafts a message only into an empty field, and never sends it", async () => {
    const user = userEvent.setup();
    const engine = makeEngine();
    fake.set(engine);
    render(<App />);
    // Into the field on screen, and into one opened for it.
    await allow({ op: "draft", chat_id: 11, text: "Shall we ship?" });
    expect(messageField()).toHaveValue("Shall we ship?");
    await user.type(messageField(), " Today");
    await expectRefused({ op: "draft", chat_id: 11, text: "No." }, "was kept");
    expect(messageField()).toHaveValue("Shall we ship? Today");
    await allow({ op: "draft", chat_id: 21, text: "Plan it" });
    expect(window.location.pathname).toBe("/chats/21");
    expect(messageField()).toHaveValue("Plan it");

    await allow({ op: "new_chat", bot_ids: [2] });
    await user.click(chatRow("Research", "General"));
    await allow({ op: "draft", text: "Hello" });
    expect(recipients("Inbox")).toBeInTheDocument();
    expect(messageField()).toHaveValue("Hello");
    expect(engine.changeTree).not.toHaveBeenCalled();
    expect(engine.send).not.toHaveBeenCalled();
  });

  it("drafts no command, not even behind a mention", async () => {
    fake.set(makeEngine({ tree: TEAM_TREE }));
    render(<App />);
    for (const body of [
      { op: "draft", chat_id: 21, text: "  /run rm -r ." },
      { op: "draft", chat_id: 31, text: "@Research /run rm -r ." },
      // To another bot in a one-to-one chat, open or new.
      { op: "draft", chat_id: 21, text: "@Inbox /run rm -r ." },
      { op: "draft", chat_id: 21, text: "@#2 @Research /run rm -r ." },
      { op: "draft", text: "@#2 /run rm -r ." },
    ]) {
      await expectRefused(body, "command");
    }
    await expectRefused(
      { op: "draft", chat_id: 21, text: "safe\u202Etxt" },
      "hidden characters",
    );
  });

  it("asks before it disconnects, over any page", async () => {
    const user = userEvent.setup();
    const engine = makeEngine();
    fake.set(engine);
    render(<App />);
    await allow({ op: "open_settings", page: "devices" });
    await allow({ op: "open_disconnect" });
    const dialog = screen.getByRole("dialog", {
      name: "Disconnect this browser?",
    });
    expect(engine.disconnect).not.toHaveBeenCalled();
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(engine.disconnect).not.toHaveBeenCalled();
    expect(dialog).not.toBeInTheDocument();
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
    expect(screen.getByRole("region", { name: "Settings" })).toBeVisible();
    expect(
      within(list).getByRole("button", { name: "Revoke Unnamed device" }),
    ).toBeInTheDocument();
  });

  it("opens pending nodes from the phone's Settings tab", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    fake.set(makeEngine({ nodes: [{ id: 9, scopes: 0, online: true }] }));
    render(<App />);
    const tab = phoneButton("Settings");
    expect(tab).toHaveAccessibleDescription("1 pending node");
    await user.click(tab);
    const pane = within(await phoneSettings());
    await user.click(pane.getByRole("button", { name: "1 pending node" }));
    expect(window.location.pathname).toBe("/settings/nodes");
    expect(phoneNavigation()).toBeNull();
    await user.click(
      within(pane.getByRole("group", { name: "Unnamed node" })).getByRole(
        "button",
        { expanded: false },
      ),
    );
    expect(pane.getByRole("button", { name: "Review" })).toBeEnabled();
  });

  it("asks before disconnecting from the phone's Settings list", async () => {
    stubViewport(false);
    const user = userEvent.setup();
    render(<App />);
    await user.click(phoneButton("Settings"));
    const settings = await phoneSettings();
    await user.click(
      within(settings).getByRole("button", { name: "Disconnect" }),
    );
    const confirm = screen.getByRole("dialog", {
      name: "Disconnect this browser?",
    });
    expect(fake.get().disconnect).not.toHaveBeenCalled();
    await user.click(
      within(confirm).getByRole("button", { name: "Disconnect" }),
    );
    expect(fake.get().disconnect).toHaveBeenCalledOnce();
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
    expect(signInPage()).toBeVisible();
    expect(screen.queryByRole("textbox")).toBeNull();
  });
});

describe("theme", () => {
  it("starts with the system and goes through light, dark and system", async () => {
    const user = userEvent.setup();
    render(<App />);
    const root = document.documentElement;

    expect(root).not.toHaveClass("dark");
    await user.click(
      screen.getByRole("button", { name: "Theme: System. Switch to Light" }),
    );
    expect(root).not.toHaveClass("dark");
    await user.click(
      screen.getByRole("button", { name: "Theme: Light. Switch to Dark" }),
    );
    expect(root).toHaveClass("dark");

    await user.click(
      screen.getByRole("button", { name: "Theme: Dark. Switch to System" }),
    );
    expect(root).not.toHaveClass("dark");
    expect(localStorage.getItem("croffle.theme")).toBe("system");
  });

  it("keeps the choice once paired and through reloads", async () => {
    const user = userEvent.setup();
    fake.set(makeEngine({ status: "unpaired" }));
    localStorage.setItem("croffle.theme", "light");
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
      screen.getByRole("button", { name: "Theme: Light. Switch to Dark" }),
    );
    expect(root).toHaveClass("dark");

    update({ status: "online" });
    expect(root).toHaveClass("dark");
    expect(
      screen.getByRole("button", { name: "Theme: Dark. Switch to System" }),
    ).toBeInTheDocument();

    reload();
    expect(root).toHaveClass("dark");
    await user.click(
      screen.getByRole("button", { name: "Theme: Dark. Switch to System" }),
    );

    fake.set(makeEngine({ status: "unpaired" }));
    reload();
    expect(root).not.toHaveClass("dark");
    expect(
      screen.getByRole("button", { name: "Theme: System. Switch to Light" }),
    ).toBeInTheDocument();
  });

  it("follows the system when the saved theme is not readable", async () => {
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
      screen.getByRole("button", { name: "Theme: System. Switch to Light" }),
    );
    await user.click(
      screen.getByRole("button", { name: "Theme: Light. Switch to Dark" }),
    );
    expect(root).toHaveClass("dark");
  });
});

describe("a newer client", () => {
  it("warns that a reload clears what is unsent, for as long as anything is", async () => {
    const built = document.createElement("script");
    built.setAttribute("src", "/assets/index-a.js");
    document.head.append(built);
    onTestFinished(() => {
      built.remove();
    });
    vi.stubGlobal("fetch", (path: string) =>
      path === "/"
        ? Promise.resolve(
            new Response('<script src="/assets/index-b.js"></script>', {
              headers: { "Content-Type": "text/html" },
            }),
          )
        : Promise.reject(new TypeError("offline")),
    );
    const user = userEvent.setup();
    const warning = () =>
      screen.queryByText("Reloading clears unsent messages.");
    render(<App />);
    update({ status: "offline" });
    update({ status: "online" });
    expect(await screen.findByText("Croffle was updated")).toBeVisible();
    expect(warning()).toBeNull();

    await user.type(messageField(), "Hi");
    expect(warning()).toBeVisible();
    expect(
      screen.getByRole("button", { name: "Reload" }),
    ).toHaveAccessibleDescription("Reloading clears unsent messages.");
    // The draft stays with its chat.
    await user.click(chatRow("Inbox", "General"));
    expect(messageField()).toHaveValue("");
    expect(warning()).toBeVisible();
    await user.click(chatRow("Research", "General"));
    await user.clear(messageField());
    expect(warning()).toBeNull();

    // A message that did not get through is on this page only, too.
    const failed: PendingSend = {
      id: 1n,
      sessionId: 12n,
      text: "Hello",
      images: [],
      imageCount: 0,
      sentAtMs: 0,
      state: "failed",
      problem: null,
    };
    update({ pending: [failed] });
    expect(warning()).toBeVisible();
    update({ pending: [] });
    expect(warning()).toBeNull();
  });
});
