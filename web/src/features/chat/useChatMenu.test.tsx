import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";

import { setLocale } from "../../i18n";
import type { ChatRoom, Engine } from "../connection";
import { RequestError } from "../connection/http";
import { Button, useWorkspaceShortcut } from "../../ui";
import { useChatListing } from "./ChatListing";
import { useChatMenu } from "./useChatMenu";

const chat: ChatRoom = {
  id: 41,
  botId: 1,
  members: [],
  title: "Trip",
  folderId: null,
  pinned: false,
  archived: false,
  activity: 9,
};

const onAbout = vi.fn();
const onFork = vi.fn();
const onListed = vi.fn();
const branches = {
  fork: vi.fn(() => Promise.resolve(60n)),
  rewind: vi.fn(),
  restore: vi.fn(),
};
const changeTree = vi.fn(() => Promise.resolve(41));

function Header({
  room,
  engine,
}: {
  readonly room: ChatRoom;
  readonly engine: Partial<Engine>;
}) {
  const own = {
    status: "online",
    changeTree,
    branches,
    tree: { chats: [room], folders: [] },
    ...engine,
  } as const;
  const { open, overlays } = useChatMenu({
    engine: own,
    room,
    name: "Mocha",
    listing: useChatListing(own, room, onListed),
    onAbout,
    onFork,
  });
  return (
    <>
      <Button onClick={open}>{open === undefined ? "Profile" : "Chat"}</Button>
      {overlays}
    </>
  );
}

/** What the menu of `room` offers, once open. */
async function openMenu(room = chat, engine: Partial<Engine> = {}) {
  const user = userEvent.setup();
  render(<Header room={room} engine={engine} />);
  await user.click(screen.getByRole("button", { name: "Chat" }));
  return {
    user,
    items: screen
      .getAllByRole("menuitem")
      .map(({ textContent }) => textContent),
  };
}

afterEach(async () => {
  vi.clearAllMocks();
  await setLocale("en");
});

it("offers what the approved picture has, in Korean", async () => {
  await setLocale("ko");
  const { items } = await openMenu();
  expect(items).toEqual([
    "Mocha 프로필",
    "이름 바꾸기",
    "이 채팅 포크",
    "고정",
    "숨기기",
    "보관",
  ]);
});

it("leads to a group's details and offers no fork where there can be none", async () => {
  const { items, user } = await openMenu({
    ...chat,
    members: [1, 2],
    connected: true,
    pinned: true,
  });
  expect(items).toEqual(["Chat details", "Rename", "Unpin", "Hide", "Archive"]);
  await user.click(screen.getByRole("menuitem", { name: "Chat details" }));
  expect(onAbout).toHaveBeenCalledOnce();
});

it("leaves the press as it was while the chat cannot be changed", () => {
  render(<Header room={chat} engine={{ status: "offline" }} />);
  expect(screen.getByRole("button", { name: "Profile" })).toBeInTheDocument();
});

it("opens the fork, or says why there is none", async () => {
  const { user } = await openMenu();
  await user.click(screen.getByRole("menuitem", { name: "Fork this chat" }));
  expect(branches.fork).toHaveBeenCalledExactlyOnceWith(41n, 0n);
  expect(onFork).toHaveBeenCalledExactlyOnceWith(60n);

  branches.fork.mockRejectedValueOnce(new RequestError(409, "conflict"));
  await user.click(screen.getByRole("button", { name: "Chat" }));
  await user.click(screen.getByRole("menuitem", { name: "Fork this chat" }));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "A reply is still being written.",
  );
  expect(onFork).toHaveBeenCalledOnce();
});

it("renames, pins and archives the chat", async () => {
  const { user } = await openMenu();
  const choose = async (name: string) => {
    if (screen.queryByRole("menu") === null)
      await user.click(screen.getByRole("button", { name: "Chat" }));
    await user.click(screen.getByRole("menuitem", { name }));
  };
  await choose("Pin");
  await choose("Archive");
  await choose("Rename");
  await user.type(screen.getByRole("textbox", { name: "Chat name" }), " 2");
  await user.click(screen.getByRole("button", { name: "Rename" }));
  expect(changeTree.mock.calls).toEqual([
    [{ op: "pin", id: 41, pinned: true }],
    [{ op: "archive", kind: "chat", id: 41, archived: true }],
    [{ op: "rename", kind: "chat", id: 41, title: "Trip 2" }],
  ]);
});

it("leaves archiving to the list, which has the Undo and the error, at any width", async () => {
  const archive = vi.fn();
  function List() {
    useWorkspaceShortcut("archiveChat", archive);
    return null;
  }
  render(<List />);
  const { user } = await openMenu();
  await user.click(screen.getByRole("menuitem", { name: "Archive" }));
  expect(archive).toHaveBeenCalledOnce();
  expect(changeTree).not.toHaveBeenCalled();
});

it("shows a hidden chat in the list again, and says once when it cannot", async () => {
  changeTree.mockRejectedValueOnce(new RequestError(429, "limited"));
  const { user, items } = await openMenu({ ...chat, hidden: true });
  // Pinned, it would still show nowhere.
  expect(items).toEqual([
    "Mocha’s profile",
    "Rename",
    "Fork this chat",
    "Show in chat list",
    "Archive",
  ]);
  const show = () =>
    user.click(screen.getByRole("menuitem", { name: "Show in chat list" }));
  await show();
  expect(await screen.findByRole("alert")).toHaveTextContent(/Too many/u);
  await user.click(screen.getByRole("button", { name: "Dismiss error" }));
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();

  await user.click(screen.getByRole("button", { name: "Chat" }));
  await show();
  expect(changeTree).toHaveBeenLastCalledWith({
    op: "hide",
    id: 41,
    hidden: false,
  });
  expect(onListed).toHaveBeenCalledExactlyOnceWith(false);
});
