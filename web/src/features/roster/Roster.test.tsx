import { create } from "@bufbuild/protobuf";
import {
  act,
  cleanup,
  createEvent,
  fireEvent,
  render,
  renderHook,
  screen,
  within,
} from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { createRef, type ComponentProps } from "react";
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  onTestFinished,
  vi,
} from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { haptic } from "../../ios";
import { workspaceAction } from "../../ui";
import type {
  Bot,
  Branches,
  ChatEvent,
  ChatRoom,
  ChatTree,
  Engine,
  TreeChange,
} from "../connection";
import { RequestError } from "../connection/http";
import { useThreads, type SharedThread } from "../people/threads";
import type { Contact, Local } from "../people/types";
import { roomKey } from "./explorer";
import { Roster } from "./Roster";

vi.mock(import("../../ios"), async (importOriginal) => ({
  ...(await importOriginal()),
  haptic: vi.fn(),
}));

type ChangeTree = (
  change: TreeChange,
  ...then: readonly TreeChange[]
) => Promise<number>;

const bots: readonly Bot[] = [
  { id: 1, name: "Scout", sessionId: 10n },
  { id: 2, name: "Ada", sessionId: 20n },
];

function chat(
  id: number,
  title: string,
  extra: Partial<ChatRoom> = {},
): ChatRoom {
  return {
    id,
    botId: 1,
    members: [],
    title,
    folderId: null,
    pinned: false,
    archived: false,
    activity: 1,
    ...extra,
  };
}

const both = { members: [1, 2] } as const;

function thread(id: string, title: string) {
  return {
    id,
    title,
    avatar: "",
    summary: "No messages yet",
    search: title.toLowerCase(),
    pending: false,
    unread: 0,
  };
}

const weekendId = "abcdef0123456789abcdef0123456789";
const clubId = "fedcba9876543210fedcba9876543210";

function sharedRooms(
  threads: readonly SharedThread[] = [
    thread(weekendId, "Weekend"),
    thread(clubId, "Club"),
  ],
) {
  return {
    threads,
    selected: null,
    hasFriends: true,
    admin: false,
    open: vi.fn(),
  };
}

/**
 * Loose: Standup (with both bots), folder Work with Notes, and Trip; Launch
 * plan is pinned; Scout's General was never used, Ada's was.
 */
const tree: ChatTree = {
  chats: [
    chat(10, "General", { activity: 0 }),
    chat(20, "General", { botId: 2, pinned: true }),
    chat(30, "Standup", both),
    chat(31, "Launch plan", { ...both, pinned: true }),
    chat(40, "Notes", { folderId: 5 }),
    chat(41, "Trip", { botId: 2 }),
  ],
  folders: [{ id: 5, title: "Work", archived: false }],
  order: [
    { kind: "chat", id: 31 },
    { kind: "chat", id: 20 },
    { kind: "chat", id: 30 },
    { kind: "folder", id: 5 },
    { kind: "chat", id: 40 },
    { kind: "chat", id: 41 },
    { kind: "chat", id: 10 },
  ],
};

const nested = {
  chats: [
    chat(20, "Pinned", { pinned: true }),
    chat(30, "Standup", { folderId: 5 }),
    chat(40, "Notes", { folderId: 6 }),
    chat(41, "Trip"),
  ],
  folders: [
    ...tree.folders,
    { id: 6, parentId: 5, title: "Projects", archived: false },
  ],
  order: [
    { kind: "folder", id: 5 },
    { kind: "folder", id: 6 },
    { kind: "chat", id: 20 },
    { kind: "chat", id: 30 },
    { kind: "chat", id: 40 },
    { kind: "chat", id: 41 },
  ],
} satisfies ChatTree;

const weekend = { kind: "room", id: 5 } as const;
const club = { kind: "room", id: 30 } as const;
const nestedRooms = {
  ...nested,
  rooms: [
    { id: 30, roomId: clubId, folderId: 6 },
    { id: 5, roomId: weekendId },
  ],
  order: [...nested.order, club, weekend],
} satisfies ChatTree;

function show(
  changeTree: ChangeTree = vi.fn<ChangeTree>(() => Promise.resolve(1)),
  shown: ChatTree = tree,
  known: readonly Bot[] = bots,
  logged: readonly ChatEvent[] = [],
  asking: ReadonlyMap<number, ReadonlySet<number>> = new Map(),
  extra: Pick<
    ComponentProps<typeof Roster>,
    "shared" | "navigationBar" | "optionsBar"
  > = {},
  branches: Branches | null = null,
) {
  const onSelect = vi.fn();
  const onNewChat = vi.fn();
  const refresh = vi.fn();
  const selectedRef = createRef<HTMLButtonElement>();
  const view = (
    now: ChatTree,
    events: readonly ChatEvent[],
    status: Engine["status"] = "online",
    selectedId = 41,
  ) => {
    const engine: Engine = {
      status,
      error: null,
      deviceId: 3n,
      key: "",
      bots: known,
      nodes: [],
      defaultBrowser: false,
      devices: [],
      events,
      pair: vi.fn(),
      disconnect: vi.fn(),
      send: vi.fn(() => true),
      decide: vi.fn(),
      cancel: vi.fn(() => Promise.resolve(true)),
      grant: vi.fn(),
      revoke: vi.fn(),
      createBot: vi.fn(),
      refresh,
      tree: now,
      changeTree,
      branches,
    };
    return (
      <Roster
        engine={engine}
        tree={now}
        selectedId={selectedId}
        asking={asking}
        selectedRef={selectedRef}
        searchRef={createRef<HTMLInputElement>()}
        onSelect={onSelect}
        onSelectMessage={vi.fn()}
        onNewChat={onNewChat}
        onCreateBot={vi.fn()}
        {...extra}
      />
    );
  };
  const { rerender } = render(view(shown, logged));
  return {
    onSelect,
    onNewChat,
    refresh,
    /** What a device sees after an engine update or a change of chat. */
    update: (
      next: ChatTree,
      events = logged,
      status: Engine["status"] = "online",
      selectedId?: number,
    ) => {
      rerender(view(next, events, status, selectedId));
    },
  };
}

/** Where the workspace of a wide screen has room for controls of the list. */
function bar() {
  const element = document.createElement("div");
  document.body.append(element);
  onTestFinished(() => {
    element.remove();
  });
  return element;
}

const row = (name: RegExp | string) => screen.getByRole("button", { name });
/** Of both bots in `tree`, of Scout alone in `nested`. */
const standup = () => row(/^Standup,/u);
const notes = () => row(/^Notes,\s*Scout/u);
const trip = () => row(/^Trip,\s*(?:Ada|Scout)/u);
const work = () => row("Work");

/** The row keys of a list, those of its folders' chats included. */
const keysOf = (list: string) =>
  Array.from(
    screen
      .getByRole("list", { name: list })
      .querySelectorAll<HTMLElement>("[data-tree-row]"),
    (each) => each.dataset["treeRow"],
  );

async function menuOf(user: UserEvent, title: string) {
  await user.click(row(`Actions for ${title}`));
  return within(screen.getByRole("menu", { name: "Quick actions" }));
}

const labelsOf = (menu: Awaited<ReturnType<typeof menuOf>>) =>
  menu.getAllByRole("menuitem").map(({ textContent }) => textContent);
/** What the menu of an unpinned chat has where there is a folder. */
const ROW_MENU = ["Rename", "Move to folder", "Pin", "Hide", "Archive"];

describe("a question that waits", () => {
  it("shows on its chat, and on the folder that hides it", async () => {
    const user = userEvent.setup();
    show(undefined, tree, bots, [], new Map([[40, new Set([1])]]));
    expect(notes()).toHaveAccessibleName(/Needs your answer/u);
    expect(trip()).not.toHaveAccessibleName(/Needs your answer/u);

    await user.click(work());
    expect(row(/^Work/u)).toHaveAccessibleName(/Needs your answer/u);
  });
});

describe("forks", () => {
  const forked: ChatTree = {
    ...tree,
    chats: [
      ...tree.chats.map((each) =>
        each.id === 31 ? { ...each, connected: true as const } : each,
      ),
      chat(50, "Trip by train", {
        botId: 2,
        fork: { chatId: 41, cursor: 1n, end: 2n },
      }),
    ],
    order: [{ kind: "chat", id: 50 }, ...(tree.order ?? [])],
  };

  it("stand under their source, also as it moves, and say what they are", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    show(changeTree, forked);
    expect(keysOf("Open chats")).toEqual([
      "c:30",
      "f:5",
      "c:40",
      "c:41",
      "c:50",
    ]);
    expect(row(/^Trip by train/u)).toHaveAccessibleName(
      /^Trip by train,\s*Fork,\s*Ada$/u,
    );
    // Its own place is under its source, whose next neighbor is the folder.
    row(/^Trip by train/u).focus();
    await user.keyboard("{Alt>}{ArrowUp}{/Alt}");
    expect(changeTree).not.toHaveBeenCalled();
    trip().focus();
    await user.keyboard("{Alt>}{ArrowUp}{/Alt}");
    expect(changeTree).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({ id: 41, target_kind: "folder", target_id: 5 }),
    );
  });

  it("are left to the menu of the chat's name", async () => {
    const user = userEvent.setup();
    show(
      undefined,
      forked,
      bots,
      [],
      new Map(),
      {},
      { fork: vi.fn(), rewind: vi.fn(), restore: vi.fn() },
    );
    expect(labelsOf(await menuOf(user, "Trip"))).toEqual(ROW_MENU);
  });
});

describe("Roster", () => {
  it("lists the chats of every bot side by side, each once", () => {
    show();

    expect(keysOf("Pinned chats")).toEqual(["c:31", "c:20"]);
    expect(keysOf("Open chats")).toEqual(["c:30", "f:5", "c:40", "c:41"]);
    // A group and a direct chat go by their titles, then their bots.
    expect(standup()).toHaveAccessibleName(/^Standup,\s*Scout, Ada$/u);
    expect(trip()).toHaveAccessibleName(/^Trip,\s*Ada$/u);
    expect(trip()).toHaveAttribute("aria-current", "true");
    expect(work()).not.toHaveTextContent(/\d/u);
    expect(work()).not.toHaveAccessibleDescription();
    // Bots are no rows of their own, nor is a primary chat nobody used.
    expect(screen.queryByRole("button", { name: "Scout" })).toBeNull();
  });

  it("calls a chat still titled General by its bot, also as it is moved and archived", async () => {
    const user = userEvent.setup();
    show();
    const ada = row("Ada");
    expect(ada).toHaveAttribute("data-tree-row", "c:20");
    expect(screen.queryByText("General")).toBeNull();

    ada.focus();
    await user.keyboard("{Control>}x{/Control}");
    expect(screen.getByText(/^Cut Ada\./u)).toBeInTheDocument();
    await user.keyboard("{Escape}");
    fireEvent.pointerDown(ada, {
      pointerType: "mouse",
      isPrimary: true,
      button: 0,
      buttons: 1,
      pointerId: 1,
    });
    fireEvent.pointerMove(document, { pointerId: 1, buttons: 1, clientY: 20 });
    expect(document.querySelector("[data-lifted]")).toHaveTextContent(/^Ada/u);
    fireEvent.pointerUp(document, { pointerId: 1, clientY: 20 });

    await user.click(row("Archive Ada"));
    expect(await screen.findByText("Archived Ada")).toBeInTheDocument();
  });

  it("goes through shared rooms with the chats, and to one with unread messages", async () => {
    const user = userEvent.setup();
    const shared = sharedRooms([
      thread(weekendId, "Weekend"),
      { ...thread(clubId, "Club"), unread: 2 },
    ]);
    // Pinned, then Work with Projects (Notes, Club) and Standup, Trip, Weekend.
    const { onSelect } = show(undefined, nestedRooms, bots, [], undefined, {
      shared,
    });
    expect(keysOf("Open chats").slice(-2)).toEqual(["c:41", "room:5"]);
    await user.keyboard("{Alt>}{ArrowDown}{/Alt}");
    expect(shared.open).toHaveBeenLastCalledWith(weekendId, true);

    await user.click(work());
    await user.keyboard("{Alt>}{Shift>}{ArrowDown}{/Shift}{/Alt}");
    expect(shared.open).toHaveBeenLastCalledWith(clubId, true);
    // By number, past the closed folder.
    await user.keyboard("{Alt>}13{/Alt}");
    expect(onSelect).toHaveBeenCalledExactlyOnceWith(20, true);
    expect(shared.open).toHaveBeenLastCalledWith(weekendId, true);
    expect(shared.open).toHaveBeenCalledTimes(3);
  });

  it("opens a chat from its row and asks for a draft from New chat, creating nothing", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>();
    const { onSelect, onNewChat } = show(changeTree);

    await user.click(standup());
    expect(onSelect).toHaveBeenCalledExactlyOnceWith(30, true);
    await user.click(row("New chat"));
    expect(onNewChat).toHaveBeenCalledOnce();
    expect(changeTree).not.toHaveBeenCalled();
  });

  it("asks for a draft by shortcut only while New chat can be pressed", async () => {
    const user = userEvent.setup();
    const { onNewChat } = show();
    await user.keyboard("{Control>}n{/Control}");
    expect(onNewChat).toHaveBeenCalledOnce();
    await user.keyboard("{Control>}{Shift>}O{/Shift}{/Control}");
    expect(onNewChat).toHaveBeenCalledTimes(2);
    cleanup();

    const without = show(undefined, { chats: [], folders: [] }, []);
    expect(row("New chat")).toBeDisabled();
    await user.keyboard("{Control>}n{Shift>}O{/Shift}{/Control}");
    expect(without.onNewChat).not.toHaveBeenCalled();
    expect(onNewChat).toHaveBeenCalledTimes(2);
  });

  it("shows a newly polled room while waiting for its place, refreshing only once", () => {
    const { update, refresh } = show(undefined, nested, bots, [], new Map(), {
      shared: sharedRooms([thread(weekendId, "Weekend")]),
    });
    expect(keysOf("Pinned chats")).toEqual(["c:20"]);
    expect(keysOf("Open chats")).toEqual([
      "f:5",
      "f:6",
      "c:40",
      "c:30",
      `shared:${weekendId}`,
      "c:41",
    ]);

    expect(refresh).toHaveBeenCalledOnce();
    update({ ...nested });
    expect(refresh).toHaveBeenCalledOnce();

    update({
      ...nested,
      rooms: [{ id: 5, roomId: weekendId }],
      order: [
        { kind: "chat", id: 41 },
        { kind: "room", id: 5 },
        { kind: "chat", id: 30 },
        { kind: "folder", id: 5 },
        { kind: "folder", id: 6 },
        { kind: "chat", id: 20 },
        { kind: "chat", id: 40 },
      ],
    });
    expect(refresh).toHaveBeenCalledOnce();
    expect(keysOf("Open chats")).toEqual([
      "c:41",
      roomKey(5),
      "f:5",
      "c:30",
      "f:6",
      "c:40",
    ]);
  });

  it("hides a filed room from Chats and search until its ancestor is restored", async () => {
    const user = userEvent.setup();
    const archived = {
      ...nestedRooms,
      folders: nestedRooms.folders.map((folder) => ({
        ...folder,
        archived: folder.id === 5,
      })),
    };
    const { update, refresh } = show(undefined, archived, bots, [], new Map(), {
      shared: sharedRooms(),
    });
    expect(keysOf("Open chats")).toEqual(["c:41", roomKey(5)]);
    expect(refresh).not.toHaveBeenCalled();

    const search = screen.getByRole("searchbox", { name: "Search chats" });
    await user.type(search, "club");
    expect(screen.getByText("No matching chats")).toBeVisible();
    update(nestedRooms);
    expect(row("Club")).toBeVisible();
    await user.clear(search);
    expect(
      screen.getByRole("group", { name: "Projects contents" }),
    ).toContainElement(row("Club"));
    expect(refresh).not.toHaveBeenCalled();
  });

  it("counts a nested room once on each collapsed folder, not a loose room", async () => {
    const user = userEvent.setup();
    show(undefined, nestedRooms, bots, [], new Map(), {
      shared: sharedRooms([
        { ...thread(weekendId, "Weekend"), unread: 8 },
        { ...thread(clubId, "Club"), unread: 3 },
      ]),
    });
    await user.click(row("Projects"));
    expect(row("Projects")).toHaveAccessibleDescription("3 unread");
    expect(work()).toHaveAccessibleDescription("3 unread");
    await user.click(work());
    expect(work()).toHaveAttribute("aria-expanded", "false");
    expect(within(work()).getByText("3")).toBeVisible();
  });

  it("navigates nested folders and reveals the whole path to an opened chat", async () => {
    const user = userEvent.setup();
    const { update } = show(
      undefined,
      nested,
      bots,
      [],
      new Map([[40, new Set([1])]]),
    );
    notes().focus();
    await user.keyboard("{ArrowLeft}");
    expect(row("Projects")).toHaveFocus();
    await user.keyboard("{ArrowLeft}{ArrowLeft}");
    expect(work()).toHaveFocus();
    await user.keyboard("{ArrowLeft}");
    expect(row(/^Work/u)).toHaveAccessibleName(/Needs your answer/u);
    expect(keysOf("Open chats")).toEqual(["f:5", "c:41"]);

    update(nested, [], "online", 40);
    const outer = screen.getByRole("group", { name: "Work contents" });
    const inner = within(outer).getByRole("group", {
      name: "Projects contents",
    });
    expect(inner).toContainElement(notes());
    expect(notes()).toHaveAttribute("aria-current", "true");
  });

  it("collapses and expands a folder by click and arrow keys", async () => {
    const user = userEvent.setup();
    show();

    await user.click(work());
    expect(work()).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByRole("button", { name: /^Notes,/u })).toBeNull();
    await user.keyboard("{ArrowRight}{ArrowDown}");
    expect(notes()).toHaveFocus();
    await user.keyboard("{ArrowLeft}");
    expect(work()).toHaveFocus();
  });

  /** `nested` with each folder closed as given, on every device. */
  const folded = (outer: boolean, inner: boolean): ChatTree => ({
    ...nested,
    folders: nested.folders.map((folder, at) => ({
      ...folder,
      closed: at === 0 ? outer : inner,
    })),
  });
  const openness = (name: string) => row(name).getAttribute("aria-expanded");

  it("closes a folder on all devices, and shows what another one did", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(5));
    const { update } = show(changeTree, folded(false, true));
    expect(openness("Work")).toBe("true");
    expect(openness("Projects")).toBe("false");

    await user.click(work());
    expect(changeTree.mock.calls).toEqual([
      [{ op: "fold", id: 5, closed: true }],
    ]);
    update(folded(true, true));
    expect(openness("Work")).toBe("false");
    await user.keyboard("{ArrowRight}");
    expect(changeTree).toHaveBeenLastCalledWith({
      op: "fold",
      id: 5,
      closed: false,
    });

    update(folded(false, false));
    expect(openness("Work")).toBe("true");
    expect(openness("Projects")).toBe("true");
  });

  it("opens folders around an opened chat here alone, until another device opens them", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(5));
    const { update } = show(changeTree, folded(true, true));
    update(folded(true, true), [], "online", 40);
    expect(notes()).toBeVisible();
    expect(changeTree).not.toHaveBeenCalled();

    // The account has it closed already.
    await user.click(row("Projects"));
    expect(openness("Projects")).toBe("false");
    expect(changeTree).not.toHaveBeenCalled();

    update(folded(false, true), [], "online", 40);
    expect(openness("Work")).toBe("true");
    update(folded(true, true), [], "online", 40);
    expect(openness("Work")).toBe("false");
  });

  it("leaves a folder around the chat the page starts with closed", () => {
    const { update } = show(undefined, { chats: [], folders: [] });
    update(folded(true, false));
    expect(openness("Work")).toBe("false");
    cleanup();
    show(undefined, {
      ...folded(true, false),
      chats: nested.chats.map((each) =>
        each.id === 41 ? { ...each, folderId: 5 } : each,
      ),
    });
    expect(openness("Work")).toBe("false");
    expect(work()).toHaveAccessibleDescription("Holds the open chat");
  });

  it("closes a folder on this device alone while offline", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(5));
    const { update } = show(changeTree, folded(false, false));
    update(folded(false, false), [], "offline");
    await user.click(work());
    expect(openness("Work")).toBe("false");
    expect(changeTree).not.toHaveBeenCalled();
  });

  it("says which closed folder holds the open chat, down to the innermost shown", async () => {
    const user = userEvent.setup();
    const { update } = show(undefined, nested);
    const holds = "Holds the open chat";
    await user.click(row("Projects"));
    expect(row("Projects")).not.toHaveAccessibleDescription();
    update(nested, [], "online", 40);
    expect(row("Projects")).toHaveAttribute("aria-expanded", "true");
    expect(row("Projects")).not.toHaveAccessibleDescription();
    await user.click(row("Projects"));
    expect(row("Projects")).toHaveAccessibleDescription(holds);
    expect(work()).not.toHaveAccessibleDescription();
    await user.click(work());
    expect(work()).toHaveAccessibleDescription(holds);
  });

  it("finds chats by recipient and names their folder", async () => {
    const user = userEvent.setup();
    show();

    await user.type(
      screen.getByRole("searchbox", { name: "Search chats" }),
      "scout",
    );
    expect(keysOf("Search results")).toEqual(["r:40", "r:31", "r:30"]);
    expect(notes()).toHaveAccessibleDescription("No messages yet. In Work");
  });

  it("never matches another engine's member IDs to local photos or handles", async () => {
    const user = userEvent.setup();
    const profile = { id: "me", name: "Jo" };
    const friends: Contact[] = ["Kai", "Ari"].map((name) => ({
      id: name,
      name,
      username: `${name.toLowerCase()}_here`,
      avatar: `data:image/png;base64,${btoa(name)}`,
      status: "",
      relation: "friend",
      bots: [],
      sharing: [],
    }));
    const room = (id: string, local: boolean): Local => ({
      local,
      me: profile.id,
      bot_id: null,
      revision: 1,
      room: {
        id,
        title: local ? "Weekend" : "Visitors",
        host: "Kai",
        status: "active",
        members: [profile, ...friends].map(({ id, name }) => ({
          id,
          name,
          bot: null,
          allow_bots: false,
        })),
        messages: [],
      },
    });
    const people = {
      profile,
      rooms: [room("local", true), room("remote", false)],
      pending: [],
    };
    const { result } = renderHook(() => useThreads(people, friends, null));
    show(undefined, { chats: [], folders: [] }, [], [], new Map(), {
      shared: {
        threads: result.current,
        selected: null,
        hasFriends: true,
        admin: false,
        open: vi.fn(),
      },
    });

    const photos = within(row("Weekend")).getAllByAltText("");
    expect(photos.map((image) => image.getAttribute("src"))).toEqual(
      friends.map((friend) => friend.avatar),
    );
    expect(within(row("Visitors")).queryByAltText("")).toBeNull();
    await user.type(
      screen.getByRole("searchbox", { name: "Search chats" }),
      "@ari_here",
    );
    expect(row("Weekend")).toBeVisible();
    expect(screen.queryByRole("button", { name: "Visitors" })).toBeNull();
  });

  it("says whom a titled shared chat is with, on one line and on two", async () => {
    const user = userEvent.setup();
    show(undefined, { chats: [], folders: [] }, [], [], new Map(), {
      shared: sharedRooms([{ ...thread(weekendId, "Weekend"), aside: "Kai" }]),
    });
    expect(row(/^Weekend,/u)).toHaveAccessibleName(/^Weekend,\s*Kai$/u);
    await user.click(row("Chat list options"));
    await user.click(screen.getByRole("switch", { name: "Compact Mode" }));
    onTestFinished(() => {
      localStorage.clear();
    });
    expect(row(/^Weekend,/u)).toHaveAccessibleName(/^Weekend,\s*Kai$/u);
    expect(row(/^Weekend,/u)).toHaveAccessibleDescription("No messages yet");
  });

  describe("a room among the chats", () => {
    const local = (behind: readonly string[]): Local => ({
      local: true,
      me: "lea",
      bot_id: null,
      revision: 1,
      room: {
        id: weekendId,
        title: "Weekend",
        host: "kai",
        status: "active",
        members: [
          { id: "lea", name: "Lea", bot: null, allow_bots: false },
          { id: "kai", name: "Kai", bot: null, allow_bots: false },
        ],
        messages: [],
      },
      log: {
        session: 60,
        last: 1,
        reads: new Map(),
        can: new Set(behind.length === 0 ? (["room_log"] as const) : []),
        behind,
        pending: [],
      },
    });
    const list = (behind: readonly string[] = []) => {
      const rename = vi.fn(() => Promise.resolve());
      const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(60));
      const shown = show(
        changeTree,
        {
          chats: [chat(60, "Weekend", { botId: 0, room: weekendId })],
          folders: [],
          // Older placements may still be there.
          rooms: [{ id: 5, roomId: weekendId }],
        },
        bots,
        [],
        new Map(),
        {
          shared: {
            ...sharedRooms([
              {
                ...thread(weekendId, "Weekend"),
                aside: "Kai",
                search: "weekend\nkai",
                log: local(behind),
              },
            ]),
            rename,
          },
        },
      );
      return { ...shown, rename, changeTree };
    };

    it("has one row, with the actions of any chat but for its bots", async () => {
      const user = userEvent.setup();
      const { onSelect, changeTree } = list();
      await user.click(row(/^Weekend,\s*Kai/u));
      expect(onSelect).toHaveBeenCalledExactlyOnceWith(60, true);
      const menu = await menuOf(user, "Weekend");
      expect(labelsOf(menu)).toEqual(["Rename", "Pin", "Hide", "Archive"]);
      await user.click(menu.getByRole("menuitem", { name: "Pin" }));
      expect(changeTree).toHaveBeenCalledExactlyOnceWith({
        op: "pin",
        id: 60,
        pinned: true,
      });
    });

    it("is found by who is in it", async () => {
      const user = userEvent.setup();
      list();
      await user.type(
        screen.getByRole("searchbox", { name: "Search chats" }),
        "kai",
      );
      expect(row(/^Weekend/u)).toBeVisible();
    });

    it("gets its name for everyone, not in the tree", async () => {
      const user = userEvent.setup();
      const { rename, changeTree } = list();
      const menu = await menuOf(user, "Weekend");
      await user.click(menu.getByRole("menuitem", { name: "Rename" }));
      const field = screen.getByRole("textbox");
      await user.clear(field);
      await user.type(field, "Trip{Enter}");
      expect(rename).toHaveBeenCalledExactlyOnceWith(weekendId, "Trip");
      expect(changeTree).not.toHaveBeenCalled();
    });

    it("says who must update before it can be renamed", async () => {
      const user = userEvent.setup();
      const { rename } = list(["kai"]);
      const menu = await menuOf(user, "Weekend");
      await user.click(menu.getByRole("menuitem", { name: "Rename" }));
      expect(
        screen.getByText(/The Croffle server of Kai needs an update first/u),
      ).toBeVisible();
      expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
      expect(rename).not.toHaveBeenCalled();
    });
  });

  it("moves a chat to the folder chosen from its actions, and out again", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(30));
    const nestedTree = {
      ...tree,
      folders: [
        ...tree.folders,
        { id: 7, parentId: 5, title: "Plans", archived: false },
      ],
    };
    show(changeTree, nestedTree);
    const choose = async (title: string, place: string) => {
      const menu = await menuOf(user, title);
      await user.click(menu.getByRole("menuitem", { name: "Move to folder" }));
      const dialog = within(screen.getByRole("dialog"));
      const places = dialog
        .getAllByRole("listitem")
        .map(({ textContent }) => textContent);
      expect(places).toEqual(["Outside folders", "Work", "Work / Plans"]);
      await user.click(dialog.getByRole("button", { name: place }));
      expect(screen.queryByRole("dialog")).toBeNull();
    };
    await choose("Trip", "Work / Plans");
    expect(changeTree).toHaveBeenLastCalledWith({
      op: "move",
      kind: "chat",
      id: 41,
      folder_id: 7,
    });
    await choose("Notes", "Outside folders");
    expect(changeTree).toHaveBeenLastCalledWith({
      op: "move",
      kind: "chat",
      id: 40,
      folder_id: null,
    });
    const menu = await menuOf(user, "Notes");
    await user.click(menu.getByRole("menuitem", { name: "Move to folder" }));
    expect(screen.getByRole("button", { name: "Work" })).toBeDisabled();
  });

  it("starts a chat, renames, organizes and archives from a folder's actions", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    const { onNewChat } = show(changeTree);
    const menu = await menuOf(user, "Work");
    expect(labelsOf(menu)).toEqual([
      "New chat",
      "Rename",
      "Organize",
      "Archive",
    ]);
    await user.click(menu.getByRole("menuitem", { name: "New chat" }));
    expect(onNewChat).toHaveBeenCalledOnce();
    await user.click(
      (await menuOf(user, "Work")).getByRole("menuitem", { name: "Organize" }),
    );
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({ op: "organize" });
  });

  it("pins from the row's actions", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(30));
    show(changeTree);

    const menu = await menuOf(user, "Standup");
    expect(labelsOf(menu)).toEqual(ROW_MENU);
    await user.click(menu.getByRole("menuitem", { name: "Pin" }));
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({
      op: "pin",
      id: 30,
      pinned: true,
    });
  });
});

describe("Roster Compact Mode", () => {
  const ENTRY = "croffle.compact-chats";
  const options = () => row("Chat list options");
  const compactMode = () =>
    screen.getByRole("switch", { name: "Compact Mode" });
  const search = () => screen.getByRole("searchbox", { name: "Search chats" });
  const reply = (cursor: number, text: string, sessionId = 30n): ChatEvent =>
    create(EventSchema, {
      cursor: BigInt(cursor),
      kind: "assistant",
      botId: 1n,
      sessionId,
      text,
    });

  afterEach(() => {
    localStorage.clear();
  });

  it.each([
    ["phone", false],
    ["desktop", true],
  ] as const)(
    "shows previews by default on a %s and remembers a choice on any screen",
    async (_, wide) => {
      const user = userEvent.setup();
      const log = [reply(1, "Dinner at seven")];
      const described = "Scout: Dinner at seven. With Scout, Ada";
      const open = (desktop: boolean) =>
        show(undefined, tree, bots, log, undefined, {
          navigationBar: desktop ? bar() : undefined,
          optionsBar: desktop ? bar() : undefined,
        });
      const expectCompact = (compact: boolean) => {
        const preview = within(standup()).queryByText(/Dinner at seven/u);
        if (compact) expect(preview).toBeNull();
        else expect(preview).toBeVisible();
        expect(standup()).toHaveAccessibleDescription(described);
      };

      open(wide);
      expectCompact(false);
      await user.click(options());
      expect(compactMode()).not.toBeChecked();
      expect(localStorage.length).toBe(0);
      await user.click(compactMode());
      expectCompact(true);
      expect(compactMode()).toBeChecked();
      expect(Object.entries(localStorage)).toEqual([[ENTRY, "true"]]);
      cleanup();

      open(!wide);
      expectCompact(true);
    },
  );

  it("switches for this page load when storage is refused", async () => {
    for (const method of ["getItem", "setItem", "removeItem"] as const) {
      vi.spyOn(Storage.prototype, method).mockImplementation(() => {
        throw new DOMException("denied", "SecurityError");
      });
    }
    const user = userEvent.setup();
    show();

    await user.click(options());
    expect(compactMode()).not.toBeChecked();
    await user.click(compactMode());
    expect(compactMode()).toBeChecked();
    await user.click(compactMode());
    expect(compactMode()).not.toBeChecked();
  });

  it("is worked from the keyboard and closes back to its button", async () => {
    const user = userEvent.setup();
    show();

    options().focus();
    expect(options()).toHaveFocus();
    expect(options()).toHaveAttribute("aria-expanded", "false");
    await user.keyboard("{Enter}{ArrowDown}");
    expect(compactMode()).toHaveFocus();
    await user.keyboard(" ");
    expect(compactMode()).toBeChecked();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("switch")).toBeNull();
    expect(options()).toHaveFocus();

    // A press elsewhere closes it too, and the focus goes where it went.
    await user.click(options());
    await user.click(search());
    expect(screen.queryByRole("switch")).toBeNull();
    expect(search()).toHaveFocus();
  });

  it("counts new messages either way, but none of the chat being read", async () => {
    const user = userEvent.setup();
    const past = reply(1, "Earlier");
    const { update } = show(undefined, tree, bots, [past]);
    expect(standup()).not.toHaveAccessibleDescription(/unread/u);

    update(tree, [past, reply(2, "Later"), reply(3, "Read at once", 41n)]);
    expect(standup()).toHaveAccessibleDescription(/^1 unread\./u);
    expect(within(standup()).getByText("1")).toBeInTheDocument();
    expect(trip()).not.toHaveAccessibleDescription(/unread/u);

    await user.click(options());
    await user.click(compactMode());
    expect(standup()).toHaveAccessibleDescription(/^1 unread\./u);
    expect(within(standup()).getByText("1")).toBeInTheDocument();
  });

  it("totals unread messages only in chats listed in the folder, open or closed", async () => {
    const user = userEvent.setup();
    const shown: ChatTree = {
      chats: [
        chat(50, "Notes", { folderId: 5 }),
        chat(51, "Pinned", { folderId: 5, pinned: true }),
        chat(52, "Archived", { folderId: 5, archived: true }),
        chat(53, "Plans", { folderId: 51 }),
      ],
      // The subfolder and pinned chat share an ID, not an unread count.
      folders: [
        ...tree.folders,
        { id: 51, parentId: 5, title: "Projects", archived: false },
      ],
    };
    const { update } = show(undefined, shown);
    const log = [
      reply(1, "First", 50n),
      reply(2, "Second", 50n),
      reply(3, "Pinned separately", 51n),
      reply(4, "Archived", 52n),
      reply(5, "Tomorrow", 53n),
    ];
    update(shown, log);
    expect(within(work()).getByText("3")).toBeVisible();
    expect(work()).toHaveAccessibleDescription("3 unread");
    expect(row("Projects")).toHaveAccessibleDescription("1 unread");

    await user.click(work());
    expect(work()).toHaveAttribute("aria-expanded", "false");
    const more = [
      ...log,
      ...Array.from({ length: 97 }, (_, i) => reply(i + 6, "Later", 53n)),
    ];
    update(shown, more);
    expect(within(work()).getByText("99+")).toBeVisible();
    expect(work()).toHaveAccessibleDescription("100 unread");

    await user.click(options());
    await user.click(compactMode());
    await user.keyboard("{Escape}");
    await user.click(work());
    expect(work()).toHaveAttribute("aria-expanded", "true");
    expect(within(work()).getByText("99+")).toBeVisible();
    expect(work()).toHaveAccessibleDescription("100 unread");

    update(shown, more, "online", 50);
    expect(within(work()).getByText("98")).toBeVisible();
    expect(work()).toHaveAccessibleDescription("98 unread");
    update(shown, more, "online", 53);
    expect(work()).not.toHaveTextContent(/\d/u);
    expect(work()).not.toHaveAccessibleDescription();
  });

  it("keeps the search and its results while it is switched", async () => {
    const user = userEvent.setup();
    show();

    await user.type(search(), "scout");
    const found = keysOf("Search results");
    await user.click(options());
    await user.click(compactMode());
    expect(search()).toHaveValue("scout");
    expect(keysOf("Search results")).toEqual(found);
    expect(notes()).toHaveAccessibleDescription("No messages yet. In Work");
  });
});

describe("Roster hiding", () => {
  it("hides from the row's actions, and undoes it", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(30));
    const { update } = show(changeTree);

    const menu = await menuOf(user, "Standup");
    await user.click(menu.getByRole("menuitem", { name: "Hide" }));
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({
      op: "hide",
      id: 30,
      hidden: true,
    });
    expect(await screen.findByText("Hid Standup")).toBeInTheDocument();
    update({
      ...tree,
      chats: tree.chats.map((each) =>
        each.id === 30 ? { ...each, hidden: true } : each,
      ),
    });
    expect(screen.queryByRole("button", { name: /^Standup/u })).toBeNull();

    await user.click(row("Undo"));
    expect(changeTree).toHaveBeenLastCalledWith({
      op: "hide",
      id: 30,
      hidden: false,
    });
  });

  it("leaves a hidden chat out of the list and its unread totals, but not of a search", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(50));
    const shown: ChatTree = {
      ...tree,
      chats: [
        ...tree.chats,
        chat(50, "Nightly", { folderId: 5, hidden: true }),
        chat(51, "Backups", { folderId: 5, hidden: true, pinned: true }),
      ],
    };
    const { onSelect, update } = show(changeTree, shown);
    const replies = [50n, 51n].map((sessionId) =>
      create(EventSchema, {
        cursor: sessionId,
        kind: "assistant",
        botId: 1n,
        sessionId,
        text: "All fine",
      }),
    );
    update(shown, replies);
    expect(work()).not.toHaveAccessibleDescription(/unread/u);
    expect(screen.queryByRole("button", { name: /^Nightly/u })).toBeNull();
    expect(screen.queryByRole("button", { name: /^Backups/u })).toBeNull();

    await user.type(
      screen.getByRole("searchbox", { name: "Search chats" }),
      "nightly",
    );
    const found = screen.getByRole("button", { name: /^Nightly.*Hidden$/u });
    await user.click(found);
    expect(onSelect).toHaveBeenCalledWith(50, true);

    const menu = await menuOf(user, "Nightly");
    await user.click(menu.getByRole("menuitem", { name: "Show in chat list" }));
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({
      op: "hide",
      id: 50,
      hidden: false,
    });
  });
});

describe("Roster archiving", () => {
  it("archives from the row, moves focus to the next row, and undoes it", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(30));
    const { onSelect, update } = show(changeTree);

    await user.click(row("Archive Standup"));
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({
      op: "archive",
      kind: "chat",
      id: 30,
      archived: true,
    });
    expect(await screen.findByText("Archived Standup")).toBeInTheDocument();
    update({
      ...tree,
      chats: tree.chats.map((each) =>
        each.id === 30 ? { ...each, archived: true } : each,
      ),
    });
    expect(work()).toHaveFocus();
    expect(onSelect).not.toHaveBeenCalled();

    await user.click(row("Undo"));
    expect(changeTree).toHaveBeenLastCalledWith({
      op: "archive",
      kind: "chat",
      id: 30,
      archived: false,
    });
    expect(await screen.findByText("Restored Standup")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Undo" })).toBeNull();
  });

  /** Answers each change when told to, in the order they were made. */
  function held() {
    const answers: { ok: () => void; refuse: () => void }[] = [];
    const changeTree = vi.fn<ChangeTree>(
      () =>
        new Promise((resolve, reject) => {
          answers.push({
            ok: () => {
              resolve(1);
            },
            refuse: () => {
              reject(new RequestError(429, "limited"));
            },
          });
        }),
    );
    const answer = (at: number, as: "ok" | "refuse") =>
      act(async () => {
        answers[at]?.[as]();
        await Promise.resolve();
      });
    return { changeTree, answer };
  }

  it("offers and takes Undo before the engine answered either change", async () => {
    const user = userEvent.setup();
    const { changeTree, answer } = held();
    show(changeTree);

    await user.click(row("Archive Standup"));
    expect(screen.getByText("Archived Standup")).toBeInTheDocument();
    await user.click(row("Undo"));
    expect(screen.getByText("Restored Standup")).toBeInTheDocument();
    expect(changeTree.mock.calls).toMatchObject([
      [{ id: 30, archived: true }],
      [{ id: 30, archived: false }],
    ]);

    await answer(0, "ok");
    expect(screen.getByText("Restored Standup")).toBeInTheDocument();
    await answer(1, "refuse");
    expect(screen.getByRole("alert")).toBeInTheDocument();
    // Still archived, so it can be tried again.
    expect(screen.queryByText("Restored Standup")).toBeNull();
    expect(screen.getByText("Archived Standup")).toBeInTheDocument();
    expect(row("Undo")).toBeEnabled();
  });

  it("withdraws the notice of a refused archive, not that of a later one", async () => {
    const user = userEvent.setup();
    const { changeTree, answer } = held();
    show(changeTree);

    await user.click(row("Archive Standup"));
    await user.click(row("Archive Trip"));
    await answer(0, "refuse");
    expect(screen.getByRole("alert")).toBeInTheDocument();
    expect(screen.getByText("Archived Trip")).toBeInTheDocument();
    await answer(1, "refuse");
    expect(screen.queryByText("Archived Trip")).toBeNull();
    expect(screen.queryByRole("button", { name: "Undo" })).toBeNull();
  });

  it("archives a hidden chat from its own page, which has no row", async () => {
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(41));
    show(changeTree, {
      ...tree,
      chats: tree.chats.map((each) =>
        each.id === 41 ? { ...each, hidden: true } : each,
      ),
    });
    expect(workspaceAction("pinChat")).toBeNull();
    act(() => {
      workspaceAction("archiveChat")?.();
    });
    expect(await screen.findByText("Archived Trip")).toBeInTheDocument();
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({
      op: "archive",
      kind: "chat",
      id: 41,
      archived: true,
    });
  });
});

describe("Roster organize", () => {
  const confirm = () => row("Confirm organize");
  const asks = () =>
    screen.queryByRole("button", { name: "Confirm organize" }) !== null;
  /** Presses Organize and then the same button to confirm. */
  const organize = async (user: UserEvent) => {
    await user.click(row("Organize"));
    await user.click(confirm());
  };

  it("only asks at first, naming itself in the same button, and starts once on the second press", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(7));
    show(changeTree);

    const button = row("Organize");
    await user.click(button);
    expect(confirm()).toBe(button);
    expect(button).toHaveFocus();
    const label = within(button).getByText("Organize");
    expect(label).toBeVisible();
    expect(screen.getByText(/^Press Organize again/u)).toHaveRole("status");
    expect(screen.getByRole("button", { name: "New folder" })).toBeEnabled();
    expect(
      screen.getByRole("button", { name: "Chat list options" }),
    ).toBeEnabled();
    // WebKit would let a press on it take the focus away, unless prevented.
    expect(fireEvent.mouseDown(label)).toBe(false);
    expect(changeTree).not.toHaveBeenCalled();

    await user.click(label);
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({ op: "organize" });
    expect(await screen.findByText("Organized chats")).toBeInTheDocument();
    expect(row("Organize")).toBe(button);
    expect(row("New folder")).toBeEnabled();
  });

  it("asks among the list options on a wide screen, and shows there that it runs", async () => {
    const user = userEvent.setup();
    let finish!: (id: number) => void;
    const changeTree = vi.fn<ChangeTree>(
      () =>
        new Promise((resolve) => {
          finish = resolve;
        }),
    );
    show(changeTree, tree, bots, [], undefined, {
      navigationBar: bar(),
      optionsBar: bar(),
    });
    const options = row("Chat list options");

    await user.click(options);
    await user.click(row("Organize"));
    expect(changeTree).not.toHaveBeenCalled();
    await user.click(confirm());
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({ op: "organize" });
    expect(options).toHaveAttribute("aria-expanded", "false");
    expect(options).toHaveFocus();
    expect(options).toHaveAttribute("aria-busy", "true");

    await user.click(options);
    expect(screen.queryByRole("button", { name: "Organize" })).toBeNull();
    await act(async () => {
      finish(7);
      await Promise.resolve();
    });
    expect(screen.getByText("Organized chats")).toBeInTheDocument();
    expect(options).not.toHaveAttribute("aria-busy");
  });

  it("does not take a double-click or a held Enter for the second press", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(7));
    show(changeTree);

    await user.tripleClick(row("Organize"));
    expect(confirm()).toHaveFocus();
    expect(changeTree).not.toHaveBeenCalled();

    // Kept from the browser, a repeated key presses nothing.
    const enter = { key: "Enter", repeat: true };
    expect(fireEvent.keyDown(confirm(), enter)).toBe(false);
    expect(asks()).toBe(true);
    await user.keyboard("{Enter}");
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({ op: "organize" });
    expect(await screen.findByText("Organized chats")).toBeInTheDocument();
  });

  it("takes two presses of a key or of assistive technology right after each other", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(0));
    show(changeTree);

    const button = row("Organize");
    button.focus();
    await user.keyboard("{Enter} ");
    expect(changeTree).toHaveBeenCalledOnce();
    expect(
      await screen.findByText("No related chats found"),
    ).toBeInTheDocument();
    // Such a click counts no presses of a pointer.
    fireEvent.click(button, { detail: 0 });
    fireEvent.click(button, { detail: 0 });
    expect(changeTree).toHaveBeenCalledTimes(2);
    expect(
      await screen.findByText("No related chats found"),
    ).toBeInTheDocument();
  });

  it.each<{
    readonly how: string;
    readonly leave: (user: UserEvent) => unknown;
    readonly returns?: true;
  }>([
    {
      how: "Escape",
      leave: (user) => user.keyboard("{Escape}"),
      returns: true,
    },
    {
      how: "a click elsewhere",
      leave: (user) =>
        user.click(screen.getByRole("searchbox", { name: "Search chats" })),
    },
    {
      how: "a touch elsewhere",
      leave: () => fireEvent.pointerDown(standup(), { pointerType: "touch" }),
    },
    {
      how: "Tab to New bot",
      leave: async (user) => {
        await user.tab();
        expect(row("New bot")).toHaveFocus();
      },
    },
    {
      how: "the window losing the focus",
      leave: () => fireEvent.blur(confirm()),
    },
  ])("takes the question back on $how", async ({ leave, returns }) => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(7));
    show(changeTree);

    await user.click(row("Organize"));
    await leave(user);
    expect(asks()).toBe(false);
    if (returns === true) expect(row("Organize")).toHaveFocus();

    // The next press is a first one again.
    await user.click(row("Organize"));
    expect(asks()).toBe(true);
    expect(changeTree).not.toHaveBeenCalled();
  });

  it("does not ask on after the connection was lost", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(7));
    const { update } = show(changeTree);

    await user.click(row("Organize"));
    update(tree, [], "offline");
    expect(row("Organize")).toBeDisabled();
    update(tree);
    expect(row("Organize")).toBeEnabled();
    expect(asks()).toBe(false);
    expect(changeTree).not.toHaveBeenCalled();
  });

  it("keeps the last Undo until it is confirmed", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(7));
    show(changeTree);

    await organize(user);
    expect(await screen.findByText("Organized chats")).toBeInTheDocument();
    await user.click(row("Organize"));
    expect(row("Undo")).toBeEnabled();
    await user.keyboard("{Escape}");
    await user.click(row("Undo"));
    expect(changeTree).toHaveBeenCalledTimes(2);
    expect(changeTree).toHaveBeenLastCalledWith({ op: "undo_organize", id: 7 });
    expect(await screen.findByText("Organizing undone")).toBeInTheDocument();
  });

  it("waits for the engine, then offers to undo what it did", async () => {
    const user = userEvent.setup();
    let finish: (id: number) => void = () => undefined;
    const changeTree = vi
      .fn<ChangeTree>()
      .mockReturnValueOnce(
        new Promise<number>((resolve) => {
          finish = resolve;
        }),
      )
      .mockRejectedValueOnce(new RequestError(409, "conflict"));
    show(changeTree);

    await organize(user);
    // At work it keeps the focus but asks and starts nothing more.
    expect(row("Organizing…")).toHaveAttribute("aria-disabled", "true");
    expect(row("Organizing…")).toHaveFocus();
    await user.keyboard("{Enter}");
    await user.click(row("Organizing…"));
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({ op: "organize" });
    finish(7);
    expect(await screen.findByText("Organized chats")).toBeInTheDocument();
    expect(row("Organize")).not.toHaveAttribute("aria-disabled");
    expect(row("Organize")).toHaveFocus();

    // The engine refuses once the chats changed since.
    await user.click(row("Undo"));
    expect(changeTree).toHaveBeenLastCalledWith({ op: "undo_organize", id: 7 });
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "This can no longer be undone.",
    );
    await user.click(row("Dismiss error"));
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.getByText("Organized chats")).toBeInTheDocument();
  });

  it("offers no undo when nothing changed", async () => {
    const user = userEvent.setup();
    show(vi.fn<ChangeTree>(() => Promise.resolve(0)));

    await organize(user);
    expect(
      await screen.findByText("No related chats found"),
    ).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Undo" })).toBeNull();
  });

  it.each([
    [409, "conflict", "No account connected"],
    [503, "unavailable", "Could not organize"],
  ])(
    "says why nothing was organized on %i, and asks again before a retry",
    async (status, code, reason) => {
      const user = userEvent.setup();
      const changeTree = vi.fn<ChangeTree>(() =>
        Promise.reject(new RequestError(status, code)),
      );
      show(changeTree);

      await organize(user);
      const alert = await screen.findByRole("alert");
      expect(alert).toHaveTextContent(reason);
      expect(alert).toHaveTextContent("Helper model in Settings > General");
      expect(row("Organize")).toHaveFocus();
      await user.click(row("Organize"));
      expect(asks()).toBe(true);
      expect(changeTree).toHaveBeenCalledOnce();
    },
  );

  describe("notice", () => {
    beforeEach(() => {
      vi.useFakeTimers();
    });
    afterEach(() => {
      vi.useRealTimers();
    });
    const wait = (ms: number) => {
      act(() => {
        vi.advanceTimersByTime(ms);
      });
    };
    /** Clicks `button` and lets the engine's answer arrive. */
    const press = async (button: HTMLElement) => {
      await act(async () => {
        fireEvent.click(button);
        await Promise.resolve();
      });
    };
    const run = async () => {
      await press(row("Organize"));
      await press(confirm());
    };
    const noMatch = () => screen.queryByText("No related chats found");

    it("dismisses the organized notice after six active seconds", async () => {
      show(vi.fn<ChangeTree>(() => Promise.resolve(7)));

      await run();
      wait(3000);
      expect(screen.getByText("Organized chats")).toBeInTheDocument();
      fireEvent.pointerEnter(row("Undo"), { pointerType: "mouse" });
      wait(4000);
      expect(screen.getByText("Organized chats")).toBeInTheDocument();

      fireEvent.pointerLeave(row("Undo"), { pointerType: "mouse" });
      wait(1999);
      expect(screen.getByText("Organized chats")).toBeInTheDocument();
      wait(1);
      fireEvent.focus(row("Undo"));
      wait(1000);
      expect(screen.getByText("Organized chats")).toBeInTheDocument();

      fireEvent.blur(row("Undo"));
      wait(999);
      expect(screen.getByText("Organized chats")).toBeInTheDocument();
      wait(1);
      expect(screen.queryByText("Organized chats")).toBeNull();
    });

    it("shows an update beside Undo, and keeps it once Undo is gone", async () => {
      const built = document.createElement("script");
      built.setAttribute("src", "/assets/index-a.js");
      document.head.append(built);
      onTestFinished(() => {
        built.remove();
      });
      vi.stubGlobal("fetch", () =>
        Promise.resolve(
          new Response('<script src="/assets/index-b.js"></script>', {
            headers: { "Content-Type": "text/html" },
          }),
        ),
      );
      const { update } = show(vi.fn<ChangeTree>(() => Promise.resolve(30)));

      await press(row("Archive Standup"));
      update(tree, [], "offline");
      update(tree);
      await act(() => vi.advanceTimersByTimeAsync(0));
      expect(screen.getByText("Croffle was updated")).toBeInTheDocument();
      expect(screen.getByText("Archived Standup")).toBeInTheDocument();
      expect(row("Undo")).toBeEnabled();
      expect(row("Reload")).toBeEnabled();

      wait(6000);
      expect(screen.queryByText("Archived Standup")).toBeNull();
      wait(60_000);
      expect(screen.getByText("Croffle was updated")).toBeInTheDocument();

      await press(row("Archive Standup"));
      await press(row("Undo"));
      expect(screen.getByText("Restored Standup")).toBeInTheDocument();
      expect(row("Reload")).toBeEnabled();
    });

    it("does not pause when touched", async () => {
      show(vi.fn<ChangeTree>(() => Promise.resolve(7)));

      await run();
      fireEvent.pointerEnter(row("Undo"), { pointerType: "touch" });
      wait(5999);
      expect(screen.getByText("Organized chats")).toBeInTheDocument();
      wait(1);
      expect(screen.queryByText("Organized chats")).toBeNull();
    });

    it("restarts its six-second dismissal for a replacement organized notice", async () => {
      show(vi.fn<ChangeTree>(() => Promise.resolve(7)));

      await run();
      wait(4000);
      await run();
      wait(2000);
      expect(screen.getByText("Organized chats")).toBeInTheDocument();
      wait(3999);
      expect(screen.getByText("Organized chats")).toBeInTheDocument();
      wait(1);
      expect(screen.queryByText("Organized chats")).toBeNull();
    });

    it("goes three seconds after the latest run without a match", async () => {
      show(vi.fn<ChangeTree>(() => Promise.resolve(0)));

      await run();
      wait(2999);
      expect(noMatch()).toBeInTheDocument();
      wait(1);
      expect(noMatch()).toBeNull();

      await run();
      wait(2000);
      await run();
      // Past the first notice's end, the second has its own time.
      wait(2999);
      expect(noMatch()).toBeInTheDocument();
      wait(1);
      expect(noMatch()).toBeNull();
    });

    it("replaces a no-match notice with an archive notice that offers Undo", async () => {
      show(vi.fn<ChangeTree>().mockResolvedValueOnce(0).mockResolvedValue(30));

      await run();
      wait(2000);
      await press(row("Archive Standup"));
      expect(noMatch()).toBeNull();
      wait(2499);
      expect(screen.getByText("Archived Standup")).toBeInTheDocument();
      expect(row("Undo")).toBeEnabled();
      wait(1);
      expect(screen.queryByText("Archived Standup")).toBeNull();
    });

    it("dismisses the archive notice after 2.5 seconds, none of them hovered", async () => {
      show(vi.fn<ChangeTree>(() => Promise.resolve(30)));

      await press(row("Archive Standup"));
      wait(2000);
      fireEvent.pointerEnter(row("Undo"), { pointerType: "mouse" });
      wait(10_000);
      expect(screen.getByText("Archived Standup")).toBeInTheDocument();
      fireEvent.pointerLeave(row("Undo"), { pointerType: "mouse" });
      wait(499);
      expect(screen.getByText("Archived Standup")).toBeInTheDocument();
      wait(1);
      expect(screen.queryByText("Archived Standup")).toBeNull();
    });

    it("runs its strip for as long as the notice stays, and pauses both", async () => {
      vi.stubGlobal("matchMedia", () => ({ matches: false }));
      const strip = { play: vi.fn(), pause: vi.fn() };
      const animate = vi.fn<(frames: unknown, timing: unknown) => typeof strip>(
        () => strip,
      );
      Object.defineProperty(HTMLSpanElement.prototype, "animate", {
        configurable: true,
        value: animate,
      });
      onTestFinished(() => {
        Reflect.deleteProperty(HTMLSpanElement.prototype, "animate");
      });
      show(vi.fn<ChangeTree>(() => Promise.resolve(30)));

      await run();
      expect(animate.mock.lastCall?.[1]).toEqual({ duration: 6000 });
      await press(row("Archive Standup"));
      expect(animate.mock.lastCall?.[1]).toEqual({ duration: 2500 });
      expect(animate).toHaveBeenCalledTimes(2);

      expect(strip.pause).not.toHaveBeenCalled();
      fireEvent.focus(row("Undo"));
      expect(strip.pause).toHaveBeenCalledOnce();
      strip.play.mockClear();
      fireEvent.blur(row("Undo"));
      expect(strip.play).toHaveBeenCalledOnce();
      expect(animate).toHaveBeenCalledTimes(2);
    });

    it("dismisses the notice of an undone archive after three seconds", async () => {
      show(vi.fn<ChangeTree>(() => Promise.resolve(30)));

      await press(row("Archive Standup"));
      await press(row("Undo"));
      wait(2999);
      expect(screen.getByText("Restored Standup")).toBeInTheDocument();
      wait(1);
      expect(screen.queryByText("Restored Standup")).toBeNull();
    });
  });
});

const dropAreas =
  "[data-drop-line], [data-drop-into], [data-drop-after], [data-pin-target]";

/**
 * jsdom has no layout. Stack the targets in document order. The direct
 * gestures start with the pinned heading, two chats and both strips scrolled
 * away, putting Standup at y=0. Pin gestures need the whole pane.
 */
function layOut(whole = false) {
  const pane = document.querySelector(".roster-scroll");
  if (pane === null) throw new Error("No roster scroller");
  const top = whole ? 40 : 0;
  vi.spyOn(pane, "getBoundingClientRect").mockReturnValue(
    new DOMRect(0, top, 320, 300),
  );
  let y = whole ? top : -(3 * 20 + 2 * 12);
  for (const area of document.querySelectorAll<HTMLElement>(dropAreas)) {
    const gap = area.hasAttribute("data-drop-after");
    const strip = area.hasAttribute("data-pin-target") && area.tagName !== "H3";
    const height = gap ? 8 : strip ? 12 : 20;
    const left = area.closest('[role="group"]') ? 20 : 8;
    const inside = pane.contains(area);
    vi.spyOn(area, "getBoundingClientRect").mockReturnValue(
      new DOMRect(left, inside ? y : top - height, 320 - 2 * left, height),
    );
    if (inside) y += height;
  }
}

function targetY(target: HTMLElement, offset: number) {
  const area = target.closest(dropAreas) ?? target;
  return area.getBoundingClientRect().top + offset;
}

function mouseAt(
  kind: "pointerDown" | "pointerMove" | "pointerUp" | "pointerCancel",
  target: Element,
  y: number,
  x = 100,
) {
  fireEvent[kind](target, {
    pointerId: 1,
    pointerType: "mouse",
    isPrimary: true,
    button: 0,
    buttons: kind === "pointerDown" || kind === "pointerMove" ? 1 : 0,
    clientX: x,
    clientY: y,
  });
}

/**
 * Fires a touch event with one finger at `y`, gone on `touchEnd` and
 * `touchCancel`. As on a device, `target` is what the touch began on,
 * wherever the finger is by now. False when the page kept the browser from
 * its own answer: scrolling, or the click that opens a chat.
 */
function touchAt(
  kind: "touchStart" | "touchMove" | "touchEnd" | "touchCancel",
  target: Element,
  y: number,
  { x = 100, ...init }: EventInit & { x?: number } = {},
): boolean {
  const event = createEvent[kind](target, init);
  Object.defineProperty(event, "touches", {
    value:
      kind === "touchEnd" || kind === "touchCancel"
        ? []
        : [{ clientX: x, clientY: y }],
  });
  return fireEvent(target, event);
}

/** The card of a lifted row, which screen readers skip. */
const lifted = () =>
  document.querySelector<HTMLElement>(
    '[data-lifted="true"][aria-hidden="true"]',
  );
/** The height on the screen the card is given to follow. */
const liftedAt = () => lifted()?.style.getPropertyValue("--finger-y");

describe("Roster long press", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.mocked(haptic).mockClear();
  });
  afterEach(() => {
    vi.useRealTimers();
  });
  const wait = (ms: number) => {
    act(() => {
      vi.advanceTimersByTime(ms);
    });
  };

  const held = () => screen.queryByRole("menu", { name: "Quick actions" });

  it("opens the row's menu, which a finger that lifts leaves open", () => {
    const { onSelect } = show();
    touchAt("touchStart", trip(), 10);
    wait(399);
    expect(haptic).not.toHaveBeenCalled();
    expect(held()).toBeNull();
    wait(1);
    expect(haptic).toHaveBeenCalledExactlyOnceWith("selection");
    expect(lifted()).toBeNull();
    // The pin first, near the finger, and no fork.
    expect(
      screen.getAllByRole("menuitem").map(({ textContent }) => textContent),
    ).toEqual(["Pin", "Rename", "Move to folder", "Hide", "Archive"]);
    // A trembling finger is none that moves the row.
    expect(touchAt("touchMove", trip(), 14)).toBe(false);
    expect(held()).toBeVisible();
    // Nor does letting go open the chat.
    expect(touchAt("touchEnd", trip(), 14)).toBe(false);
    expect(held()).toBeVisible();
    expect(onSelect).not.toHaveBeenCalled();
  });

  it("closes the menu as the finger moves on, and has the row follow it", () => {
    show();
    touchAt("touchStart", trip(), 10);
    wait(400);
    touchAt("touchMove", trip(), 40);
    expect(held()).toBeNull();
    expect(haptic).toHaveBeenLastCalledWith("lift");
    expect(lifted()).toHaveTextContent(/^Trip/u);
    expect(liftedAt()).toBe("40px");
    // Its place in the list stays.
    expect(trip()).toHaveAttribute("data-source", "true");
    wait(1000);
    touchAt("touchMove", trip(), 80);
    expect(liftedAt()).toBe("80px");
    touchAt("touchEnd", trip(), 80);
    expect(trip()).not.toHaveAttribute("data-source");
    expect(lifted()).toBeNull();
    expect(held()).toBeNull();
    expect(haptic).toHaveBeenCalledTimes(2);
  });

  it("lifts nothing for a tap or a swipe that scrolls", () => {
    show();
    touchAt("touchStart", trip(), 0);
    wait(100);
    touchAt("touchEnd", trip(), 0);
    wait(1000);
    expect(lifted()).toBeNull();
    touchAt("touchStart", trip(), 0);
    touchAt("touchMove", trip(), 20);
    wait(1000);
    expect(lifted()).toBeNull();
    touchAt("touchEnd", trip(), 20);
    expect(haptic).not.toHaveBeenCalled();
  });

  const intoWork = { op: "move", kind: "chat", id: 41, folder_id: 5 };

  it("drops a chat into the folder under the finger without scrolling or opening it", () => {
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    show(changeTree);
    layOut();
    touchAt("touchStart", trip(), 70);
    wait(400);
    expect(touchAt("touchMove", trip(), 50)).toBe(false);
    expect(touchAt("touchMove", trip(), 30)).toBe(false);
    expect(work()).toHaveAttribute("data-drop", "true");
    // Marking the folder does not send the card back to where it began.
    expect(liftedAt()).toBe("30px");
    expect(changeTree).not.toHaveBeenCalled();
    expect(touchAt("touchEnd", trip(), 30)).toBe(false);
    expect(changeTree).toHaveBeenCalledExactlyOnceWith(intoWork);
    expect(work()).not.toHaveAttribute("data-drop");
    expect(lifted()).toBeNull();
  });

  it("drops on iOS, which settles as the finger lands whether a touch can be held", () => {
    const listen = vi.spyOn(EventTarget.prototype, "addEventListener");
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    show(changeTree);
    layOut();
    // Without such a listener by now, WebKit scrolls and the page only watches.
    const cancelable = listen.mock.calls.some(([type, , options], index) => {
      const on = listen.mock.contexts[index];
      return (
        type === "touchmove" &&
        typeof options === "object" &&
        options.passive === false &&
        on instanceof Node &&
        on.contains(trip())
      );
    });
    listen.mockRestore();
    touchAt("touchStart", trip(), 70);
    wait(400);
    touchAt("touchMove", trip(), 30, { cancelable });
    touchAt("touchEnd", trip(), 30, { cancelable });
    expect(changeTree).toHaveBeenCalledExactlyOnceWith(intoWork);
  });

  it("carries on when a reply ends and takes the icon under the finger away", () => {
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    const event = (cursor: number, kind: string, text: string): ChatEvent =>
      create(EventSchema, {
        cursor: BigInt(cursor),
        kind,
        botId: 2n,
        sessionId: 41n,
        text,
      });
    const replying = [
      event(1, "user", "Where to?"),
      event(2, "ai_started", "1"),
    ];
    const { update } = show(changeTree, tree, bots, replying);
    layOut();
    const icon = within(trip())
      .getByTitle("Replying")
      .querySelector(".text-thinking");
    if (icon === null) throw new Error("no icon");
    touchAt("touchStart", icon, 70);
    wait(400);
    update(tree, [...replying, event(3, "assistant", "Lisbon")]);
    expect(icon).not.toBeInTheDocument();
    touchAt("touchMove", icon, 30);
    touchAt("touchEnd", icon, 30);
    expect(changeTree).toHaveBeenCalledExactlyOnceWith(intoWork);
    expect(trip()).not.toHaveAttribute("data-source");
  });

  it("drops onto a folder by the actions button at the end of its line", () => {
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    show(changeTree);
    layOut();
    const y = targetY(row("Actions for Work"), 10);
    touchAt("touchStart", trip(), 70);
    wait(400);
    touchAt("touchMove", trip(), y, { x: 300 });
    touchAt("touchEnd", trip(), y, { x: 300 });
    expect(changeTree).toHaveBeenCalledExactlyOnceWith(intoWork);
  });

  it("drops a nested folder after an expanded sibling at its lower edge", () => {
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    show(changeTree, {
      ...nested,
      folders: [
        ...nested.folders,
        { id: 7, parentId: 5, title: "Plans", archived: false },
      ],
      order: [{ kind: "folder", id: 7 }, ...nested.order],
    });
    const drag = liftByFinger(row("Plans"), 15);
    drag.over(row("Projects"));
    drag.drop();
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({
      op: "reorder",
      kind: "folder",
      id: 7,
      target_kind: "folder",
      target_id: 6,
      after: true,
    });
  });

  it("drops a folder where the finger lets go, not at a row it passed", () => {
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    show(changeTree);
    layOut();
    touchAt("touchStart", work(), 30);
    wait(400);
    touchAt("touchMove", work(), 76);
    expect(lifted()).toHaveTextContent("Work");
    touchAt("touchMove", work(), 4);
    touchAt("touchEnd", work(), 4);
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({
      op: "reorder",
      kind: "folder",
      id: 5,
      target_kind: "chat",
      target_id: 30,
      after: false,
    });
  });

  it("moves nothing when a finger trembles onto the next row or lets go off the list", () => {
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    show(changeTree);
    layOut();
    touchAt("touchStart", standup(), 18);
    wait(400);
    touchAt("touchMove", standup(), 22);
    // Nor does letting go open the chat.
    expect(touchAt("touchEnd", standup(), 22)).toBe(false);
    expect(standup()).not.toHaveAttribute("data-source");

    touchAt("touchStart", trip(), 70);
    wait(400);
    touchAt("touchMove", trip(), 30);
    touchAt("touchMove", trip(), 200);
    expect(work()).not.toHaveAttribute("data-drop");
    touchAt("touchEnd", trip(), 200);
    expect(changeTree).not.toHaveBeenCalled();
  });

  it("leaves a tap and a swipe over other rows to the browser", () => {
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    show(changeTree);
    layOut();
    touchAt("touchStart", trip(), 70);
    wait(100);
    expect(touchAt("touchEnd", trip(), 70)).toBe(true);

    touchAt("touchStart", trip(), 70);
    expect(touchAt("touchMove", trip(), 66)).toBe(true);
    expect(touchAt("touchMove", trip(), 40)).toBe(true);
    wait(1000);
    expect(touchAt("touchMove", trip(), 30)).toBe(true);
    expect(touchAt("touchEnd", trip(), 30)).toBe(true);
    expect(changeTree).not.toHaveBeenCalled();
  });

  it("picks nothing up when the system takes the touch before the hold is over", () => {
    show();
    touchAt("touchStart", trip(), 70);
    wait(200);
    touchAt("touchCancel", trip(), 70);
    wait(1000);
    expect(trip()).not.toHaveAttribute("data-source");
    expect(lifted()).toBeNull();
    expect(haptic).not.toHaveBeenCalled();
  });

  it.each([
    ["the system cancels the touch", () => touchAt("touchCancel", trip(), 30)],
    [
      "the browser scrolls after all",
      () => touchAt("touchMove", trip(), 34, { cancelable: false }),
    ],
    [
      "Escape is pressed",
      () => {
        // Used up here, so it does not stop the open chat's reply too.
        expect(fireEvent.keyDown(document.body, { key: "Escape" })).toBe(false);
      },
    ],
  ])("puts the row back when %s, for another try", (_, interrupt) => {
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    show(changeTree);
    layOut();
    touchAt("touchStart", trip(), 70);
    wait(400);
    touchAt("touchMove", trip(), 30);
    expect(work()).toHaveAttribute("data-drop", "true");
    expect(lifted()).toBeInTheDocument();
    interrupt();
    expect(lifted()).toBeNull();
    expect(trip()).not.toHaveAttribute("data-source");
    expect(work()).not.toHaveAttribute("data-drop");
    touchAt("touchEnd", trip(), 30);
    expect(changeTree).not.toHaveBeenCalled();

    touchAt("touchStart", trip(), 70);
    wait(400);
    touchAt("touchMove", trip(), 30);
    touchAt("touchEnd", trip(), 30);
    expect(changeTree).toHaveBeenCalledExactlyOnceWith(intoWork);
  });

  it("keeps the browser's own drag from taking the row off the finger", () => {
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    show(changeTree);
    layOut();
    touchAt("touchStart", trip(), 70);
    wait(200);
    expect(fireEvent.dragStart(trip())).toBe(false);
    wait(200);
    expect(fireEvent.dragStart(trip())).toBe(false);
    touchAt("touchMove", trip(), 30);
    touchAt("touchEnd", trip(), 30);
    expect(changeTree).toHaveBeenCalledExactlyOnceWith(intoWork);
  });
});

describe("Roster moves", () => {
  const edges = () =>
    Array.from(
      document.querySelectorAll<HTMLElement>("[data-edge]"),
      (edge) => edge.dataset["edge"],
    );

  it("keeps a small mouse movement a click, but not a drag back to the same chat", () => {
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    const { onSelect } = show(changeTree);
    layOut();
    const source = standup();
    mouseAt("pointerDown", source, 10);
    mouseAt("pointerMove", source, 13);
    expect(lifted()).toBeNull();
    mouseAt("pointerUp", source, 13);
    fireEvent.click(source, { detail: 1 });
    expect(onSelect).toHaveBeenCalledExactlyOnceWith(30, true);

    onSelect.mockClear();
    mouseAt("pointerDown", source, 10);
    mouseAt("pointerMove", work(), 30);
    expect(work()).toHaveAttribute("data-drop", "true");
    mouseAt("pointerMove", source, 10);
    mouseAt("pointerUp", source, 10);
    fireEvent.click(source, { detail: 1 });
    expect(onSelect).not.toHaveBeenCalled();
    expect(changeTree).not.toHaveBeenCalled();

    mouseAt("pointerDown", source, 10);
    mouseAt("pointerUp", source, 10);
    fireEvent.click(source, { detail: 1 });
    expect(onSelect).toHaveBeenCalledExactlyOnceWith(30, true);
  });

  it("cancels a mouse drag without moving the folder or leaving a drop mark", () => {
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    show(changeTree);
    layOut();
    mouseAt("pointerDown", work(), 30);
    mouseAt("pointerMove", standup(), 4);
    expect(lifted()).toHaveTextContent("Work");
    expect(work()).toHaveAttribute("data-source", "true");
    expect(edges()).toEqual(["before"]);
    mouseAt("pointerCancel", document.body, 4);
    expect(lifted()).toBeNull();
    expect(work()).not.toHaveAttribute("data-source");
    expect(edges()).toEqual([]);
    mouseAt("pointerUp", standup(), 4);
    expect(changeTree).not.toHaveBeenCalled();
  });

  it("drops a chat into the middle of a folder and beside it at its ends", () => {
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    show(changeTree);
    layOut();
    mouseAt("pointerDown", trip(), 70);
    mouseAt("pointerMove", work(), 22);
    expect(lifted()).toHaveTextContent(/^Trip/u);
    expect(trip()).toHaveAttribute("data-source", "true");
    expect(edges()).toEqual(["before"]);
    expect(work()).not.toHaveAttribute("data-drop");
    mouseAt("pointerMove", work(), 30);
    expect(edges()).toEqual([]);
    expect(work()).toHaveAttribute("data-drop", "true");
    expect(changeTree).not.toHaveBeenCalled();
    mouseAt("pointerUp", work(), 30);
    expect(lifted()).toBeNull();
    expect(trip()).not.toHaveAttribute("data-source");
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({
      op: "move",
      kind: "chat",
      id: 41,
      folder_id: 5,
    });
    expect(screen.getByText("Moved Trip into Work.")).toBeInTheDocument();
    expect(work()).not.toHaveAttribute("data-drop");
  });

  it("takes a chat out of its folder to the place it is dropped at", () => {
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    show(changeTree);
    layOut();
    mouseAt("pointerDown", notes(), 50);
    mouseAt("pointerMove", work(), 30);
    mouseAt("pointerUp", standup(), 5);

    // As one change, so that the list never shows it halfway.
    expect(changeTree).toHaveBeenCalledExactlyOnceWith(
      { op: "move", kind: "chat", id: 40, folder_id: null },
      {
        op: "reorder",
        kind: "chat",
        id: 40,
        target_kind: "chat",
        target_id: 30,
        after: false,
      },
    );
  });

  it("reorders with Alt+Arrow keys, keeping focus on the row", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    show(changeTree);

    standup().focus();
    await user.keyboard("{Alt>}{ArrowUp}{/Alt}");
    expect(screen.getByText("Standup is already first.")).toBeInTheDocument();
    expect(changeTree).not.toHaveBeenCalled();
    await user.keyboard("{Alt>}{ArrowDown}{/Alt}");
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({
      op: "reorder",
      kind: "chat",
      id: 30,
      target_kind: "folder",
      target_id: 5,
      after: true,
    });
    expect(standup()).toHaveFocus();
  });

  it("cuts and pastes a chat into a folder and out of it again", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    show(changeTree);

    trip().focus();
    await user.keyboard("{Control>}x{/Control}");
    expect(trip()).toHaveAttribute("data-source", "true");
    work().focus();
    await user.keyboard("{Control>}v{/Control}");
    expect(changeTree).toHaveBeenLastCalledWith({
      op: "move",
      kind: "chat",
      id: 41,
      folder_id: 5,
    });
    expect(trip()).not.toHaveAttribute("data-source");

    changeTree.mockClear();
    notes().focus();
    await user.keyboard("{Control>}x{/Control}");
    work().focus();
    await user.keyboard("{Control>}v{/Control}");
    expect(changeTree).toHaveBeenCalledExactlyOnceWith(
      { op: "move", kind: "chat", id: 40, folder_id: null },
      {
        op: "reorder",
        kind: "chat",
        id: 40,
        target_kind: "folder",
        target_id: 5,
        after: true,
      },
    );
  });

  it("navigates and reorders a filed room and pastes another into its folder", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    show(changeTree, nestedRooms, bots, [], new Map(), {
      shared: sharedRooms(),
    });

    row("Club").focus();
    await user.keyboard("{Alt>}{ArrowUp}{/Alt}");
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({
      op: "reorder",
      ...club,
      target_kind: "chat",
      target_id: 40,
      after: false,
    });
    expect(row("Club")).toHaveFocus();
    await user.keyboard("{ArrowLeft}");
    expect(row("Projects")).toHaveFocus();

    row("Weekend").focus();
    await user.keyboard("{Control>}x{/Control}");
    row("Projects").focus();
    await user.keyboard("{Control>}v{/Control}");
    expect(changeTree).toHaveBeenLastCalledWith({
      op: "move",
      ...weekend,
      folder_id: 6,
    });
  });

  const siblings: ChatTree = {
    ...nested,
    folders: [...tree.folders, { id: 6, title: "Projects", archived: false }],
  };

  it.each([
    ["before", 5, "Projects", "Work", 6, 5],
    ["after", 15, "Work", "Projects", 5, 6],
  ])("drops %s an expanded sibling", (edge, y, from, to, id, target) => {
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    show(changeTree, siblings);
    const drag = liftByMouse(row(from), y);
    drag.over(row(to));
    expect(edges()).toEqual([edge]);
    drag.drop();
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({
      op: "reorder",
      kind: "folder",
      id,
      target_kind: "folder",
      target_id: target,
      after: edge === "after",
    });
  });

  describe.each([
    ["mouse", liftByMouse],
    ["finger", liftByFinger],
  ])("between rows by %s", (_, lift) => {
    beforeEach(() => {
      vi.useFakeTimers();
    });
    afterEach(() => {
      vi.useRealTimers();
    });

    const folder = { kind: "folder", id: 5 } as const;
    const group = { kind: "chat", id: 30 } as const;
    // Private order IDs can overlap bot chats and folders. Neither the
    // position in the mapping nor the public room ID identifies a row.
    const sharedTree = {
      folders: tree.folders,
      chats: [],
      rooms: [
        { id: 30, roomId: clubId },
        { id: 5, roomId: weekendId },
      ],
      order: [folder, weekend, club],
    } satisfies ChatTree;

    it.each([
      ["folder", work, () => row("Weekend"), folder, weekend, "after"],
      ["room", () => row("Weekend"), work, weekend, folder, "before"],
    ] as const)(
      "drags the %s to put Work between two shared rooms",
      (_, source, target, from, to, edge) => {
        const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
        const shared = sharedRooms();
        const { update, onSelect } = show(
          changeTree,
          sharedTree,
          bots,
          [],
          new Map(),
          { shared },
        );
        expect(keysOf("Open chats")).toEqual(["f:5", roomKey(5), roomKey(30)]);
        const drag = lift(source(), edge === "before" ? 5 : 15);
        drag.over(target());
        expect(edges()).toEqual([edge]);
        expect(work()).not.toHaveAttribute("data-drop");
        expect(changeTree).not.toHaveBeenCalled();
        drag.drop();
        expect(changeTree).toHaveBeenCalledExactlyOnceWith({
          op: "reorder",
          ...from,
          target_kind: to.kind,
          target_id: to.id,
          after: edge === "after",
        });
        expect(edges()).toEqual([]);
        fireEvent.click(source(), { detail: 1 });
        expect(shared.open).not.toHaveBeenCalled();

        update({ ...sharedTree, order: [weekend, folder, club] });
        expect(keysOf("Open chats")).toEqual([roomKey(5), "f:5", roomKey(30)]);
        fireEvent.click(row("Weekend"));
        expect(shared.open).toHaveBeenCalledExactlyOnceWith(weekendId);
        expect(onSelect).not.toHaveBeenCalled();
      },
    );

    it("files a room when dropped on the empty folder placeholder", () => {
      const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
      show(changeTree, sharedTree, bots, [], new Map(), {
        shared: sharedRooms(),
      });
      const drag = lift(row("Weekend"), 10);
      drag.over(screen.getByText("Empty folder"));
      expect(work()).toHaveAttribute("data-drop", "true");
      expect(edges()).toEqual([]);
      drag.drop();
      expect(changeTree).toHaveBeenCalledExactlyOnceWith({
        op: "move",
        ...weekend,
        folder_id: 5,
      });
    });

    it.each([
      ["Work", 5],
      ["Projects", 6],
    ] as const)("files a room on the center of %s", (name, folderId) => {
      const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
      const shared = sharedRooms();
      show(changeTree, nestedRooms, bots, [], new Map(), { shared });
      const drag = lift(row("Weekend"), 10);
      drag.over(row(name));
      expect(row(name)).toHaveAttribute("data-drop", "true");
      expect(edges()).toEqual([]);
      drag.drop();
      expect(changeTree).toHaveBeenCalledExactlyOnceWith({
        op: "move",
        ...weekend,
        folder_id: folderId,
      });
      expect(shared.open).not.toHaveBeenCalled();
    });

    it.each([
      ["before", 5, "Weekend", "Club", weekend, club, 6],
      ["after", 15, "Club", "Weekend", club, weekend, null],
    ] as const)(
      "moves a room across levels to land %s another room",
      (edge, offset, source, target, from, to, folderId) => {
        const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
        show(changeTree, nestedRooms, bots, [], new Map(), {
          shared: sharedRooms(),
        });
        expect(keysOf("Open chats")).toEqual([
          "f:5",
          "f:6",
          "c:40",
          roomKey(30),
          "c:30",
          "c:41",
          roomKey(5),
        ]);
        const drag = lift(row(source), offset);
        drag.over(row(target));
        expect(edges()).toEqual([edge]);
        drag.drop();
        expect(changeTree).toHaveBeenCalledExactlyOnceWith(
          { op: "move", ...from, folder_id: folderId },
          {
            op: "reorder",
            ...from,
            target_kind: "room",
            target_id: to.id,
            after: edge === "after",
          },
        );
      },
    );

    it("does not pull a shared room out of its folder onto a pin", () => {
      const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
      show(changeTree, nestedRooms, bots, [], new Map(), {
        shared: sharedRooms(),
      });
      const drag = lift(row("Club"));
      drag.over(row(/^Pinned,\s*Scout/u));
      expect(edges()).toEqual([]);
      drag.drop();
      expect(changeTree).not.toHaveBeenCalled();
    });

    it.each([
      [
        "room above another",
        () => row("Club"),
        () => row("Weekend"),
        club,
        weekend,
        "before",
      ],
      [
        "room below a bot group",
        () => row("Club"),
        standup,
        club,
        group,
        "after",
      ],
      [
        "bot group above a room",
        standup,
        () => row("Club"),
        group,
        club,
        "before",
      ],
    ] as const)(
      "moves a %s without changing its kind",
      (_, source, target, from, to, edge) => {
        const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
        show(
          changeTree,
          {
            ...sharedTree,
            chats: [chat(30, "Standup", both)],
            order: [folder, weekend, club, group],
          },
          bots,
          [],
          new Map(),
          { shared: sharedRooms() },
        );
        const drag = lift(source(), 10);
        drag.over(target());
        expect(edges()).toEqual([edge]);
        drag.drop();
        expect(changeTree).toHaveBeenCalledExactlyOnceWith({
          op: "reorder",
          ...from,
          target_kind: to.kind,
          target_id: to.id,
          after: edge === "after",
        });
      },
    );

    it.each([
      ["chat", trip, 41],
      ["folder", work, 5],
    ] as const)(
      "inserts a %s before a nested chat from the indentation gutter",
      (kind, source, id) => {
        const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
        show(changeTree, siblings);
        const drag = lift(source());
        drag.over(notes(), 4);
        expect(edges()).toEqual(["before"]);
        expect(changeTree).not.toHaveBeenCalled();
        drag.drop();
        expect(changeTree).toHaveBeenCalledExactlyOnceWith(
          { op: "move", kind, id, folder_id: 6 },
          {
            op: "reorder",
            kind,
            id,
            target_kind: "chat",
            target_id: 40,
            after: false,
          },
        );
      },
    );

    it("clears the insertion line and cancels outside the pane at the same height", () => {
      const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
      show(changeTree, siblings);
      const drag = lift(trip());
      drag.over(notes(), 4);
      expect(edges()).toEqual(["before"]);
      drag.over(notes(), 321);
      expect(edges()).toEqual([]);
      drag.drop();
      expect(changeTree).not.toHaveBeenCalled();
      expect(lifted()).toBeNull();
    });

    const adjacent = {
      ...tree,
      chats: tree.chats.map((each) => ({ ...each, folderId: null })),
    };

    it.each([
      ["up", 10, trip, notes, 41, 40, false],
      ["down", 10, notes, trip, 40, 41, true],
      ["down", 9, notes, trip, 40, 41, true],
    ] as const)(
      "moves %s when dropped in the middle third of the adjacent chat at offset %i",
      (_, offset, source, target, id, targetId, after) => {
        const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
        show(changeTree, adjacent);
        const drag = lift(source(), offset);
        drag.over(target());
        expect(edges()).toEqual([after ? "after" : "before"]);
        drag.drop();
        expect(changeTree).toHaveBeenCalledExactlyOnceWith({
          op: "reorder",
          kind: "chat",
          id,
          target_kind: "chat",
          target_id: targetId,
          after,
        });
      },
    );

    it("leaves adjacent chats in place at their existing seam", () => {
      const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
      show(changeTree, adjacent);
      const drag = lift(notes(), 1);
      drag.over(trip());
      expect(edges()).toEqual([]);
      drag.drop();
      expect(changeTree).not.toHaveBeenCalled();
    });

    it("takes the gap above a card for the edge of the closer row", () => {
      const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
      show(changeTree, nested);
      const drag = lift(trip());
      const head = work().closest<HTMLElement>("[data-drop-line]");
      if (head === null) throw new Error("No line");
      drag.over(work());
      const { x, y, width, height } = head.getBoundingClientRect();
      vi.spyOn(head, "getBoundingClientRect").mockReturnValue(
        new DOMRect(x, y + 6, width, height - 6),
      );
      drag.drop();
      expect(changeTree).toHaveBeenCalledExactlyOnceWith({
        op: "reorder",
        kind: "chat",
        id: 41,
        target_kind: "folder",
        target_id: 5,
        after: false,
      });
    });

    it("drops after the expanded folder, not inside its last child", () => {
      const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
      show(changeTree, siblings);
      const drag = lift(work());
      const gap = document.querySelector<HTMLElement>(
        '[data-drop-after="f:6"]',
      );
      if (gap === null) throw new Error("No gap after Projects");
      expect(notes()).toAppearBefore(gap);
      expect(gap).toAppearBefore(trip());
      drag.over(gap);
      expect(edges()).toEqual(["after"]);
      drag.drop();
      expect(changeTree).toHaveBeenCalledExactlyOnceWith({
        op: "reorder",
        kind: "folder",
        id: 5,
        target_kind: "folder",
        target_id: 6,
        after: true,
      });
    });

    it.each([
      ["chat", standup, 30],
      ["folder", work, 5],
    ] as const)(
      "inserts a %s between chats even at the actions end of the row",
      (kind, source, id) => {
        const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
        show(changeTree, {
          folders: tree.folders,
          chats: [chat(30, "Standup"), chat(40, "Notes"), chat(41, "Trip")],
          order: [
            { kind: "folder", id: 5 },
            { kind: "chat", id: 30 },
            { kind: "chat", id: 40 },
            { kind: "chat", id: 41 },
          ],
        });
        const drag = lift(source());
        drag.over(row("Actions for Trip"), 300);
        expect(edges()).toEqual(["before"]);
        drag.drop();
        expect(changeTree).toHaveBeenCalledExactlyOnceWith({
          op: "reorder",
          kind,
          id,
          target_kind: "chat",
          target_id: 41,
          after: false,
        });
      },
    );
  });

  it("nests a folder dropped on the center of an expanded sibling", () => {
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    show(changeTree, siblings);
    const drag = liftByMouse(work(), 10);
    drag.over(row("Projects"));
    drag.drop();
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({
      op: "move",
      kind: "folder",
      id: 5,
      folder_id: 6,
    });
  });

  it("moves an existing folder into another and back out by keyboard", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    const { update } = show(changeTree, siblings);
    const pasteOnWork = async () => {
      row("Projects").focus();
      await user.keyboard("{Control>}x{/Control}");
      work().focus();
      await user.keyboard("{Control>}v{/Control}");
    };

    await pasteOnWork();
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({
      op: "move",
      kind: "folder",
      id: 6,
      folder_id: 5,
    });

    update(nested);
    await pasteOnWork();
    expect(changeTree).toHaveBeenLastCalledWith(
      { op: "move", kind: "folder", id: 6, folder_id: null },
      {
        op: "reorder",
        kind: "folder",
        id: 6,
        target_kind: "folder",
        target_id: 5,
        after: true,
      },
    );
  });

  it("forgets a cut on Escape", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>();
    show(changeTree);

    trip().focus();
    await user.keyboard("{Control>}x{/Control}{Escape}");
    expect(screen.getByText("Move canceled.")).toBeInTheDocument();
    work().focus();
    await user.keyboard("{Control>}v{/Control}");
    expect(changeTree).not.toHaveBeenCalled();
  });
});

/** A drag under way: it rests on a target, then lets go there or gives up. */
interface Lifted {
  readonly over: (target: HTMLElement, x?: number) => void;
  readonly drop: () => void;
  readonly cancel: () => void;
}

function liftByMouse(source: HTMLElement, offset = 5): Lifted {
  layOut(true);
  let x = 100;
  let y = targetY(source, 10);
  mouseAt("pointerDown", source, y);
  y -= 9;
  mouseAt("pointerMove", source, y);
  return {
    over: (target, at = 100) => {
      layOut(true);
      x = at;
      y = targetY(target, offset);
      mouseAt("pointerMove", document.body, y, x);
    },
    drop: () => {
      mouseAt("pointerUp", document.body, y, x);
    },
    cancel: () => {
      fireEvent.keyDown(document.body, { key: "Escape" });
      mouseAt("pointerUp", document.body, y, x);
    },
  };
}

/** Needs fake timers, for the long press. The menu it opens gives way. */
function liftByFinger(source: HTMLElement, offset = 5): Lifted {
  layOut(true);
  let x = 100;
  let y = targetY(source, 10);
  touchAt("touchStart", source, y);
  act(() => {
    vi.advanceTimersByTime(400);
  });
  touchAt("touchMove", source, y, { x: x + 10 });
  return {
    over: (target, at = 100) => {
      layOut(true);
      x = at;
      y = targetY(target, offset);
      touchAt("touchMove", source, y, { x });
    },
    drop: () => {
      touchAt("touchEnd", source, y, { x });
    },
    cancel: () => {
      fireEvent.keyDown(document.body, { key: "Escape" });
      touchAt("touchEnd", source, y, { x });
    },
  };
}

describe("Roster pinned divider", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  /** The same tree with only the chats of `ids` pinned. */
  const pinning = (...ids: readonly number[]): ChatTree => ({
    ...tree,
    chats: tree.chats.map((each) => ({
      ...each,
      pinned: ids.includes(each.id),
    })),
  });
  const pin = (id: number, pinned: boolean) => ({ op: "pin", id, pinned });
  const launch = () => row(/^Launch plan,/u);
  const divider = () =>
    screen.queryByRole("separator", { name: "Pinned chats" });
  const headings = () => screen.queryAllByRole("heading", { name: "Pinned" });
  const heading = () => screen.getByRole("heading", { name: "Pinned" });
  /** The areas that pin (true) or unpin a chat, from the top. */
  const areas = (pinned: boolean) =>
    document.querySelectorAll<HTMLElement>(
      `[data-pin-target="${String(pinned)}"]`,
    );
  /** Rows and areas as they stand below each other. */
  const layout = () =>
    Array.from(
      document.querySelectorAll<HTMLElement>(
        "[data-pin-target], [data-tree-row]",
      ),
      (each) => each.dataset["treeRow"] ?? each.dataset["pinTarget"],
    );

  it("parts the pinned chats from the rest only while there are both", () => {
    const { update } = show();
    expect(divider()).toBeInTheDocument();
    expect(layout().join(" ")).toBe(
      "true c:31 c:20 true false c:30 f:5 c:40 c:41 false",
    );

    update({ ...pinning(20, 30, 31, 40, 41), folders: [] });
    expect(screen.queryByRole("list", { name: "Open chats" })).toBeNull();
    expect(divider()).toBeNull();

    update(pinning());
    expect(divider()).toBeNull();
    expect(headings()).toEqual([]);
  });

  it("shows no line or drop area among search results", () => {
    show();
    fireEvent.change(screen.getByRole("searchbox", { name: "Search chats" }), {
      target: { value: "plan" },
    });
    expect(launch()).toBeInTheDocument();
    expect(divider()).toBeNull();
    expect(layout()).toEqual(["r:31"]);
  });

  it("opens no area to pin the first chat for one that is only cut", () => {
    show(undefined, pinning());
    fireEvent.keyDown(trip(), { key: "x", ctrlKey: true });
    expect(trip()).toHaveAttribute("data-source", "true");
    expect(headings()).toEqual([]);
    expect(divider()).toBeNull();
  });

  describe.each([
    ["mouse", liftByMouse],
    ["finger", liftByFinger],
  ])("by %s", (_, lift) => {
    const start = (shown: ChatTree) => {
      const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
      const { update } = show(changeTree, shown);
      return {
        changeTree,
        update,
        changes: () => changeTree.mock.calls.map(([change]) => change),
      };
    };

    it("only pins a chat dropped on the heading or just above the line", () => {
      const { changes } = start(tree);
      for (const area of areas(true)) {
        const drag = lift(notes());
        drag.over(area);
        drag.drop();
      }
      // Neither moved out of its folder nor put in another place.
      expect(changes()).toEqual([pin(40, true), pin(40, true)]);
      expect(notes()).not.toHaveAttribute("data-source");
    });

    it("only unpins a chat dropped just below the line or under the list", () => {
      const { changes, update } = start(pinning(40));
      expect(keysOf("Pinned chats")).toEqual(["c:40"]);
      for (const area of areas(false)) {
        const drag = lift(notes());
        drag.over(area);
        drag.drop();
      }
      expect(changes()).toEqual([pin(40, false), pin(40, false)]);

      // Back in the folder it was in all along.
      update(pinning());
      const folder = screen.getByRole("group", { name: "Work contents" });
      expect(folder).toContainElement(notes());
    });

    it("unpins into the empty space when every chat is pinned", () => {
      const { changes } = start({
        ...pinning(20, 30, 31, 40, 41),
        folders: [],
      });
      for (const area of areas(false)) {
        const drag = lift(trip());
        expect(divider()).toBeInTheDocument();
        drag.over(area);
        drag.drop();
      }
      expect(changes()).toEqual([pin(41, false), pin(41, false)]);
    });

    it("opens an area for the first pin while a chat is dragged", () => {
      const { changes, update } = start(pinning());
      const drag = lift(trip());
      expect(divider()).toBeInTheDocument();
      drag.over(heading());
      drag.drop();
      expect(changes()).toEqual([pin(41, true)]);
      expect(headings()).toEqual([]);

      update(pinning(41));
      expect(keysOf("Pinned chats")).toEqual(["c:41"]);
      expect(headings()).toHaveLength(1);
      expect(divider()).toBeInTheDocument();
    });

    it("closes that area and pins nothing when the drag gives up or ends elsewhere", () => {
      const { changes } = start(pinning());
      const canceled = lift(trip());
      canceled.over(heading());
      canceled.cancel();
      expect(headings()).toEqual([]);
      expect(trip()).not.toHaveAttribute("data-source");

      const missed = lift(trip());
      missed.over(heading());
      missed.over(row("Organize"));
      missed.drop();
      expect(headings()).toEqual([]);
      expect(changes()).toEqual([]);
    });

    it("changes nothing for a chat dropped on the side it is on", () => {
      const { changes } = start(tree);
      for (const [side, held] of [
        [true, launch],
        [false, trip],
      ] as const) {
        for (const area of areas(side)) {
          const drag = lift(held());
          drag.over(area);
          drag.drop();
        }
      }
      expect(changes()).toEqual([]);
    });

    it("neither pins a folder nor opens an area for it", () => {
      const { changes, update } = start(tree);
      for (const area of [...areas(true), ...areas(false)]) {
        const drag = lift(work());
        drag.over(area);
        drag.drop();
      }
      expect(changes()).toEqual([]);

      update(pinning());
      lift(work());
      expect(work()).toHaveAttribute("data-source", "true");
      expect(headings()).toEqual([]);
      expect(divider()).toBeNull();
    });

    it("still puts a chat in its place among the pinned rows", () => {
      const { changeTree } = start(tree);
      const drag = lift(trip());
      drag.over(launch());
      drag.drop();
      expect(changeTree).toHaveBeenCalledExactlyOnceWith(pin(41, true), {
        op: "reorder",
        kind: "chat",
        id: 41,
        target_kind: "chat",
        target_id: 31,
        after: false,
      });
    });

    it("follows what another device does to the chat meanwhile", () => {
      const { changes, update } = start(pinning());
      const pinned = lift(trip());
      // Its row stands in another list now, the old one is gone.
      update(pinning(41));
      pinned.over(heading());
      pinned.drop();
      expect(changes()).toEqual([]);
      expect(trip()).not.toHaveAttribute("data-source");

      update(pinning());
      const archived = lift(trip());
      expect(headings()).toHaveLength(1);
      update({
        ...pinning(),
        chats: pinning().chats.map((each) =>
          each.id === 41 ? { ...each, archived: true } : each,
        ),
      });
      expect(headings()).toEqual([]);
      archived.drop();
      expect(changes()).toEqual([]);
    });
  });
});
