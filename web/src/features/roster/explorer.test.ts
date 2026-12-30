import { describe, expect, it } from "vitest";

import type { Bot, ChatFolder, ChatRoom, ChatTree } from "../connection";
import type { SharedThread } from "../people/threads";
import {
  archiveIndex,
  chatLabel,
  explore,
  folderFaces,
  isUnusedPrimary,
  itemKey,
  keyItem,
  landingChanges,
  landingRow,
  recipients,
  search,
  type ChatState,
  type Section,
} from "./explorer";

const bots: readonly Bot[] = [
  { id: 1, name: "Research", sessionId: 11n },
  { id: 2, name: "Inbox", sessionId: 12n },
];
const names = new Map(bots.map((bot) => [bot.id, bot.name]));

function chat(id: number, extra: Partial<ChatRoom> = {}): ChatRoom {
  return {
    id,
    botId: 1,
    members: [],
    title: `Chat ${String(id)}`,
    folderId: null,
    pinned: false,
    archived: false,
    activity: 0,
    ...extra,
  };
}

function folder(id: number, extra: Partial<ChatFolder> = {}): ChatFolder {
  return { id, title: `F${String(id)}`, archived: false, ...extra };
}

const view = (tree: ChatTree, states = new Map<number, ChatState>()) =>
  explore(tree, bots, states);

describe("chatLabel", () => {
  it("puts a title of its own before the bot, and only the default title away", () => {
    const label = (extra: Partial<ChatRoom>) =>
      chatLabel(chat(1, extra), names);

    expect(label({ title: "Plans" })).toEqual({
      heading: "Plans",
      aside: "Research",
    });
    expect(label({ title: "New chat" })).toEqual({
      heading: "New chat",
      aside: "Research",
    });
    expect(label({ title: "General" })).toEqual({ heading: "Research" });
    // A group goes by its title, whatever that is.
    expect(label({ title: "General", members: [1, 2] })).toEqual({
      heading: "General",
      aside: "Research, Inbox",
    });
  });
});

describe("archiveIndex", () => {
  it("hides archived items and the chats in an archived folder", () => {
    const index = archiveIndex([folder(1, { archived: true }), folder(2)]);

    expect([1, 2, null].map(index.hiddenFolder)).toEqual([true, false, false]);
    expect(
      [
        chat(20, { folderId: 1 }),
        chat(21, { folderId: 2 }),
        chat(22, { folderId: 2, archived: true }),
        // Its folder is gone.
        chat(23, { folderId: 99 }),
      ].map(index.hiddenChat),
    ).toEqual([true, false, true, false]);
  });
});

describe("nested folders", () => {
  const tree: ChatTree = {
    folders: [
      folder(3, { title: "Design", parentId: 2 }),
      folder(2, { title: "Autumn", parentId: 1 }),
      folder(1, { title: "Projects" }),
      folder(4, { parentId: 1 }),
    ],
    chats: [
      chat(20, { folderId: 1 }),
      chat(21, { folderId: 2 }),
      chat(22, { folderId: 3 }),
      chat(23, { folderId: 3, pinned: true }),
      chat(24, { folderId: 3, archived: true }),
      chat(25),
    ],
    order: [
      { kind: "chat", id: 25 },
      { kind: "folder", id: 4 },
      { kind: "chat", id: 20 },
      { kind: "folder", id: 1 },
      { kind: "chat", id: 21 },
      { kind: "folder", id: 2 },
      { kind: "folder", id: 3 },
      { kind: "chat", id: 22 },
      { kind: "chat", id: 23 },
    ],
  };

  it("respects manual order in each section and searches the full path", () => {
    const explorer = view(tree);
    const keys = (section: Section) => explorer.items(section).map(itemKey);
    expect(keys("pinned")).toEqual(["c:23"]);
    expect(keys("loose")).toEqual(["c:25", "f:1"]);
    expect(keys(1)).toEqual(["f:4", "c:20", "f:2"]);
    expect(keys(2)).toEqual(["c:21", "f:3"]);
    expect(keys(3)).toEqual(["c:22"]);
    expect(
      search(explorer, names, "projects design autumn").map((item) => item.id),
    ).toEqual([23, 22]);
  });

  it("rolls up only visible, unpinned chat states to every ancestor", () => {
    const { busy } = view(
      tree,
      new Map<number, ChatState>([
        [3, "waiting"], // A folder ID is not a chat ID.
        [20, "thinking"],
        [21, "asking"],
        [22, "working"],
        [23, "waiting"],
        [24, "waiting"],
      ]),
    );
    expect(busy.get(1)).toBe("asking");
    expect(busy.get(2)).toBe("asking");
    expect(busy.get(3)).toBe("working");
    expect(busy.has(4)).toBe(false);
  });

  it("hides whole archived subtrees, including pins, search and activity", () => {
    const archived = view(
      {
        ...tree,
        folders: tree.folders.map((item) => ({
          ...item,
          archived: item.id === 2,
        })),
      },
      new Map([[22, "waiting"]]),
    );
    expect(archived.items(1).map(itemKey)).toEqual(["f:4", "c:20"]);
    expect(archived.folders.has(3)).toBe(false);
    expect(archived.items("pinned")).toEqual([]);
    expect(search(archived, names, "Design")).toEqual([]);
    expect(archived.busy.has(1)).toBe(false);
  });
});

describe("isUnusedPrimary", () => {
  const general = { title: "General" };

  it("holds only for a primary chat nobody used or changed", () => {
    expect(isUnusedPrimary(chat(11, general), bots)).toBe(true);
    // Any activity counts, such as a bot's handoff.
    expect(isUnusedPrimary(chat(11, { ...general, activity: 4 }), bots)).toBe(
      false,
    );
    expect(isUnusedPrimary(chat(11, { title: "Taxes" }), bots)).toBe(false);
    expect(isUnusedPrimary(chat(11, { ...general, pinned: true }), bots)).toBe(
      false,
    );
    expect(isUnusedPrimary(chat(11, { ...general, folderId: 1 }), bots)).toBe(
      false,
    );
    // A chat someone made stays, whatever its title.
    expect(isUnusedPrimary(chat(40, general), bots)).toBe(false);
    expect(
      isUnusedPrimary(chat(41, { ...general, members: [1, 2] }), bots),
    ).toBe(false);
  });
});

describe("recipients", () => {
  it("names the bot, or every participant with the lead first", () => {
    expect(recipients(chat(20), names)).toEqual({
      botIds: [1],
      names: ["Research"],
    });
    expect(recipients(chat(30, { botId: 2, members: [1, 2] }), names)).toEqual({
      botIds: [2, 1],
      names: ["Inbox", "Research"],
    });
  });
});

/** Folder 1 holds 20 and 21, folder 2 nothing; 30 is pinned from folder 1. */
const shelf: ChatTree = {
  folders: [folder(1), folder(2), folder(3, { archived: true })],
  chats: [
    chat(11, { title: "General" }),
    chat(20, { folderId: 1 }),
    chat(21, { folderId: 1, members: [1, 2] }),
    chat(30, { folderId: 1, pinned: true }),
    chat(31, { pinned: true }),
    chat(40, { botId: 2 }),
    chat(41),
    chat(42, { archived: true }),
    chat(43, { folderId: 3, pinned: true }),
  ],
  order: [
    { kind: "chat", id: 31 },
    { kind: "chat", id: 21 },
    { kind: "chat", id: 40 },
    { kind: "folder", id: 1 },
    { kind: "chat", id: 20 },
    { kind: "chat", id: 30 },
    { kind: "folder", id: 2 },
    { kind: "chat", id: 41 },
  ],
};

describe("explore", () => {
  const keys = (tree: ChatTree, section: Section) =>
    view(tree).items(section).map(itemKey);

  it("shows every bot's chats once each, in the shared order", () => {
    expect(keys(shelf, "pinned")).toEqual(["c:31", "c:30"]);
    expect(keys(shelf, "loose")).toEqual(["c:40", "f:1", "f:2", "c:41"]);
    expect(keys(shelf, 1)).toEqual(["c:21", "c:20"]);
    expect(keys(shelf, 2)).toEqual([]);
    expect(keys(shelf, 3)).toEqual([]);
  });

  it("puts items the order misses first, the newest leading", () => {
    const tree: ChatTree = {
      folders: [],
      chats: [chat(40), chat(41), chat(42, { folderId: 99 })],
      order: [{ kind: "chat", id: 40 }],
    };
    expect(keys(tree, "loose")).toEqual(["c:42", "c:41", "c:40"]);
  });

  it("shows a folder the most urgent busy state of its unpinned chats", () => {
    const { busy } = view(
      shelf,
      new Map<number, ChatState>([
        [20, "thinking"],
        [21, "working"],
        [30, "waiting"],
        [40, "waiting"],
      ]),
    );
    expect(Array.from(busy)).toEqual([[1, "working"]]);
  });

  it("puts a waiting question above work, but below an approval", () => {
    const states = new Map<number, ChatState>([
      [20, "asking"],
      [21, "working"],
    ]);
    expect(Array.from(view(shelf, states).busy)).toEqual([[1, "asking"]]);
    states.set(21, "waiting");
    expect(Array.from(view(shelf, states).busy)).toEqual([[1, "waiting"]]);
  });
});

describe("forks", () => {
  const fork = (chatId: number) => ({ fork: { chatId, cursor: 1n, end: 2n } });
  /** 50 and 52 are forks of 40, 51 one of 50; 53 and 54 left their source. */
  const tree: ChatTree = {
    folders: [folder(1)],
    chats: [
      chat(40),
      chat(41),
      chat(50, fork(40)),
      chat(51, fork(50)),
      chat(52, fork(40)),
      chat(53, { ...fork(40), folderId: 1 }),
      chat(54, fork(7)),
    ],
    order: [54, 52, 41, 51, 50, 40].map((id) => ({ kind: "chat", id })),
  };
  const explorer = view(tree);
  const c = (id: number) => ({ kind: "chat", id }) as const;
  const place = (id: number, beside: number, after: boolean) =>
    landingChanges(explorer, c(id), {
      section: "loose",
      beside: c(beside),
      after,
    });
  const reorder = (id: number, target: number, after: boolean) => [
    {
      op: "reorder",
      ...c(id),
      target_kind: "chat",
      target_id: target,
      after,
    },
  ];

  it("follow their source where it stands, the newest first", () => {
    expect(explorer.items("loose").map(itemKey)).toEqual([
      "f:1",
      "c:54",
      "c:41",
      "c:40",
      "c:52",
      "c:50",
      "c:51",
    ]);
    expect(explorer.items(1).map(itemKey)).toEqual(["c:53"]);
    expect([51, 53, 54].map((id) => explorer.headOf(c(id)).id)).toEqual([
      40, 53, 54,
    ]);
  });

  it("are rows like any other once their source is hidden, and leave it when they are", () => {
    const chats = (hidden: number) =>
      tree.chats.map((each) =>
        each.id === hidden ? { ...each, hidden: true } : each,
      );
    const loose = (hidden: number) =>
      view({ ...tree, chats: chats(hidden) })
        .items("loose")
        .map(itemKey);
    expect(loose(40)).toEqual(["f:1", "c:54", "c:52", "c:41", "c:50", "c:51"]);
    expect(loose(50)).toEqual(["f:1", "c:54", "c:41", "c:51", "c:40", "c:52"]);
  });

  it("are not parted from it by what lands between them", () => {
    // Below any of the family is below all of it.
    expect(place(54, 40, true)).toEqual(reorder(54, 40, true));
    expect(place(54, 52, false)).toEqual(reorder(54, 40, true));
    expect(landingRow(explorer, c(40), true)).toEqual({
      item: c(51),
      after: true,
    });
    expect(place(54, 40, false)).toEqual(reorder(54, 40, false));
    // The next chat is there already; its own family is no place for one.
    expect(place(41, 40, false)).toEqual([]);
    expect(place(40, 51, true)).toEqual([]);
    // A fork has its place under its source, but can leave for a folder.
    expect(place(52, 41, false)).toEqual([]);
    expect(
      landingChanges(explorer, c(52), {
        section: 1,
        beside: null,
        after: false,
      }),
    ).toEqual([{ op: "move", ...c(52), folder_id: 1 }]);
  });
});

describe("shared rooms", () => {
  const thread = (id: string): SharedThread => ({
    id,
    title: id,
    avatar: "",
    summary: "",
    search: id,
    pending: false,
    unread: 0,
  });
  const first = { kind: "room", id: 1 } as const;
  const second = { kind: "room", id: 2 } as const;
  const parent = { kind: "folder", id: 1 } as const;
  const tree: ChatTree = {
    folders: [folder(1), folder(2, { parentId: 1 })],
    chats: [chat(1), chat(2, { folderId: 1 })],
    rooms: [
      { id: 1, roomId: "group-a" },
      { id: 2, roomId: "group-b" },
      { id: 3, roomId: "gone" },
      { id: 4, roomId: "closed" },
    ],
    order: [
      parent,
      first,
      second,
      { kind: "room", id: 3 },
      { kind: "chat", id: 1 },
    ],
  };
  const threads = [
    { ...thread("group-b"), pending: true },
    thread("new"),
    thread("group-a"),
    { ...thread("closed"), closed: true },
  ];
  const explorer = explore(tree, bots, new Map(), threads);

  it("joins visible threads to the private order without confusing IDs or search rows", () => {
    expect(explorer.items("loose").map(itemKey)).toEqual([
      "f:1",
      "room:1",
      "room:2",
      "c:1",
    ]);
    expect(explorer.rooms.get(1)?.id).toBe("group-a");
    expect(explorer.rooms.get(2)?.id).toBe("group-b");
    expect(explorer.sectionOf({ kind: "room", id: 3 })).toBeNull();
    expect(explorer.sectionOf(first)).toBe("loose");
    expect(explorer.rooms.has(4)).toBe(false);
    expect(keyItem(itemKey(first))).toEqual(first);
    expect(keyItem("r:1")).toBeNull();
    expect(view(tree).items("loose").map(itemKey)).toEqual(["f:1", "c:1"]);
  });

  it("crosses a folder or another room without changing membership", () => {
    expect(
      landingChanges(explorer, first, {
        section: "loose",
        beside: parent,
        after: false,
      }),
    ).toEqual([
      {
        op: "reorder",
        ...first,
        target_kind: "folder",
        target_id: 1,
        after: false,
      },
    ]);
    expect(
      landingChanges(explorer, first, {
        section: "loose",
        beside: second,
        after: true,
      }),
    ).toEqual([
      {
        op: "reorder",
        ...first,
        target_kind: "room",
        target_id: 2,
        after: true,
      },
    ]);
    expect(
      landingChanges(explorer, first, {
        section: "loose",
        beside: second,
        after: false,
      }),
    ).toEqual([]);
  });

  const child = { kind: "folder", id: 2 } as const;
  const nested: ChatTree = {
    ...tree,
    folders: [...tree.folders, folder(3, { parentId: 2 })],
    chats: [chat(1, { folderId: 2 }), chat(2, { folderId: 1 })],
    rooms: [
      { id: 1, roomId: "group-a", folderId: 2 },
      { id: 2, roomId: "group-b", folderId: 2 },
    ],
    order: [first, { kind: "folder", id: 3 }, { kind: "chat", id: 1 }, second],
  };
  const filed = explore(nested, bots, new Map(), threads);

  it("shows a folder's first three bots, each once, at any depth", () => {
    const shared = [
      // The user's own bot, also in a chat here, and one of someone else.
      {
        ...thread("group-a"),
        bots: ["Inbox", "Maple"],
        botIds: [2, undefined],
      },
      thread("group-b"),
    ];
    const keys = (rooms: readonly SharedThread[], id: number) =>
      folderFaces(explore(nested, bots, new Map(), rooms), names, id).map(
        ({ key }) => key,
      );
    expect(keys(shared, 1)).toEqual(["b:2", "n:Maple", "b:1"]);
    expect(keys([], 1)).toEqual(["b:1"]);
    expect(keys(shared, 3)).toEqual([]);
  });

  it("shows a shared room without a bot by its first person", () => {
    const room = {
      ...thread("group-a"),
      peers: [
        { id: "r1", name: "Robin", avatar: "" },
        { id: "k1", name: "Kim", avatar: "" },
      ],
    };
    expect(
      folderFaces(explore(nested, bots, new Map(), [room]), names, 2),
    ).toEqual([
      { key: "p:r1", name: "Robin", avatar: "" },
      { key: "b:1", name: "Research", botId: 1 },
    ]);
  });

  it("keeps the mixed sibling order in subfolders and hides archived branches", () => {
    expect(filed.items("loose")).toEqual([parent]);
    expect(filed.items(2).map(itemKey)).toEqual([
      "room:1",
      "f:3",
      "c:1",
      "room:2",
    ]);
    expect(filed.sectionOf(second)).toBe(2);
    const hidden = explore(
      {
        ...nested,
        folders: nested.folders.map((f) => ({ ...f, archived: f.id === 1 })),
      },
      bots,
      new Map(),
      threads,
    );
    expect(hidden.items("loose")).toEqual([]);
    expect(hidden.items(2)).toEqual([]);
    expect(hidden.rooms.size).toBe(0);
    expect(hidden.sectionOf(first)).toBeNull();
    expect(
      landingChanges(hidden, first, {
        section: "loose",
        beside: null,
        after: false,
      }),
    ).toEqual([]);
  });

  it("files a room at any depth but never pins it even when chat IDs match", () => {
    const into = (section: Section) => ({
      section,
      beside: null,
      after: false,
    });
    expect(landingChanges(explorer, first, into(2))).toEqual([
      { op: "move", ...first, folder_id: 2 },
    ]);
    expect(landingChanges(filed, first, into(2))).toEqual([]);
    expect(landingChanges(filed, first, into("pinned"))).toEqual([]);
    expect(landingChanges(explorer, first, into("pinned"))).toEqual([]);
  });

  it("places a room beside nested siblings or back outside its top-level folder", () => {
    expect(
      landingChanges(filed, first, { section: 2, beside: second, after: true }),
    ).toEqual([
      {
        op: "reorder",
        ...first,
        target_kind: "room",
        target_id: 2,
        after: true,
      },
    ]);
    expect(
      landingChanges(filed, first, { section: 1, beside: child, after: false }),
    ).toEqual([
      { op: "move", ...first, folder_id: 1 },
      {
        op: "reorder",
        ...first,
        target_kind: "folder",
        target_id: 2,
        after: false,
      },
    ]);
    expect(
      landingChanges(filed, first, {
        section: "loose",
        beside: parent,
        after: true,
      }),
    ).toEqual([
      { op: "move", ...first, folder_id: null },
      {
        op: "reorder",
        ...first,
        target_kind: "folder",
        target_id: 1,
        after: true,
      },
    ]);
  });

  it("can bring a nested chat or folder out beside a room", () => {
    for (const kind of ["chat", "folder"] as const) {
      expect(
        landingChanges(
          explorer,
          { kind, id: 2 },
          {
            section: "loose",
            beside: second,
            after: true,
          },
        ),
      ).toEqual([
        { op: "move", kind, id: 2, folder_id: null },
        {
          op: "reorder",
          kind,
          id: 2,
          target_kind: "room",
          target_id: 2,
          after: true,
        },
      ]);
    }
  });
});

describe("landingChanges", () => {
  const explorer = view(shelf);
  const chatItem = (id: number) => ({ kind: "chat", id }) as const;
  const folderItem = (id: number) => ({ kind: "folder", id }) as const;

  it("moves a chat with one bot or several into a folder", () => {
    const into = { section: 2, beside: null, after: false };
    for (const id of [40, 21]) {
      expect(landingChanges(explorer, chatItem(id), into)).toEqual([
        { op: "move", kind: "chat", id, folder_id: 2 },
      ]);
    }
  });

  it("changes the section before the place when a chat lands beside another", () => {
    // Out of its folder.
    expect(
      landingChanges(explorer, chatItem(20), {
        section: "loose",
        beside: chatItem(41),
        after: true,
      }),
    ).toEqual([
      { op: "move", kind: "chat", id: 20, folder_id: null },
      {
        op: "reorder",
        kind: "chat",
        id: 20,
        target_kind: "chat",
        target_id: 41,
        after: true,
      },
    ]);
    // Among the pinned ones, which keeps its folder.
    expect(
      landingChanges(explorer, chatItem(20), {
        section: "pinned",
        beside: chatItem(31),
        after: false,
      }).map((change) => change.op),
    ).toEqual(["pin", "reorder"]);
    // Back from there into the folder it is still in.
    expect(
      landingChanges(explorer, chatItem(30), {
        section: 1,
        beside: null,
        after: false,
      }),
    ).toEqual([{ op: "pin", id: 30, pinned: false }]);
  });

  it("reorders within a section only where the place changes", () => {
    const below = (id: number) => ({
      section: "loose" as const,
      beside: folderItem(id),
      after: true,
    });
    expect(landingChanges(explorer, folderItem(1), below(2))).toEqual([
      {
        op: "reorder",
        kind: "folder",
        id: 1,
        target_kind: "folder",
        target_id: 2,
        after: true,
      },
    ]);
    // Already right below it, and itself.
    expect(landingChanges(explorer, folderItem(2), below(1))).toEqual([]);
    expect(landingChanges(explorer, folderItem(1), below(1))).toEqual([]);
  });

  const into = (section: Section) => ({ section, beside: null, after: false });

  it("moves folders into a parent, between parents and back to the root", () => {
    const nested = view({
      ...shelf,
      folders: [folder(1), folder(2), folder(3, { parentId: 1 })],
    });
    expect(landingChanges(explorer, folderItem(2), into(1))).toEqual([
      { op: "move", kind: "folder", id: 2, folder_id: 1 },
    ]);
    expect(landingChanges(nested, folderItem(3), into(2))).toEqual([
      { op: "move", kind: "folder", id: 3, folder_id: 2 },
    ]);
    expect(
      landingChanges(nested, folderItem(3), {
        section: "loose",
        beside: folderItem(1),
        after: true,
      }),
    ).toEqual([
      { op: "move", kind: "folder", id: 3, folder_id: null },
      {
        op: "reorder",
        kind: "folder",
        id: 3,
        target_kind: "folder",
        target_id: 1,
        after: true,
      },
    ]);
  });

  it("rejects cycles and counts hidden children toward the depth limit", () => {
    const nested = view({
      folders: [
        folder(1),
        ...Array.from({ length: 6 }, (_, i) =>
          folder(i + 2, { parentId: i + 1 }),
        ),
        folder(10),
        folder(11, { parentId: 10, archived: true }),
      ],
      chats: [],
    });
    expect(landingChanges(nested, folderItem(1), into(1))).toEqual([]);
    expect(landingChanges(nested, folderItem(1), into(7))).toEqual([]);
    expect(landingChanges(nested, folderItem(10), into(7))).toEqual([]);
    expect(landingChanges(nested, folderItem(10), into(6))).toEqual([
      { op: "move", kind: "folder", id: 10, folder_id: 6 },
    ]);
  });

  it("keeps folders out of pins and refuses hidden items and places", () => {
    expect(landingChanges(explorer, folderItem(2), into(3))).toEqual([]);
    expect(landingChanges(explorer, folderItem(2), into("pinned"))).toEqual([]);
    expect(landingChanges(explorer, chatItem(40), into(3))).toEqual([]);
    expect(landingChanges(explorer, chatItem(40), into(99))).toEqual([]);
    expect(landingChanges(explorer, chatItem(42), into(1))).toEqual([]);
    expect(landingChanges(explorer, chatItem(20), into(1))).toEqual([]);
  });
});

describe("search", () => {
  it("matches titles, recipients, and folders of shown chats", () => {
    const explorer = view({
      folders: [
        folder(1, { title: "Taxes" }),
        folder(2, { title: "Taxes 2019", archived: true }),
      ],
      chats: [
        chat(11, { title: "General" }),
        chat(12, { botId: 2, title: "General", activity: 3 }),
        chat(20, { title: "Receipts", folderId: 1 }),
        chat(21, { title: "Receipts kept", folderId: 1, archived: true }),
        chat(22, { title: "Receipts old", folderId: 2 }),
        chat(30, {
          title: "Standup",
          members: [1, 2],
          activity: 5,
        }),
        chat(40, { title: "회의".normalize("NFD") }),
      ],
    });
    const ids = (query: string) =>
      search(explorer, names, query).map((found) => found.id);

    expect(ids("taxes")).toEqual([20]);
    expect(ids("RECEIPTS")).toEqual([20]);
    // The most recent first.
    expect(ids("inbox")).toEqual([30, 12]);
    // The first bot's General was never used.
    expect(ids("general")).toEqual([12]);
    expect(ids("inbox stand")).toEqual([30]);
    expect(ids("회의")).toEqual([40]);
    expect(ids("   ")).toEqual([]);
  });
});
