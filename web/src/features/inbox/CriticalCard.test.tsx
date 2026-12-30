import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";

import type { ChatRoom } from "../connection";
import type { Item } from "./api";
import { CriticalCard } from "./CriticalCard";

function item(kind: Item["kind"], at: number): Item {
  return {
    id: `${kind}:${String(at)}`,
    kind,
    title: "Ada · Release",
    body: "Private command details",
    count: 1,
    read: false,
    pending: true,
    at,
    session: "10",
    cursor: "20",
    room: null,
    target: "30",
    sender: { kind: "bot", id: "1", name: "Ada" },
    chat: "Release",
    unread: 1,
    action: kind === "approval" ? "/run private-command" : null,
  };
}

it("names a direct chat as the chat list does, and a group as the engine does", () => {
  const chat: ChatRoom = {
    id: 10,
    botId: 1,
    members: [],
    title: "Release",
    folderId: null,
    pinned: false,
    archived: false,
    activity: 1,
  };
  const view = (changes: Partial<ChatRoom>) => (
    <CriticalCard
      items={[item("approval", 20)]}
      bots={[{ id: 1, name: "Ada", sessionId: 9n }]}
      tree={{ chats: [{ ...chat, ...changes }], folders: [] }}
      onOpen={vi.fn()}
    />
  );
  const { rerender } = render(view({}));
  const card = screen.getByRole("button");
  expect(card).toHaveAccessibleName("Approval waiting Release · Ada");
  rerender(view({ title: "General" }));
  expect(card).toHaveAccessibleName("Approval waiting Ada");
  rerender(view({ members: [1, 2] }));
  expect(card).toHaveAccessibleName("Approval waiting Ada · Release");
});

it("opens only the newest unread decision without previewing its body", async () => {
  const user = userEvent.setup();
  const onOpen = vi.fn();
  const approval = item("approval", 20);
  render(
    <CriticalCard
      items={[
        { ...item("question", 30), read: true },
        item("question", 10),
        approval,
      ]}
      bots={[]}
      tree={undefined}
      onOpen={onOpen}
    />,
  );
  const button = screen.getByRole("button");
  expect(button).toHaveAccessibleName("Approval waiting Ada · Release");
  expect(screen.queryByText(approval.body)).toBeNull();
  await user.click(button);
  expect(onOpen).toHaveBeenCalledWith(approval);
});

it("falls back to read decisions until resolved, never to other pending activity", () => {
  const onOpen = vi.fn();
  const question = item("question", 10);
  const approval = { ...item("approval", 20), read: true };
  const activity = [
    item("failure", 30),
    item("request", 40),
    item("offer", 50),
    item("mention", 60),
    item("reply", 70),
    item("friend", 80),
    item("scheduled", 90),
  ];
  const view = (items: Item[]) => (
    <CriticalCard
      items={[...activity, ...items]}
      bots={[]}
      tree={undefined}
      onOpen={onOpen}
    />
  );
  const { rerender } = render(view([approval, question]));
  expect(screen.getByRole("button")).toHaveAccessibleName(/^Question waiting/);
  rerender(view([approval, { ...question, read: true }]));
  expect(screen.getByRole("button")).toHaveAccessibleName(/^Approval waiting/);
  rerender(
    view([
      { ...approval, pending: false },
      { ...question, pending: false },
    ]),
  );
  expect(screen.queryByRole("button")).toBeNull();
});
