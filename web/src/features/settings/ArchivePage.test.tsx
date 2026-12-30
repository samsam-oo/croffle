import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";

import type { ChatTree } from "../connection";
import { ArchivePage, ClosedChats } from "./ArchivePage";

it("keeps history available while the bot archive loads or cannot restore", () => {
  const closed = [{ id: "a".repeat(32), title: "Trip" }];
  const page = (tree?: ChatTree) => (
    <ClosedChats value={closed}>
      <ArchivePage
        bots={[]}
        tree={tree}
        online={false}
        changeTree={undefined}
      />
    </ClosedChats>
  );
  const { rerender } = render(page());
  const history = screen.getByRole("button", { name: "View history: Trip" });
  expect(history).toBeEnabled();
  expect(screen.queryByText("Loading…")).toBeNull();
  expect(screen.queryByText(/Connect to the engine/u)).toBeNull();

  rerender(
    page({
      chats: [],
      folders: [{ id: 1, title: "Work", archived: true }],
      rooms: [
        { id: 1, roomId: "a".repeat(32), folderId: 1 },
        { id: 2, roomId: "b".repeat(32), folderId: 1 },
      ],
    }),
  );
  const restore = screen.getByRole("button", { name: "Restore Work" });
  expect(restore).toBeDisabled();
  expect(restore).toHaveAccessibleDescription("Folder · 1 chat");
  expect(history).toBeEnabled();
});

it("restores a folder from the menu of its row", async () => {
  const user = userEvent.setup();
  const changeTree = vi.fn().mockResolvedValue(1);
  render(
    <ArchivePage
      bots={[]}
      tree={{ chats: [], folders: [{ id: 1, title: "Work", archived: true }] }}
      online
      changeTree={changeTree}
    />,
  );
  await user.pointer({
    keys: "[MouseRight]",
    target: screen.getByText("Work"),
  });
  await user.click(screen.getByRole("menuitem", { name: "Restore" }));
  expect(changeTree).toHaveBeenCalledExactlyOnceWith({
    op: "archive",
    kind: "folder",
    id: 1,
    archived: false,
  });
  expect(await screen.findByText("Restored Work.")).toBeInTheDocument();
});

it("lists only the outermost archives and counts chats each restore reveals", () => {
  const chat = {
    botId: 1,
    members: [],
    folderId: 2,
    pinned: false,
    archived: false,
    activity: 1,
  };
  const tree: ChatTree = {
    folders: [
      { id: 1, title: "Work", archived: true },
      { id: 2, title: "Plans", parentId: 1, archived: false },
      { id: 3, title: "Old", parentId: 2, archived: true },
    ],
    rooms: [
      { id: 10, roomId: "a".repeat(32), folderId: 2 },
      { id: 11, roomId: "b".repeat(32), folderId: 3 },
      { id: 12, roomId: "c".repeat(32) },
    ],
    chats: [
      { ...chat, id: 10, title: "Pinned", pinned: true },
      { ...chat, id: 11, title: "Done", archived: true },
      { ...chat, id: 12, title: "Draft", folderId: 3 },
    ],
  };
  const props = {
    bots: [{ id: 1, name: "Research", sessionId: 10n }],
    changeTree: undefined,
    online: false,
  };
  const { rerender } = render(<ArchivePage {...props} tree={tree} />);
  expect(screen.getByRole("button")).toHaveAccessibleName("Restore Work");
  expect(screen.getByRole("button")).toHaveAccessibleDescription(
    "Folder · 2 chats",
  );

  const folders = tree.folders.map((folder) =>
    folder.id === 1 ? { ...folder, archived: false } : folder,
  );
  rerender(<ArchivePage {...props} tree={{ ...tree, folders }} />);
  expect(screen.getAllByRole("button")).toHaveLength(2);
  expect(
    screen.getByRole("button", { name: "Restore Old" }),
  ).toHaveAccessibleDescription("Folder · 2 chats · In Work › Plans");
  expect(
    screen.getByRole("button", { name: "Restore Done" }),
  ).toHaveAccessibleDescription("Chat · Research · In Work › Plans");
});
