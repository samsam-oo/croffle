import { describe, expect, it } from "vitest";

import { carryMentions } from "../chat/mention";
import { roomParticipants, roomQuestion } from "./roomMentions";
import type { Member } from "./types";

const members: readonly Member[] = [
  {
    id: "lea",
    name: "Lea",
    bot: null,
    allow_bots: false,
    bots: [
      { id: 1, name: "Ada", allow_bots: false },
      { id: 2, name: "Ann Lee", allow_bots: false },
    ],
  },
  { id: "kai", name: "Kai", bot: "Scout", allow_bots: false },
];
const bots = roomParticipants(members);

describe("shared references anywhere", () => {
  it("keeps the complete post and sends only explicit recipients, in first-reference order", () => {
    const text = "앞@Ann Lee! 중간 @Unknown 뒤 @Ada, @Ann Lee.";
    expect(roomQuestion(text, bots)).toMatchObject({
      text,
      targets: [bots[1], bots[0]],
      empty: false,
    });
    expect(roomQuestion("plain prose", bots)).toBeUndefined();
    expect(roomQuestion("@Unknown text @Ada", bots)).toBeNull();
    expect(roomQuestion("text @Unknown", bots)).toMatchObject({
      text: "text @Unknown",
      targets: [],
    });
  });

  it("keeps legacy @all literal and never supplies a batch implicitly", () => {
    expect(roomQuestion("앞 @all 뒤", bots, true)).toBeUndefined();
    const text = "앞 @all 뒤 @Ada!";
    expect(roomQuestion(text, bots, true)).toMatchObject({
      text,
      targets: [bots[0]],
    });
    expect(roomQuestion("@Ada hi @Scout", bots, true)?.targets).toEqual([
      bots[0],
      bots[2],
    ]);
    expect(roomQuestion("@all @Unknown", bots, true)).toBeUndefined();
  });

  it("does not mistake email domains or parser slots for recipients", () => {
    expect(roomQuestion("mail@Ada.example", bots)).toMatchObject({
      targets: [],
    });
    expect(roomQuestion("text @#1", bots)).toMatchObject({ targets: [] });
    expect(roomQuestion("text @ada", bots)).toMatchObject({ targets: [] });
    expect(roomQuestion("@#1 hi", bots)).toBeNull();
    expect(roomQuestion("@Ada @all ", bots)).toMatchObject({ empty: true });
  });

  it("preserves numbered aliases inline and never reassigns a departed reference", () => {
    const joined = [
      { id: "kai", name: "Kai", bot: "Echo", allow_bots: false },
      { id: "ben", name: "Ben", bot: "Echo", allow_bots: false },
    ] as const satisfies readonly Member[];
    const before = roomParticipants(joined);
    const text = "앞 @Echo (2)! 뒤";
    expect(roomQuestion(text, before)).toMatchObject({
      text,
      targets: [before[1]],
    });
    const after = roomParticipants([
      joined[0],
      { ...joined[1], left_after: 2 },
      { id: "ann", name: "Ann", bot: '"Echo (2)"', allow_bots: false },
    ]);
    const carried = carryMentions(text, before, after);
    expect(carried).toBe('앞 @""Echo (2)""! 뒤');
    expect(roomQuestion(carried, after)).toMatchObject({
      text: carried,
      targets: [],
    });
  });
});
