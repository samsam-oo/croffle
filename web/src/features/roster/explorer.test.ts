import { describe, expect, it } from "vitest";

import type { Bot, ChatFolder, ChatRoom, ChatTree } from "../connection";
import {
  canDrop,
  explore,
  search,
  type ChatState,
  type Dragged,
} from "./explorer";

const bots: readonly Bot[] = [
  { id: 1, name: "Research", sessionId: 11n },
  { id: 2, name: "Inbox", sessionId: 12n },
];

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
  return {
    id,
    botId: 1,
    parentId: null,
    title: `F${String(id)}`,
    archived: false,
    ...extra,
  };
}

describe("explore", () => {
  it("moves an archived folder with everything under it to the archive", () => {
    const pinnedInArchive = chat(20, { folderId: 2, pinned: true });
    const tree: ChatTree = {
      folders: [folder(1, { archived: true }), folder(2, { parentId: 1 })],
      chats: [
        chat(11),
        pinnedInArchive,
        chat(21, { folderId: 2, archived: true }),
      ],
    };
    const explorer = explore(tree, bots, new Map());

    expect(explorer.folderChildren({ scope: 1, folderId: null })).toEqual([
      tree.folders[0],
    ]);
    expect(explorer.archive.folders.map((f) => f.id)).toEqual([1]);
    // Under an archived folder: neither its own archive entry nor a pin.
    expect(explorer.archive.chats).toEqual([]);
    expect(explorer.pinned).toEqual([]);
    expect(explorer.ancestors(pinnedInArchive)).toEqual([
      "s:archive",
      "f:1",
      "f:2",
    ]);
  });

  it("shows the most urgent busy state on every row above a chat", () => {
    const tree: ChatTree = {
      folders: [folder(1), folder(2, { parentId: 1 })],
      chats: [
        chat(11),
        chat(20, { folderId: 2 }),
        chat(30, { botId: 1, members: [1, 2], pinned: true }),
      ],
    };
    const explorer = explore(
      tree,
      bots,
      new Map<number, ChatState>([
        [11, "thinking"],
        [20, "waiting"],
        [30, "working"],
      ]),
    );

    expect(explorer.busy.get("f:2")).toBe("waiting");
    expect(explorer.busy.get("b:1")).toBe("waiting");
    expect(explorer.busy.get("s:bots")).toBe("waiting");
    expect(explorer.busy.get("s:groups")).toBe("working");
    expect(explorer.busy.get("s:pinned")).toBe("working");
    expect(explorer.busy.has("b:2")).toBe(false);
  });
});

describe("canDrop", () => {
  const tree: ChatTree = {
    folders: [
      folder(1),
      folder(2, { parentId: 1 }),
      folder(3, { botId: 2 }),
      folder(4, { botId: null }),
    ],
    chats: [chat(11), chat(30, { members: [1, 2] })],
  };
  const explorer = explore(tree, bots, new Map());

  it("keeps chats and folders within their own scope", () => {
    expect(
      canDrop(
        explorer,
        tree,
        { kind: "chat", id: 11 },
        { scope: 1, folderId: 2 },
      ),
    ).toBe(true);
    expect(
      canDrop(
        explorer,
        tree,
        { kind: "chat", id: 11 },
        { scope: 2, folderId: 3 },
      ),
    ).toBe(false);
    expect(
      canDrop(
        explorer,
        tree,
        { kind: "chat", id: 30 },
        { scope: null, folderId: 4 },
      ),
    ).toBe(true);
    expect(
      canDrop(
        explorer,
        tree,
        { kind: "chat", id: 30 },
        { scope: 1, folderId: null },
      ),
    ).toBe(false);
    // Already there.
    expect(
      canDrop(
        explorer,
        tree,
        { kind: "chat", id: 11 },
        { scope: 1, folderId: null },
      ),
    ).toBe(false);
  });

  it("never drops a folder into itself or below itself", () => {
    expect(
      canDrop(
        explorer,
        tree,
        { kind: "folder", id: 1 },
        { scope: 1, folderId: 1 },
      ),
    ).toBe(false);
    expect(
      canDrop(
        explorer,
        tree,
        { kind: "folder", id: 1 },
        { scope: 1, folderId: 2 },
      ),
    ).toBe(false);
    expect(
      canDrop(
        explorer,
        tree,
        { kind: "folder", id: 2 },
        { scope: 1, folderId: null },
      ),
    ).toBe(true);
  });

  it("refuses archived, missing, and stale items and places", () => {
    const shelf: ChatTree = {
      folders: [folder(1), folder(5, { archived: true }), folder(6)],
      chats: [
        chat(11),
        chat(12, { archived: true }),
        chat(13, { folderId: 5 }),
        // Its folder is gone: it shows at the top level already.
        chat(14, { folderId: 99 }),
      ],
    };
    const view = explore(shelf, bots, new Map());
    const drop = (dragged: Dragged, folderId: number | null) =>
      canDrop(view, shelf, dragged, { scope: 1, folderId });

    expect(drop({ kind: "chat", id: 11 }, 1)).toBe(true);
    expect(drop({ kind: "chat", id: 11 }, 5)).toBe(false);
    expect(drop({ kind: "chat", id: 11 }, 99)).toBe(false);
    expect(drop({ kind: "chat", id: 12 }, 1)).toBe(false);
    expect(drop({ kind: "chat", id: 13 }, 1)).toBe(false);
    expect(drop({ kind: "chat", id: 14 }, null)).toBe(false);
    expect(drop({ kind: "chat", id: 99 }, 1)).toBe(false);
    expect(drop({ kind: "folder", id: 5 }, 1)).toBe(false);
    expect(drop({ kind: "folder", id: 6 }, 5)).toBe(false);
    expect(drop({ kind: "folder", id: 98 }, 1)).toBe(false);
  });

  it("refuses a drop that would nest folders deeper than eight levels", () => {
    const chain = Array.from({ length: 8 }, (_, index) =>
      folder(index + 1, { parentId: index === 0 ? null : index }),
    );
    const deep: ChatTree = { folders: [...chain, folder(9)], chats: [] };
    const view = explore(deep, bots, new Map());

    expect(
      canDrop(view, deep, { kind: "folder", id: 9 }, { scope: 1, folderId: 7 }),
    ).toBe(true);
    expect(
      canDrop(view, deep, { kind: "folder", id: 9 }, { scope: 1, folderId: 8 }),
    ).toBe(false);
  });
});

describe("search", () => {
  it("matches titles, owners, and folder paths, archived chats included", () => {
    const tree: ChatTree = {
      folders: [folder(1, { title: "Taxes" })],
      chats: [
        chat(11, { title: "General" }),
        chat(12, { title: "Receipts", folderId: 1, archived: true }),
        chat(30, { title: "Standup", members: [1, 2] }),
      ],
    };
    const explorer = explore(tree, bots, new Map());
    const names = new Map(bots.map((bot) => [bot.id, bot.name]));
    const ids = (query: string) =>
      search(explorer, tree, names, query).map((found) => found.id);

    expect(ids("taxes")).toEqual([12]);
    expect(ids("inbox")).toEqual([30]);
    expect(ids("research gen")).toEqual([11]);
    expect(ids("   ")).toEqual([]);
  });
});
