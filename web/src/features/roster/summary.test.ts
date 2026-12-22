import { create } from "@bufbuild/protobuf";
import { describe, expect, it } from "vitest";

import type { Bot, ChatRoom } from "../connection";
import {
  EventSchema,
  type Event,
} from "../../generated/croffle/v1/envelope_pb";
import { actionLabels } from "../chat/text";
import { summarize } from "./summary";

const DEVICE = 3n;
const bots: readonly Bot[] = [
  { id: 1, name: "Scout", sessionId: 11n },
  { id: 2, name: "Ada", sessionId: 12n },
  { id: 3, name: "Bo", sessionId: 13n },
];
const room: ChatRoom = {
  id: 20,
  botId: 1,
  members: [1, 2, 3],
  title: "Team",
  folderId: null,
  pinned: false,
  archived: false,
  activity: 0,
};

function event(cursor: number, kind: string, text = "", botId = 2n): Event {
  return create(EventSchema, {
    cursor: BigInt(cursor),
    kind,
    botId,
    sessionId: 20n,
    actorId: DEVICE,
    text,
  });
}

const summary = (events: readonly Event[], among = bots) =>
  summarize(events, [room], among, { deviceId: DEVICE }).get(room.id);

describe("summarize a chat with channel messages", () => {
  const received = event(3, "channel", "slack 1.1 in U0PERSON1\nsecret plan");
  const refused = event(4, "channel", "slack 1.1 failed Scout\nlimited");

  it("tells nothing of them, on their own or after the chat's own events", () => {
    expect(summary([received, refused])).toEqual({
      state: "idle",
      preview: null,
    });
    const own = [event(1, "user", "/run@2 ls"), event(2, "result", "notes.md")];
    const alone = summary(own);
    expect(alone?.state).toBe("done");
    expect(summary([...own, received, refused])).toEqual(alone);
  });
});

describe("summarize with members answering at once", () => {
  const start = [
    event(1, "user", "@Ada @Bo status?"),
    event(2, "ai_started", "1"),
    event(3, "ai_started", "1", 3n),
    event(4, "ai_delta", "Working on it"),
    event(5, "assistant", "All good", 3n),
  ];

  it("stays busy while one reply still streams after another ended", () => {
    expect(summary(start)).toEqual({
      state: "thinking",
      preview: "Bo: All good",
    });
  });

  it("is blocked when any reply to the message failed, whichever ended last", () => {
    expect(summary([...start, event(6, "ai_failed", "unavailable")])).toEqual({
      state: "blocked",
      preview: "Bo: All good",
    });
  });

  it("labels a command after several mentions instead of quoting it", () => {
    const preview = summary([
      event(1, "user", "@Ada @Bo /write notes.txt\nsecret"),
    ])?.preview;
    expect(preview).toBe(`You: ${actionLabels.write}`);
  });

  it("tells members of the same name apart without their IDs", () => {
    const twins = bots.map((bot) =>
      bot.id === 1 ? bot : { ...bot, name: "Ada" },
    );
    const sent = event(1, "user", "@#3 status?");
    expect(summary([sent], twins)?.preview).toBe("You: @Ada (2) status?");
    expect(
      summary(
        [
          sent,
          event(2, "ai_started", "1", 3n),
          event(3, "assistant", "All good", 3n),
        ],
        twins,
      )?.preview,
    ).toBe("Ada (2): All good");
  });

  it("says another device sent a message without naming its record", () => {
    const sent = event(1, "user", "Any news?");
    sent.actorId = 41n;
    expect(summary([sent])?.preview).toBe("Another device: Any news?");
  });
});
