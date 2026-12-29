import { act, cleanup, fireEvent, renderHook } from "@testing-library/react";
import { useMemo } from "react";
import { afterEach, expect, it, vi } from "vitest";

import { useThreads } from "./threads";
import type { Local, Message, People } from "./types";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

const ROOM = "legacy:room:7";

/** A snapshot whose room `ROOM` has `count` messages of a friend. */
function snapshot(count: number): People {
  const profile = { id: "me", name: "Jo" };
  return {
    profile,
    pending: [],
    rooms: [
      {
        me: profile.id,
        bot_id: 1,
        revision: count,
        room: {
          id: ROOM,
          title: "Weekend",
          host: profile.id,
          status: "active",
          members: [
            { ...profile, bot: "Scout", allow_bots: false },
            { id: "kai", name: "Kai", bot: null, allow_bots: false },
          ],
          messages: Array.from({ length: count }, (_, index) => ({
            id: String(index),
            kind: "message",
            author: "kai",
            via_bot: false,
            target: null,
            reply_to: null,
            text: "Hello",
          })),
        },
      },
    ],
  };
}

it("clears a room up to what another device read, also ahead of the poll", () => {
  const { result, rerender } = renderHook(
    ({ count, read }: { count: number; read: number }) => {
      const people = useMemo(() => snapshot(count), [count]);
      const roomReads = useMemo(() => new Map([[ROOM, read]]), [read]);
      return useThreads(people, null, null, { roomReads });
    },
    { initialProps: { count: 1, read: 0 } },
  );
  const unread = () => result.current[0]?.unread;
  expect(unread()).toBe(0);
  rerender({ count: 4, read: 0 });
  expect(unread()).toBe(3);
  rerender({ count: 4, read: 3 });
  expect(unread()).toBe(1);
  rerender({ count: 4, read: 5 });
  expect(unread()).toBe(0);
  rerender({ count: 6, read: 5 });
  expect(unread()).toBe(1);
});

it("tells how far a room was read only while it is in view", () => {
  const markRead = vi.fn();
  const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(false);
  const { rerender } = renderHook(
    ({ count, selected }: { count: number; selected: string | null }) => {
      const people = useMemo(() => snapshot(count), [count]);
      return useThreads(people, null, selected, { markRead });
    },
    { initialProps: { count: 0, selected: null as string | null } },
  );
  rerender({ count: 2, selected: null });
  expect(markRead).not.toHaveBeenCalled();
  rerender({ count: 2, selected: ROOM });
  expect(markRead.mock.calls).toEqual([[{ room: ROOM, count: 2 }]]);

  hidden.mockReturnValue(true);
  act(() => {
    fireEvent(document, new Event("visibilitychange"));
  });
  rerender({ count: 3, selected: ROOM });
  expect(markRead).toHaveBeenCalledTimes(1);
  hidden.mockReturnValue(false);
  act(() => {
    fireEvent(document, new Event("visibilitychange"));
  });
  expect(markRead).toHaveBeenCalledTimes(2);
  expect(markRead).toHaveBeenLastCalledWith({ room: ROOM, count: 3 });
});

it("keeps bot photos aligned with owners despite colliding IDs and invitation rosters", () => {
  const profile = { id: "me", name: "Jo" };
  const members = ["peer", profile.id].map((id) => ({
    id,
    name: "Jo",
    bot: null,
    allow_bots: false,
    bots: [7, 8].map((bot) => ({ id: bot, name: "Echo", allow_bots: false })),
  }));
  const local: Local = {
    local: true,
    me: profile.id,
    bot_id: 7,
    revision: 1,
    room: {
      id: "friends",
      title: "Weekend",
      host: profile.id,
      status: "active",
      members,
      messages: [],
    },
  };
  const invitation = {
    ...local,
    local: false,
    room: { ...local.room, id: "invitation" },
  };
  const people = { profile, rooms: [local, invitation], pending: [] };
  const { result } = renderHook(() => useThreads(people, null, null));
  expect(result.current[0]?.botIds).toEqual([undefined, undefined, 7, 8]);
  expect(result.current[1]?.botIds).toEqual([
    undefined,
    undefined,
    7,
    undefined,
  ]);
});

it("keeps invitations live but stops counting messages and requests on closure", () => {
  const profile = { id: "me", name: "Jo" };
  const local: Local = {
    me: profile.id,
    bot_id: 1,
    revision: 1,
    room: {
      id: "weekend",
      title: "Weekend",
      host: profile.id,
      status: "open",
      members: [
        { ...profile, bot: "Scout", allow_bots: false },
        { id: "kai", name: "Kai", bot: null, allow_bots: false },
      ],
      messages: [],
    },
  };
  const initialProps: People = { profile, rooms: [local], pending: [] };
  const { result, rerender } = renderHook(
    (data: People) => useThreads(data, null, null),
    { initialProps },
  );
  expect(result.current[0]).toMatchObject({
    closed: false,
    summary: "Inviting",
  });
  const question: Message = {
    id: "question",
    kind: "message",
    author: "kai",
    via_bot: false,
    target: profile.id,
    reply_to: null,
    text: "Ready?",
  };
  const room = { ...local.room, messages: [question] };
  const pending = [
    {
      room: room.id,
      request: question.id,
      requester: question.author,
      question: question.text,
      via_bot: false,
      draft: "",
    },
  ];
  rerender({
    profile,
    pending,
    rooms: [{ ...local, room: { ...room, status: "active" } }],
  });
  expect(result.current[0]).toMatchObject({
    closed: false,
    summary: "Kai: Ready?",
    pending: true,
    unread: 1,
  });
  rerender({
    profile,
    pending,
    rooms: [{ ...local, room: { ...room, status: "closed" } }],
  });
  expect(result.current[0]).toMatchObject({
    id: room.id,
    closed: true,
    summary: "Kai: Ready?",
    pending: false,
    unread: 0,
  });
});
