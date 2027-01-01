import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { beforeEach, expect, it, vi } from "vitest";

import type { ChatRoom, ChatTree, TreeChange } from "../connection";
import {
  archivedChats,
  type ArchivedChat,
  type ArchiveResult,
} from "./archive";
import { ArchivePage, ClosedChats } from "./ArchivePage";

vi.mock("./archive", () => ({ archivedChats: vi.fn() }));
const api = vi.mocked(archivedChats);
const bots = [
  { id: 1, name: "Research", sessionId: 10n },
  { id: 2, name: "Writing", sessionId: 20n },
];
const chat = (
  id: number,
  title: string,
  extra: Partial<ChatRoom> = {},
): ChatRoom => ({
  id,
  title,
  botId: 1,
  members: [],
  folderId: null,
  pinned: false,
  archived: true,
  activity: id,
  ...extra,
});
const record = (
  room: ChatRoom,
  extra: Partial<ArchivedChat> = {},
): ArchivedChat => ({
  id: room.id,
  bot_id: room.botId,
  members: room.members,
  bots: [{ id: room.botId, name: "Research" }],
  title: room.title,
  folder_id: room.folderId,
  folder_path: [],
  archived: room.archived,
  archived_by_folder: false,
  archived_at_ms: Date.now() - room.id * 1000,
  created_at_ms: 1000,
  activity: room.activity,
  message_count: 48,
  first_message_at_ms: 1000,
  last_message_at_ms: 2000,
  last_activity_at_ms: 2000,
  message_match: null,
  ...extra,
});
const page = (
  tree: ChatTree | undefined,
  changeTree?: (change: TreeChange) => Promise<number>,
  online = true,
  engineKey = "key",
) => (
  <ArchivePage
    engineKey={engineKey}
    bots={bots}
    tree={tree}
    changeTree={changeTree}
    online={online}
  />
);
const list = () => within(screen.getByRole("list", { name: "Archived" }));
/** An archived folder that is back at the press, unless `changeTree` fails. */
function Restorable({
  changeTree,
}: {
  readonly changeTree: (change: TreeChange) => Promise<number>;
}) {
  const [archived, setArchived] = useState(true);
  return page(
    { chats: [], folders: [{ id: 1, title: "Work", archived }] },
    (change) => {
      setArchived(false);
      return changeTree(change).catch((error: unknown) => {
        setArchived(true);
        throw error;
      });
    },
  );
}

beforeEach(() => {
  api.mockReset();
  api.mockResolvedValue({ chats: [], next: null });
});

it("keeps closed history readable while loading and excludes it from folder restore counts", async () => {
  const user = userEvent.setup();
  const id = "a".repeat(32);
  const renderPage = (tree?: ChatTree) => (
    <ClosedChats value={[{ id, title: "Trip" }]}>
      {page(tree, undefined, false)}
    </ClosedChats>
  );
  const { rerender } = render(renderPage());
  await user.click(list().getByRole("button", { name: /^Trip(?: |$)/u }));
  expect(
    screen.getByRole("button", { name: "View history: Trip" }),
  ).toBeEnabled();
  expect(screen.queryByText("Loading…")).not.toBeInTheDocument();
  rerender(
    renderPage({
      chats: [],
      folders: [{ id: 1, title: "Work", archived: true }],
      rooms: [
        { id: 1, roomId: id, folderId: 1 },
        { id: 2, roomId: "b".repeat(32), folderId: 1 },
      ],
    }),
  );
  await user.click(list().getByRole("button", { name: /^Work(?: |$)/u }));
  const restore = screen.getByRole("button", { name: "Restore folder: Work" });
  expect(restore).toBeDisabled();
  expect(restore).toHaveAccessibleDescription("Folder · 1 chat");
  expect(
    screen.queryByRole("button", { name: "Restore chat: Trip" }),
  ).not.toBeInTheDocument();
});

it("shows only outermost archives, excluding hidden chats and separately archived descendants from what returns", async () => {
  const user = userEvent.setup();
  const tree: ChatTree = {
    folders: [
      { id: 1, title: "Work", archived: true },
      { id: 2, title: "Plans", parentId: 1, archived: false },
      { id: 3, title: "Old", parentId: 2, archived: true },
    ],
    rooms: [
      { id: 1, roomId: "a".repeat(32), folderId: 2 },
      { id: 2, roomId: "b".repeat(32), folderId: 3 },
    ],
    chats: [
      chat(11, "Pinned", { folderId: 2, archived: false, pinned: true }),
      chat(12, "Done", { folderId: 2 }),
      chat(13, "Draft", { folderId: 3, archived: false }),
      chat(14, "Hidden", { folderId: 2, archived: false, hidden: true }),
    ],
  };
  const { rerender } = render(page(tree, undefined, false));
  expect(
    list()
      .getAllByRole("button")
      .map((button) => button.querySelector(".truncate")?.textContent),
  ).toEqual(["Work"]);
  await user.click(list().getByRole("button", { name: /^Work(?: |$)/u }));
  expect(
    screen.getByRole("button", { name: "Restore folder: Work" }),
  ).toHaveAccessibleDescription("Folder · 2 chats");
  rerender(
    page(
      {
        ...tree,
        folders: tree.folders.map((folder) =>
          folder.id === 1 ? { ...folder, archived: false } : folder,
        ),
      },
      undefined,
      false,
    ),
  );
  expect(
    list().getByRole("button", { name: /^Old(?: |$)/u }),
  ).toBeInTheDocument();
  expect(
    list().getByRole("button", { name: /^Done(?: |$)/u }),
  ).toBeInTheDocument();
  expect(list().queryByText("Hidden")).not.toBeInTheDocument();
  await user.click(list().getByRole("button", { name: /^Old(?: |$)/u }));
  expect(
    screen.getByRole("button", { name: "Restore folder: Old" }),
  ).toHaveAccessibleDescription("Folder · 2 chats · In Work › Plans");
});

it("lists a room once: closed for good, or to be restored", async () => {
  const user = userEvent.setup();
  const id = "a".repeat(32);
  const room = chat(11, "Trip", { botId: 0, room: id });
  api.mockResolvedValue({ chats: [record(room, { bots: [] })], next: null });
  const shown = (closed: boolean) => (
    <ClosedChats value={closed ? [{ id, title: "Trip" }] : []}>
      {page({ chats: [room], folders: [] })}
    </ClosedChats>
  );
  const { rerender } = render(shown(true));
  const trip = () => list().getByRole("button", { name: /^Trip(?: |$)/u });
  await user.click(trip());
  expect(
    screen.getByRole("button", { name: "View history: Trip" }),
  ).toBeEnabled();
  expect(
    screen.queryByRole("button", { name: "Restore chat: Trip" }),
  ).not.toBeInTheDocument();
  rerender(shown(false));
  await user.click(trip());
  expect(
    await screen.findByRole("button", { name: "Restore chat: Trip" }),
  ).toBeInTheDocument();
});

it("searches titles, folder paths and bot names by default without exposing message text", async () => {
  const user = userEvent.setup();
  const tree: ChatTree = {
    folders: [{ id: 1, title: "Travel", archived: false }],
    chats: [
      chat(11, "Kyoto", { folderId: 1 }),
      chat(12, "Draft", { botId: 2 }),
    ],
  };
  api.mockResolvedValue({
    chats: tree.chats.map((room) =>
      record(room, {
        message_match: {
          cursor: 1,
          bot_id: 1,
          role: "assistant",
          created_at_ms: 1,
          snippet: "Do not leak this message",
        },
      }),
    ),
    next: null,
  });
  render(page(tree));
  await user.type(
    screen.getByRole("searchbox", { name: "Search archived chats" }),
    "Travel",
  );
  expect(
    list().getByRole("button", { name: /^Kyoto(?: |$)/u }),
  ).toBeInTheDocument();
  expect(
    list().queryByRole("button", { name: /^Draft(?: |$)/u }),
  ).not.toBeInTheDocument();
  await user.clear(screen.getByRole("searchbox"));
  await user.type(screen.getByRole("searchbox"), "Writing");
  expect(
    list().getByRole("button", { name: /^Draft(?: |$)/u }),
  ).toBeInTheDocument();
  expect(screen.queryByText(/Do not leak/u)).not.toBeInTheDocument();
  expect(
    api.mock.calls.every(([, query]) => query?.search_messages !== true),
  ).toBe(true);
});

it("opts into body search, clears snippets immediately on opt-out and ignores stale searches", async () => {
  const user = userEvent.setup();
  const room = chat(11, "Kyoto");
  let finish: ((result: ArchiveResult) => void) | undefined;
  api.mockImplementation((_key, query) => {
    if (query?.search_messages !== true)
      return Promise.resolve({ chats: [record(room)], next: null });
    return new Promise<ArchiveResult>((resolve) => {
      finish = resolve;
    });
  });
  render(page({ chats: [room], folders: [] }));
  await user.click(screen.getByText("Search scope"));
  await user.click(
    screen.getByRole("checkbox", { name: "Include message contents" }),
  );
  await user.type(screen.getByRole("searchbox"), "Ｒeceipts");
  await waitFor(() => {
    expect(api).toHaveBeenCalledWith("key", {
      q: "Ｒeceipts",
      search_messages: true,
      limit: 100,
    });
    expect(finish).toBeDefined();
  });
  await act(async () => {
    finish?.({
      chats: [
        record(room, {
          message_match: {
            cursor: 9,
            bot_id: 1,
            role: "user",
            created_at_ms: 1000,
            snippet: "Keep the receipts",
          },
        }),
      ],
      next: null,
    });
    await Promise.resolve();
  });
  expect(
    list().getByRole("button", { name: /^Kyoto(?: |$)/u }),
  ).toHaveTextContent("Keep the receipts");
  await user.click(
    screen.getByRole("checkbox", { name: "Include message contents" }),
  );
  expect(document.body).not.toHaveTextContent("Keep the receipts");
  expect(
    list().queryByRole("button", { name: /^Kyoto(?: |$)/u }),
  ).not.toBeInTheDocument();
  await user.click(
    screen.getByRole("checkbox", { name: "Include message contents" }),
  );
  await waitFor(() => {
    expect(
      api.mock.calls.filter(([, query]) => query?.search_messages),
    ).toHaveLength(2);
  });
  const stale = finish;
  await user.clear(screen.getByRole("searchbox"));
  await user.type(screen.getByRole("searchbox"), "Receipts");
  await act(async () => {
    stale?.({
      chats: [
        record(room, {
          message_match: {
            cursor: 9,
            bot_id: 1,
            role: "user",
            created_at_ms: 1000,
            snippet: "Keep the receipts",
          },
        }),
      ],
      next: null,
    });
    await Promise.resolve();
  });
  expect(document.body).not.toHaveTextContent("Keep the receipts");
});

it("searches only visible closed-room messages after opt-in and keeps history read-only", async () => {
  const user = userEvent.setup();
  const id = "c".repeat(32);
  const post = {
    author: "person",
    target: null,
    reply_to: null,
    via_bot: false,
  };
  const closed = {
    id,
    title: "Trip",
    bots: ["Research"],
    history: {
      room: {
        id,
        title: "Trip",
        host: "person",
        status: "closed" as const,
        members: [],
        messages: [
          {
            ...post,
            id: "first",
            kind: "message" as const,
            text: "The museum opens at nine",
          },
          {
            ...post,
            id: "offer",
            kind: "offer" as const,
            text: "private-offer-secret",
          },
          {
            ...post,
            id: "last",
            kind: "reply" as const,
            text: "Latest museum opening hours",
          },
        ],
      },
      sent_at: [1000, 2000, 3000],
    },
  };
  render(
    <ClosedChats value={[closed]}>
      {page({ chats: [], folders: [] }, undefined, false)}
    </ClosedChats>,
  );
  await user.type(screen.getByRole("searchbox"), "museum");
  expect(
    list().queryByRole("button", { name: /^Trip(?: |$)/u }),
  ).not.toBeInTheDocument();
  expect(document.body).not.toHaveTextContent("Latest museum");
  await user.click(screen.getByText("Search scope"));
  await user.click(
    screen.getByRole("checkbox", { name: "Include message contents" }),
  );
  expect(
    list().getByRole("button", { name: /^Trip(?: |$)/u }),
  ).toBeInTheDocument();
  expect(
    list().getByRole("button", { name: /^Trip(?: |$)/u }),
  ).toHaveTextContent("Latest museum opening hours");
  await user.click(list().getByRole("button", { name: /^Trip(?: |$)/u }));
  expect(
    within(
      screen.getByRole("complementary", { name: "Archived item details" }),
    ).getByText("2 messages"),
  ).toBeInTheDocument();
  expect(
    screen.getByRole("button", { name: "View history: Trip" }),
  ).toBeEnabled();
  expect(
    screen.queryByRole("button", { name: "Restore chat: Trip" }),
  ).not.toBeInTheDocument();
  expect(screen.queryByText("Moved to archive")).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Back to list" }));
  await user.clear(screen.getByRole("searchbox"));
  await user.type(screen.getByRole("searchbox"), "private-offer-secret");
  expect(
    list().queryByRole("button", { name: /^Trip(?: |$)/u }),
  ).not.toBeInTheDocument();
  await user.clear(screen.getByRole("searchbox"));
  await user.type(screen.getByRole("searchbox"), "museum");
  await user.click(
    screen.getByRole("checkbox", { name: "Include message contents" }),
  );
  expect(document.body).not.toHaveTextContent("Latest museum");
  expect(api).not.toHaveBeenCalled();
});

it("filters by bot and archive date, sorts and pages the real metadata", async () => {
  const user = userEvent.setup();
  const rooms = Array.from({ length: 8 }, (_, at) =>
    chat(30 + at, `Plan ${String(at + 1)}`, { botId: at === 7 ? 2 : 1 }),
  );
  api.mockResolvedValue({
    chats: rooms.map((room, at) =>
      record(room, { archived_at_ms: at === 7 ? 1 : Date.now() - at * 1000 }),
    ),
    next: null,
  });
  render(page({ chats: rooms, folders: [] }));
  await waitFor(() => {
    expect(screen.getByText("1–6 / 8")).toBeInTheDocument();
  });
  await user.click(screen.getByRole("button", { name: "Next results" }));
  expect(screen.getByText("7–8 / 8")).toBeInTheDocument();
  await user.click(screen.getByRole("combobox", { name: "Bot" }));
  await user.click(screen.getByRole("option", { name: "Writing" }));
  expect(
    list().getByRole("button", { name: /^Plan 8(?: |$)/u }),
  ).toBeInTheDocument();
  await user.click(screen.getByRole("combobox", { name: "Archive date" }));
  await user.click(screen.getByRole("option", { name: "Last 7 days" }));
  expect(
    list().queryByRole("button", { name: /^Plan 8(?: |$)/u }),
  ).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Reset search" }));
  await user.click(screen.getByRole("combobox", { name: "Sort" }));
  await user.click(screen.getByRole("option", { name: "By name" }));
  expect(list().getAllByRole("button")[0]).toHaveAccessibleName(
    /^Plan 1 Chat /u,
  );
});

it("keeps folder results searchable by descendant bots and filters their type", async () => {
  const user = userEvent.setup();
  const tree: ChatTree = {
    folders: [{ id: 1, title: "Work", archived: true }],
    chats: [
      chat(11, "Notes", { archived: false, folderId: 1, botId: 2 }),
      chat(12, "Loose"),
    ],
  };
  render(page(tree, undefined, false));
  await user.click(screen.getByRole("combobox", { name: "Type" }));
  await user.click(screen.getByRole("option", { name: "Folder" }));
  await user.click(screen.getByRole("combobox", { name: "Bot" }));
  await user.click(screen.getByRole("option", { name: "Writing" }));
  expect(
    list()
      .getAllByRole("button")
      .map((button) => button.querySelector(".truncate")?.textContent),
  ).toEqual(["Work"]);
  await user.click(list().getByRole("button", { name: /^Work(?: |$)/u }));
  expect(
    screen.getByRole("button", { name: "Restore folder: Work" }),
  ).toHaveAccessibleDescription("Folder · 1 chat");
});

it("consumes the real opaque continuation and never sends a one-character body query", async () => {
  const user = userEvent.setup();
  const first = chat(11, "Alpha");
  const second = chat(12, "Beta");
  const rooms = [first, second];
  const cursor = {
    id: 11,
    number: 11,
    title: "Alpha",
    sort: "activity_desc" as const,
    through: 20,
    max_id: 12,
    unknown: false,
  };
  api.mockResolvedValueOnce({ chats: [record(first)], next: cursor });
  api.mockResolvedValueOnce({ chats: [record(second)], next: null });
  render(page({ chats: rooms, folders: [] }));
  await waitFor(() => {
    expect(api).toHaveBeenCalledTimes(2);
  });
  expect(api).toHaveBeenNthCalledWith(2, "key", { limit: 100, after: cursor });
  await user.click(list().getByRole("button", { name: /^Beta(?: |$)/u }));
  expect(await screen.findByText("48 messages")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Back to list" }));
  await user.click(screen.getByText("Search scope"));
  await user.click(
    screen.getByRole("checkbox", { name: "Include message contents" }),
  );
  await user.type(screen.getByRole("searchbox"), "a");
  expect(
    screen.getByText(
      "Message search needs 2–256 characters and at most 8 words.",
    ),
  ).toBeInTheDocument();
  expect(api).toHaveBeenCalledTimes(2);
});

it("recovers metadata and restore errors, preserving the original folder change and focus", async () => {
  const user = userEvent.setup();
  api.mockRejectedValueOnce(new Error("offline"));
  const changeTree = vi
    .fn()
    .mockRejectedValueOnce(new Error("offline"))
    .mockResolvedValueOnce(1);
  render(<Restorable changeTree={changeTree} />);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Could not load archive details",
  );
  await user.click(screen.getByRole("button", { name: "Try again" }));
  await waitFor(() => {
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });
  await user.click(list().getByRole("button", { name: /^Work(?: |$)/u }));
  await user.click(
    screen.getByRole("button", { name: "Restore folder: Work" }),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Couldn't restore Work.",
  );
  expect(screen.queryByText("Restored Work.")).not.toBeInTheDocument();
  await user.click(
    screen.getByRole("button", { name: "Restore folder: Work" }),
  );
  expect(await screen.findByText("Restored Work.")).toBeInTheDocument();
  expect(changeTree).toHaveBeenLastCalledWith({
    op: "archive",
    kind: "folder",
    id: 1,
    archived: false,
  });
  await waitFor(() => {
    expect(document.getElementById("archived-chats")).toHaveFocus();
  });
});

it("lets a restored item go at the press, not when the engine answers", async () => {
  const user = userEvent.setup();
  let answer: (id: number) => void = () => undefined;
  render(
    <Restorable
      changeTree={() =>
        new Promise((resolve) => {
          answer = resolve;
        })
      }
    />,
  );
  await waitFor(() => {
    expect(api).toHaveBeenCalledOnce();
  });
  await user.click(
    screen.getByRole("button", { name: "Restore folder: Work" }),
  );
  expect(list().queryByRole("button")).not.toBeInTheDocument();
  expect(screen.getByText("Restored Work.")).toBeInTheDocument();
  await waitFor(() => {
    expect(document.getElementById("archived-chats")).toHaveFocus();
  });

  // What was read meanwhile may still have it.
  const before = api.mock.calls.length;
  await act(async () => {
    answer(1);
    await Promise.resolve();
  });
  expect(api).toHaveBeenCalledTimes(before + 1);
});

it("restores from a row menu and drills back to the selected row", async () => {
  const user = userEvent.setup();
  const changeTree = vi.fn().mockResolvedValue(1);
  render(
    page(
      { chats: [], folders: [{ id: 1, title: "Work", archived: true }] },
      changeTree,
    ),
  );
  const row = list().getByRole("button", { name: /^Work(?: |$)/u });
  await user.click(row);
  await user.click(screen.getByRole("button", { name: "Back to list" }));
  await waitFor(() => {
    expect(row).toHaveFocus();
  });
  await user.pointer({ keys: "[MouseRight]", target: row });
  await user.click(screen.getByRole("menuitem", { name: "Restore" }));
  expect(changeTree).toHaveBeenCalledExactlyOnceWith({
    op: "archive",
    kind: "folder",
    id: 1,
    archived: false,
  });
});
