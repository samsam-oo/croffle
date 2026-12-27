import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";

import type { ChatTree } from "../connection";
import { ArchivePage } from "./ArchivePage";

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
    "Folder · 1 chat",
  );

  const folders = tree.folders.map((folder) =>
    folder.id === 1 ? { ...folder, archived: false } : folder,
  );
  rerender(<ArchivePage {...props} tree={{ ...tree, folders }} />);
  expect(screen.getAllByRole("button")).toHaveLength(2);
  expect(
    screen.getByRole("button", { name: "Restore Old" }),
  ).toHaveAccessibleDescription("Folder · 1 chat · In Work › Plans");
  expect(
    screen.getByRole("button", { name: "Restore Done" }),
  ).toHaveAccessibleDescription("Chat · Research · In Work › Plans");
});
