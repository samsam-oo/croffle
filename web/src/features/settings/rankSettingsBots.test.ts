import { create } from "@bufbuild/protobuf";
import { describe, expect, it } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { primaryTree, type Bot, type ChatRoom } from "../connection";
import { rankSettingsBots } from "./rankSettingsBots";

const bots: readonly Bot[] = Object.freeze([
  { id: 1, name: "One", sessionId: 11n },
  { id: 2, name: "Two", sessionId: 12n },
  { id: 3, name: "Three", sessionId: 13n },
  { id: 4, name: "Four", sessionId: 14n },
]);

function message(cursor: number, bot: number, session = bot + 10) {
  return create(EventSchema, {
    cursor: BigInt(cursor),
    kind: "user",
    botId: BigInt(bot),
    sessionId: BigInt(session),
    actorId: 5n,
    text: "Hello",
  });
}

function ids(ranked: readonly Bot[]) {
  return ranked.map((bot) => bot.id);
}

describe("rankSettingsBots", () => {
  it("counts repeated sends to one chat, then favors newer messages over older ones", () => {
    const events = Object.freeze([
      message(3, 3),
      message(1, 2),
      message(2, 3),
      message(9000, 4),
    ]);
    expect(ids(rankSettingsBots(bots, undefined, events))).toEqual([
      3, 4, 2, 1,
    ]);
  });

  it("lets a recent send outweigh two sends near the end of the window", () => {
    const events = [
      message(1, 1),
      message(2, 1),
      ...Array.from({ length: 29 }, (_, i) => message(i + 3, 2)),
      message(32, 3),
    ];
    expect(ids(rankSettingsBots(bots, undefined, events))).toEqual([
      2, 3, 1, 4,
    ]);
  });

  it("ignores replayed messages, replies, non-chat events and bots outside the roster", () => {
    const older = message(1, 3);
    const events = [
      older,
      message(2, 2),
      { ...older },
      { ...message(3, 1), kind: "assistant" },
      { ...message(4, 1), kind: "ai_delta" },
      message(5, 1, 0),
      ...Array.from({ length: 40 }, (_, i) => message(i + 6, 99)),
    ];
    expect(ids(rankSettingsBots(bots, undefined, events))).toEqual([
      2, 3, 1, 4,
    ]);
  });

  it("fills gaps by chat, without counting the activity of a represented chat twice", () => {
    const chats = primaryTree(bots).chats.map((chat) => ({
      ...chat,
      activity: chat.botId === 3 ? 30 : 0,
    }));
    const group: ChatRoom = {
      id: 20,
      title: "Team",
      botId: 1,
      members: [1, 2],
      folderId: null,
      pinned: false,
      archived: false,
      activity: 20,
      lastMessage: { ...message(20, 2, 20), kind: "user" },
    };
    const tree = { chats: [...chats, group], folders: [] };
    expect(ids(rankSettingsBots(bots, tree, undefined))).toEqual([3, 2, 1, 4]);
    expect(ids(rankSettingsBots(bots, tree, [message(10, 3)]))).toEqual([
      2, 3, 1, 4,
    ]);
  });

  it("excludes both messages and activity hidden by archiving a chat or folder", () => {
    const tree = {
      chats: primaryTree(bots).chats.map((chat) => ({
        ...chat,
        activity: chat.id,
        archived: chat.botId === 3,
        folderId: chat.botId === 4 ? 1 : null,
      })),
      folders: [{ id: 1, title: "Old", archived: true }],
    };
    const events = [message(13, 3), message(14, 4)];
    expect(ids(rankSettingsBots(bots, tree, events))).toEqual([2, 1, 3, 4]);
  });

  it("keeps roster order on equal scores and drops uses outside the recent window", () => {
    const events = [
      message(1, 3),
      ...Array.from({ length: 28 }, (_, i) => message(i + 2, 2)),
      message(30, 3),
      message(31, 1),
      message(32, 1),
      message(33, 3),
    ];
    expect(ids(rankSettingsBots(bots, undefined, events))).toEqual([
      2, 1, 3, 4,
    ]);
    expect(rankSettingsBots(bots, undefined, undefined)).toEqual(bots);
  });
});
