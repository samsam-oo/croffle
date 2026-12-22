import {
  createEvent,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { createRef } from "react";
import { describe, expect, it, vi } from "vitest";

import type {
  Bot,
  ChatRoom,
  ChatTree,
  Engine,
  TreeChange,
} from "../connection";
import { RequestError } from "../connection/http";
import { Roster } from "./Roster";

type ChangeTree = (change: TreeChange) => Promise<number>;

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

function show(
  changeTree: ChangeTree = vi.fn<ChangeTree>(() => Promise.resolve(1)),
  shown: ChatTree = tree,
) {
  const onSelect = vi.fn();
  const onNewChat = vi.fn();
  const selectedRef = createRef<HTMLButtonElement>();
  const view = (now: ChatTree) => {
    const engine: Engine = {
      status: "online",
      error: null,
      deviceId: 3n,
      key: "",
      bots,
      nodes: [],
      devices: [],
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
      tree: now,
      changeTree,
    };
    return (
      <Roster
        engine={engine}
        tree={now}
        selectedId={41}
        selectedRef={selectedRef}
        onSelect={onSelect}
        onNewChat={onNewChat}
        onCreateBot={vi.fn()}
      />
    );
  };
  const { rerender } = render(view(shown));
  return {
    onSelect,
    onNewChat,
    /** What a device sees once the engine's tree changed. */
    update: (next: ChatTree) => {
      rerender(view(next));
    },
  };
}

const row = (name: RegExp | string) => screen.getByRole("button", { name });
const standup = () => row(/^Standup,/u);
const notes = () => row(/^Notes,/u);
const trip = () => row(/^Trip,/u);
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

describe("Roster", () => {
  it("lists the chats of every bot side by side, each once", () => {
    show();

    expect(keysOf("Pinned chats")).toEqual(["c:31", "c:20"]);
    expect(keysOf("Open chats")).toEqual(["c:30", "f:5", "c:40", "c:41"]);
    // Who a chat talks to follows its title.
    expect(standup()).toHaveAccessibleName(/^Standup,\s*Scout, Ada$/u);
    expect(trip()).toHaveAccessibleName(/^Trip,\s*Ada$/u);
    expect(trip()).toHaveAttribute("aria-current", "true");
    // Bots are no rows of their own, nor is a primary chat nobody used.
    expect(screen.queryByRole("button", { name: "Scout" })).toBeNull();
    expect(
      screen.queryByRole("button", { name: /^General,\s*Scout/u }),
    ).toBeNull();
  });

  it("opens a chat from its row and asks for a draft from New chat, creating nothing", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>();
    const { onSelect, onNewChat } = show(changeTree);

    await user.click(standup());
    expect(onSelect).toHaveBeenCalledExactlyOnceWith(30);
    await user.click(row("New chat"));
    expect(onNewChat).toHaveBeenCalledOnce();
    expect(changeTree).not.toHaveBeenCalled();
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

  it("pins from the row's actions, which offer no move", async () => {
    const user = userEvent.setup();
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(30));
    show(changeTree);

    const menu = await menuOf(user, "Standup");
    expect(
      menu.getAllByRole("menuitem").map((item) => item.textContent),
    ).toEqual(["Open chat", "Rename", "Pin", "Archive"]);
    await user.click(menu.getByRole("menuitem", { name: "Pin" }));
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({
      op: "pin",
      id: 30,
      pinned: true,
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
});

describe("Roster organize", () => {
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

    await user.click(row("Organize"));
    // At work it keeps the focus but starts nothing more.
    expect(row("Organizing…")).toHaveAttribute("aria-disabled", "true");
    expect(row("Organizing…")).toHaveFocus();
    await user.keyboard("{Enter}");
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

    await user.click(row("Organize"));
    expect(
      await screen.findByText("No related chats found"),
    ).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Undo" })).toBeNull();
  });

  it("points to the helper model when no account can organize", async () => {
    const user = userEvent.setup();
    show(
      vi.fn<ChangeTree>(() =>
        Promise.reject(new RequestError(409, "conflict")),
      ),
    );

    await user.click(row("Organize"));
    expect(await screen.findByRole("alert")).toHaveTextContent("Helper model");
    expect(row("Organize")).toBeEnabled();
  });
});

const dataTransfer = () => ({
  setData: () => undefined,
  effectAllowed: "",
  dropEffect: "",
});

/** Fires a drag event at `y` on a row 20 pixels tall from the top. */
function dragAt(kind: "dragOver" | "drop", target: HTMLElement, y: number) {
  vi.spyOn(target, "getBoundingClientRect").mockReturnValue({
    top: 0,
    height: 20,
  } as DOMRect);
  const event = createEvent[kind](target, { dataTransfer: dataTransfer() });
  Object.defineProperty(event, "clientY", { value: y });
  fireEvent(target, event);
}

describe("Roster moves", () => {
  const edges = () =>
    Array.from(
      document.querySelectorAll<HTMLElement>("[data-edge]"),
      (edge) => edge.dataset["edge"],
    );

  it("drops a chat into the middle of a folder and beside it at its ends", () => {
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    show(changeTree);
    fireEvent.dragStart(trip(), { dataTransfer: dataTransfer() });

    dragAt("dragOver", work(), 2);
    expect(edges()).toEqual(["before"]);
    expect(work()).not.toHaveAttribute("data-drop");
    dragAt("dragOver", work(), 10);
    expect(edges()).toEqual([]);
    expect(work()).toHaveAttribute("data-drop", "true");
    dragAt("drop", work(), 10);
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({
      op: "move",
      kind: "chat",
      id: 41,
      folder_id: 5,
    });
    expect(screen.getByText("Moved Trip into Work.")).toBeInTheDocument();
    expect(work()).not.toHaveAttribute("data-drop");
  });

  it("takes a chat out of its folder to the place it is dropped at", async () => {
    const changeTree = vi.fn<ChangeTree>(() => Promise.resolve(1));
    show(changeTree);
    fireEvent.dragStart(notes(), { dataTransfer: dataTransfer() });
    dragAt("drop", standup(), 5);

    await waitFor(() => {
      expect(changeTree.mock.calls.map(([change]) => change)).toEqual([
        { op: "move", kind: "chat", id: 40, folder_id: null },
        {
          op: "reorder",
          kind: "chat",
          id: 40,
          target_kind: "chat",
          target_id: 30,
          after: false,
        },
      ]);
    });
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
    await waitFor(() => {
      expect(changeTree.mock.calls.map(([change]) => change)).toEqual([
        { op: "move", kind: "chat", id: 40, folder_id: null },
        {
          op: "reorder",
          kind: "chat",
          id: 40,
          target_kind: "folder",
          target_id: 5,
          after: true,
        },
      ]);
    });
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
