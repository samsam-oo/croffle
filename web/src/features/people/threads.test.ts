import { act, cleanup, fireEvent, renderHook } from "@testing-library/react";
import { useMemo } from "react";
import { afterEach, expect, it, vi } from "vitest";

import { postPreview, useThreads } from "./threads";
import type { Contact, Local, Member, Message, People } from "./types";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

const ROOM = "legacy:room:7";

it("says what a post without words came with", () => {
  const post = {
    cursor: 1n,
    kind: "post",
    botId: 0n,
    actorId: 0n,
    createdAtMs: 0n,
    text: "",
    author: "kai",
    imageCount: 1,
    fileCount: 2,
  } as const;
  expect(postPreview(undefined, post)).toBe("1 image, 2 files");
  expect(postPreview(undefined, { ...post, text: "Look" })).toBe("Look");
});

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

/** The user, Jo, and others, who may have left. */
function friendsRoom(
  id: string,
  title: string,
  others: readonly (readonly [name: string, left?: boolean])[],
  { local = true, bot = null as string | null } = {},
): Local {
  return {
    local,
    me: "me",
    bot_id: null,
    revision: 1,
    room: {
      id,
      title,
      host: "me",
      status: "active",
      members: [
        { id: "me", name: "Jo", bot, allow_bots: false },
        ...others.map(([name, left = false]) => ({
          id: name.toLowerCase(),
          name,
          bot: null,
          allow_bots: false,
          ...(left ? { left_after: 0 } : {}),
        })),
      ],
      messages: [],
    },
  };
}

/** What the list calls each room, by its title, then whom it is with. */
function labelsOf(rooms: Local[], contacts: Contact[] | null = null) {
  const people = { profile: { id: "me", name: "Jo" }, rooms, pending: [] };
  const { result } = renderHook(() => useThreads(people, contacts, null));
  return result.current.map(({ title, aside }) => [title, aside]);
}

it("calls a one-to-one chat by its own title, then by whom it is with", () => {
  expect(
    labelsOf([
      friendsRoom("a", "Trip", [["Kai"]]),
      friendsRoom("b", "Lunch", [["Kai"]], { bot: "Scout" }),
      friendsRoom("c", "Visit", [["Kai"]], { local: false }),
      friendsRoom("d", "Weekend", [["Kai"], ["Ben"]]),
    ]),
  ).toEqual([
    ["Trip", "Kai"],
    ["Lunch", "Kai · Scout"],
    ["Visit", "Kai"],
    ["Weekend", undefined],
  ]);
});

it("takes the names the engine titles a room by for no title", () => {
  const kai: Contact = {
    id: "kai",
    name: "Kai Renamed",
    username: "kai_here",
    avatar: "",
    status: "",
    relation: "friend",
    bots: [],
    sharing: [],
  };
  expect(
    labelsOf(
      [
        friendsRoom("a", "Jo, Kai", [["Kai"]]),
        // The user was called something else then.
        friendsRoom("b", "Joanna, Kai", [["Kai"]]),
        friendsRoom("c", "Joanna, Kai Renamed", [["Kai"]]),
        // A group that everyone but one left.
        friendsRoom("d", "Joanna, Ben", [["Kai"], ["Ben", true]]),
      ],
      [kai],
    ),
  ).toEqual(
    [1, 2, 3, 4].map((at) => [`Kai Renamed (${String(at)})`, undefined]),
  );
});

it("finds a titled chat by its title and by the friend's name", () => {
  const people = {
    profile: { id: "me", name: "Jo" },
    rooms: [friendsRoom("a", "Trip", [["Kai"]])],
    pending: [],
  };
  const { result } = renderHook(() => useThreads(people, null, null));
  expect(result.current[0]?.search).toContain("trip");
  expect(result.current[0]?.search).toContain("kai");
});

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

it("counts nothing that came while I was not in the chat", () => {
  const profile = { id: "me", name: "Jo" };
  const post = (n: number) => ({
    id: `post${String(n)}`,
    author: "kai",
    kind: "message" as const,
    target: null,
    reply_to: null,
    text: "Hello",
    via_bot: false,
  });
  const people = (count: number, mine: Partial<Member>): People => ({
    profile,
    pending: [],
    rooms: [
      {
        local: true,
        me: "me",
        bot_id: null,
        revision: 1,
        room: {
          id: "weekend",
          title: "Weekend",
          host: "kai",
          status: mine.left_after === undefined ? "active" : "closed",
          members: [
            { id: "kai", name: "Kai", bot: null, allow_bots: false },
            { id: "ida", name: "Ida", bot: null, allow_bots: false },
            { ...profile, bot: null, allow_bots: false, ...mine },
          ],
          messages: Array.from({ length: count }, (_, n) => post(n)),
        },
      },
    ],
  });
  const { result, rerender } = renderHook(
    ({ people }) => useThreads(people, null, null),
    { initialProps: { people: people(2, { left_after: 2 }) } },
  );
  const earlier = [{ joined_after: 0, left_after: 2, bots: [] }];
  rerender({ people: people(6, { joined_after: 5, earlier }) });
  expect(result.current[0]).toMatchObject({ closed: false, unread: 1 });
});

it("calls each question chat with a friend's bot by its question", () => {
  const direct = (id: string): Local => {
    const local = friendsRoom(id, "Scout", [["Kai"]]);
    const [me, kai] = local.room.members;
    if (me === undefined || kai === undefined) throw new Error("No members");
    return {
      ...local,
      room: {
        ...local.room,
        direct: true,
        members: [me, { ...kai, bot: "Scout" }],
      },
    };
  };
  const people = {
    profile: { id: "me", name: "Jo" },
    rooms: [direct("one"), direct("two")],
    pending: [],
  };
  const chat = (id: number, room: string, title: string) => ({
    id,
    room,
    title,
    botId: 0,
    members: [],
    folderId: null,
    pinned: false,
    archived: false,
    activity: 0,
  });
  const tree = {
    chats: [chat(1, "one", "When does it open?"), chat(2, "two", "Scout")],
    folders: [],
  };
  const { result } = renderHook(() => useThreads(people, null, null, { tree }));
  expect(result.current.map(({ title, aside }) => [title, aside])).toEqual([
    ["When does it open?", "Scout"],
    ["Scout", undefined],
  ]);
});

it("neither counts nor previews a bot that gave no reply", () => {
  const before = snapshot(1);
  const [local] = before.rooms;
  if (local === undefined) throw new Error("No room");
  const silence: Message = {
    id: "silent",
    kind: "reply",
    author: "kai",
    via_bot: true,
    target: null,
    reply_to: "0",
    text: "(no reply)",
  };
  const room = {
    ...local.room,
    messages: [...local.room.messages, silence],
  };
  const { result, rerender } = renderHook(
    ({ people }) => useThreads(people, null, null),
    { initialProps: { people: before } },
  );
  rerender({ people: { ...before, rooms: [{ ...local, room }] } });
  expect(result.current).toMatchObject([{ unread: 0, summary: "Kai: Hello" }]);
});
