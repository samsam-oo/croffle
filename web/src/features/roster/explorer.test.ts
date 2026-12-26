import { describe, expect, it } from "vitest";

import type { Bot, ChatFolder, ChatRoom, ChatTree } from "../connection";
import {
  archiveIndex,
  explore,
  isUnusedPrimary,
  itemKey,
  landingChanges,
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
    expect(recipients(chat(20), names)).toEqual(["Research"]);
    expect(recipients(chat(30, { botId: 2, members: [1, 2] }), names)).toEqual([
      "Inbox",
      "Research",
    ]);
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

  it("keeps folders out of folders and pins, and refuses hidden items and places", () => {
    const into = (section: Section) => ({
      section,
      beside: null,
      after: false,
    });
    expect(landingChanges(explorer, folderItem(2), into(1))).toEqual([]);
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
