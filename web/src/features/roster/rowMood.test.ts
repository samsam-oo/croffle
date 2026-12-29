import { create } from "@bufbuild/protobuf";
import { describe, expect, it } from "vitest";

import {
  EventSchema,
  type Event,
} from "../../generated/croffle/v1/envelope_pb";
import type { Bot, ChatRoom } from "../connection";
import { rowMood, summarize } from "./summary";

const bots: readonly Bot[] = [
  { id: 1, name: "Scout", sessionId: 10n },
  { id: 2, name: "Ada", sessionId: 20n },
];
const direct: ChatRoom = {
  id: 10,
  botId: 1,
  members: [],
  title: "General",
  folderId: null,
  pinned: false,
  archived: false,
  activity: 1,
};
const group: ChatRoom = { ...direct, members: [1, 2] };

/** What the row of `chat` shows after `steps`, each a kind, text and bot. */
function shown(
  chat: ChatRoom,
  steps: readonly (readonly [kind: string, text?: string, botId?: bigint])[],
  { asking = false, offline = false } = {},
) {
  const events: readonly Event[] = steps.map(
    ([kind, text = "", botId = 1n], at) =>
      create(EventSchema, {
        cursor: BigInt(at + 1),
        kind,
        text,
        botId,
        sessionId: 10n,
        actorId: 3n,
      }),
  );
  const summary = summarize(events, [chat], bots, { deviceId: 3n }).get(10);
  const state = asking ? "asking" : summary?.state;
  return rowMood(chat, state, summary?.mood, offline);
}

const ASKED = [["user", "Hello"], ["ai_started"]] as const;

describe("the mood of a chat's row", () => {
  it.each([
    ["thinking", ASKED],
    ["working", [...ASKED, ["ai_tool", "/time"]]],
    ["blocked", [...ASKED, ["ai_failed", "limited"]]],
    ["stopped", [...ASKED, ["ai_cancelled"]]],
    // A reply that ended is nothing to show; a command that worked is.
    ["idle", [...ASKED, ["assistant", "Hi"]]],
    [
      "done",
      [
        ["user", "/run ls"],
        ["result", "notes.md"],
      ],
    ],
  ] as const)("is %s", (mood, steps) => {
    expect(shown(direct, steps)).toBe(mood);
  });

  it("is that of the chat's own bot, not of a guest", () => {
    const guest = [
      ["user", "@Ada Hello", 2n],
      ["ai_started", "", 2n],
    ] as const;
    expect(shown(direct, guest)).toBe("idle");
    expect(shown(direct, guest, { asking: true })).toBe("idle");
    expect(shown(direct, ASKED, { asking: true })).toBe("asking");
  });

  it("stays idle for a group, unless the engine is gone", () => {
    expect(shown(group, ASKED)).toBe("idle");
    expect(shown(group, ASKED, { offline: true })).toBe("offline");
    expect(shown(direct, ASKED, { offline: true })).toBe("offline");
  });
});
