import { expect, it } from "vitest";

import type { Item } from "./api";
import { chosenItem } from "./chosen";

function item(id: string, changes: Partial<Item>): Item {
  return {
    id,
    kind: "reply",
    title: "",
    body: "",
    at: 1,
    count: 1,
    read: true,
    pending: false,
    session: "10",
    cursor: "20",
    room: null,
    target: null,
    sender: null,
    chat: null,
    unread: 0,
    action: null,
    ...changes,
  };
}

const reply = item("reply", { cursor: "30" });
const scheduled = item("scheduled", { kind: "scheduled", cursor: "20" });
const question = item("question", {
  kind: "question",
  pending: true,
  target: "ask",
});
const chat = [reply, scheduled, question, item("other", { session: "11" })];

it("marks the item that was opened among several of its chat", () => {
  const opened = { kind: "scheduled", target: null } as const;
  expect(chosenItem(chat, "10", 20n, opened)).toBe(scheduled);
  expect(chosenItem(chat, "10", null, question)).toBe(question);
  expect(chosenItem(chat, "12", null, opened)).toBeNull();
});

it("follows a reply whose place a newer one took", () => {
  const opened = { kind: "reply", target: null } as const;
  expect(chosenItem(chat, "10", 25n, opened)).toBe(reply);
});

it("goes by the address alone after a reload", () => {
  expect(chosenItem(chat, "10", 30n, null)).toBe(reply);
  expect(chosenItem(chat, "10", null, null)).toBe(question);
  const room = item("mention", { session: null, cursor: null, room: "ab" });
  expect(chosenItem([room], "shared/ab", null, null)).toBe(room);
});

it("marks a friend request only while it is the one opened", () => {
  const friend = item("friend", {
    kind: "friend",
    session: null,
    cursor: null,
    target: "jo",
  });
  expect(chosenItem([friend], "people", null, friend)).toBe(friend);
  expect(chosenItem([friend], "people", null, null)).toBeNull();
});
