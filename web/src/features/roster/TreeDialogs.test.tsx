import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { Bot, ChatTree, Engine, TreeChange } from "../connection";
import { RequestError } from "../connection/http";
import { TreeDialogs, type TreeDialog } from "./TreeDialogs";

const bots: readonly Bot[] = [
  { id: 1, name: "Scout", sessionId: 10n },
  { id: 2, name: "비서", sessionId: 20n },
];
const tree: ChatTree = {
  chats: [
    {
      id: 21,
      botId: 1,
      members: [1, 2],
      title: "Team room",
      folderId: null,
      pinned: false,
      archived: false,
      activity: 0,
    },
  ],
  folders: [],
};

function show(
  changeTree: (change: TreeChange) => Promise<number>,
  dialog: TreeDialog,
) {
  const engine: Engine = {
    status: "online",
    error: null,
    deviceId: 3n,
    key: "",
    bots,
    nodes: [],
    defaultBrowser: false,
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
    tree,
    changeTree,
  };
  const onClose = vi.fn();
  render(
    <TreeDialogs
      dialog={dialog}
      engine={engine}
      tree={tree}
      onClose={onClose}
    />,
  );
  return { onClose };
}

const renameDialog = (id: number) => {
  const changeTree = vi.fn<(change: TreeChange) => Promise<number>>((change) =>
    Promise.resolve(change.op === "rename" ? change.id : 0),
  );
  return {
    changeTree,
    ...show(changeTree, { op: "rename", kind: "chat", id }),
  };
};

describe("TreeDialogs", () => {
  it("creates a folder for any chats, keeping its name when the engine refuses", async () => {
    const user = userEvent.setup();
    const changeTree = vi
      .fn<(change: TreeChange) => Promise<number>>()
      .mockRejectedValueOnce(new RequestError(429, "limited"))
      .mockResolvedValueOnce(30);
    const { onClose } = show(changeTree, { op: "folder" });

    const create = screen.getByRole("button", { name: "Create folder" });
    await user.click(create);
    expect(screen.getByText("Enter a name.")).toBeInTheDocument();
    expect(changeTree).not.toHaveBeenCalled();

    const name = screen.getByRole("textbox", { name: "Folder name" });
    await user.type(name, " Q3 ");
    await user.click(create);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Too many changes",
    );
    expect(name).toHaveValue(" Q3 ");
    expect(onClose).not.toHaveBeenCalled();

    await user.click(create);
    expect(changeTree).toHaveBeenLastCalledWith({ op: "folder", title: "Q3" });
    await waitFor(() => {
      expect(onClose).toHaveBeenCalledOnce();
    });
  });

  it("renames a chat with several bots by its title", async () => {
    const user = userEvent.setup();
    const { changeTree, onClose } = renameDialog(21);

    screen.getByRole("dialog", { name: "Rename chat" });
    const name = screen.getByRole("textbox", { name: "Chat name" });
    expect(name).toHaveValue("Team room");
    await user.clear(name);
    await user.type(name, "야간 팀");
    await user.click(screen.getByRole("button", { name: "Rename" }));
    expect(changeTree).toHaveBeenCalledExactlyOnceWith({
      op: "rename",
      kind: "chat",
      id: 21,
      title: "야간 팀",
    });
    await waitFor(() => {
      expect(onClose).toHaveBeenCalledOnce();
    });
  });

  it("asks before it drops a new name, but not when nothing changed", async () => {
    const user = userEvent.setup();
    const { changeTree, onClose } = renameDialog(21);

    await user.type(screen.getByRole("textbox", { name: "Chat name" }), "s");
    await user.keyboard("{Escape}");
    screen.getByRole("dialog", { name: "Discard your changes?" });
    expect(onClose).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Keep editing" }));

    const name = screen.getByRole("textbox", { name: "Chat name" });
    expect(name).toHaveValue("Team rooms");
    await user.type(name, "{Backspace}");
    await user.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledOnce();
    expect(changeTree).not.toHaveBeenCalled();
  });

  it("says a chat that no longer exists cannot be renamed", () => {
    const { changeTree } = renameDialog(99);

    screen.getByRole("dialog", { name: "Rename chat" });
    expect(
      screen.getByText("This chat is no longer available."),
    ).toBeInTheDocument();
    expect(changeTree).not.toHaveBeenCalled();
  });
});
