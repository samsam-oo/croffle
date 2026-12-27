import { cleanup, renderHook } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";

import { useThreads } from "./threads";
import type { Local, Message, People } from "./types";

afterEach(cleanup);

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
    rules: "",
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
    rules: "",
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
      rule: "",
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
