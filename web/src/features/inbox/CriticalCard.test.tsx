import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";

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
    <CriticalCard items={[...activity, ...items]} onOpen={onOpen} />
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
