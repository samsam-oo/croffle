import { create } from "@bufbuild/protobuf";
import { describe, expect, it } from "vitest";

import {
  EventSchema,
  type Event,
} from "../../generated/croffle/v1/envelope_pb";
import { chatReaction, withChatReactions } from "./chatReactions";
import { decodeRpc, encodeRpc } from "./rpcWire";
import { buildTimeline } from "../chat/timeline";

function target(cursor = 1n) {
  return create(EventSchema, {
    cursor,
    kind: "user",
    botId: 1n,
    sessionId: 1n,
    actorId: 1n,
    text: "hello",
  });
}

function delta(cursor: bigint, of = 1n, on = true, by = "user", emoji = "👍") {
  return create(EventSchema, {
    cursor,
    kind: "chat_react",
    botId: 1n,
    sessionId: 1n,
    actorId: 1n,
    text: `{"of":${String(of)},"emoji":${JSON.stringify(emoji)},"on":${String(on)},"by":${JSON.stringify(by)}}`,
  });
}

const decoded = (event: Event) =>
  decodeRpc(encodeRpc(1, 0, { case: "event", value: event }));

describe("private reaction metadata", () => {
  it("decodes exact target cursors and future emoji without turning them into messages", () => {
    const of = 9007199254740993n;
    const reaction = delta(of + 1n, of, true, "bot", "🧑🏽‍❤️‍💋‍🧑🏻");
    expect(chatReaction(reaction)?.of).toBe(of);
    expect(decoded(reaction)?.payload).toMatchObject({
      case: "event",
      value: reaction,
    });
    expect(buildTimeline([target(), delta(2n)], 1n)).toEqual(
      buildTimeline([target()], 1n),
    );
  });

  it("accepts populated and empty snapshots but rejects invalid actors and stale changes", () => {
    const event = target();
    event.chatReactions = {
      $typeName: "croffle.v1.ChatReactions",
      changed: 3n,
      reactions: [
        {
          $typeName: "croffle.v1.PostReaction",
          emoji: "🇰🇷",
          by: ["user", "bot"],
        },
      ],
    };
    expect(decoded(event)).not.toBeNull();
    for (const kind of [
      "ai_started",
      "ai_boundary",
      "ai_delta",
      "assistant_part",
      "assistant",
      "ai_failed",
    ]) {
      expect(decoded({ ...event, kind })).not.toBeNull();
    }
    expect(
      decoded({
        ...event,
        chatReactions: { ...event.chatReactions, reactions: [] },
      }),
    ).not.toBeNull();
    for (const by of [["friend"], ["user", "user"]]) {
      expect(
        decoded({
          ...event,
          chatReactions: {
            ...event.chatReactions,
            reactions: [
              { $typeName: "croffle.v1.PostReaction", emoji: "👍", by },
            ],
          },
        }),
      ).toBeNull();
    }
    expect(
      decoded({
        ...event,
        chatReactions: { ...event.chatReactions, changed: 1n },
      }),
    ).toBeNull();
    expect(decoded({ ...event, kind: "ai_tool" })).toBeNull();
  });

  it("refuses malformed deltas and metadata above the per-actor bound", () => {
    for (const event of [
      delta(2n, 2n),
      delta(2n, 0n),
      delta(2n, 1n, true, "other"),
      delta(2n, 1n, true, "user", "😀".repeat(17)),
      { ...delta(2n), text: "not JSON" },
      { ...delta(2n), text: '{"of":"1","emoji":"👍","on":true,"by":"user"}' },
      { ...delta(2n), text: '{"of":1,"emoji":"👍","on":1,"by":"user"}' },
    ])
      expect(decoded(event)).toBeNull();
    expect(
      decoded({
        ...target(),
        chatReactions: {
          $typeName: "croffle.v1.ChatReactions",
          changed: 20n,
          reactions: Array.from({ length: 9 }, (_, i) => ({
            $typeName: "croffle.v1.PostReaction" as const,
            emoji: `${String(i)}️⃣`,
            by: ["user"],
          })),
        },
      }),
    ).toBeNull();
  });

  it("applies only newer deltas, deduplicates adds, and preserves bucket and actor order", () => {
    const event = target();
    const changes = [
      delta(2n),
      delta(3n, 1n, true, "bot"),
      delta(4n),
      delta(5n, 1n, true, "user", "🎉"),
      delta(6n, 1n, false),
    ];
    const [now] = withChatReactions(
      [event, ...changes],
      new Map([[1n, changes]]),
    );
    expect(now?.chatReactions).toMatchObject({
      changed: 6n,
      reactions: [
        { emoji: "👍", by: ["bot"] },
        { emoji: "🎉", by: ["user"] },
      ],
    });
    if (now === undefined) throw new Error("target missing");
    expect(withChatReactions([now], new Map([[1n, changes]]))).toEqual([now]);
    expect(
      withChatReactions(
        [now],
        new Map([
          [
            1n,
            [delta(7n, 1n, false, "bot"), delta(8n, 1n, false, "user", "🎉")],
          ],
        ]),
      )[0]?.chatReactions,
    ).toMatchObject({ changed: 8n, reactions: [] });
  });

  it("does not apply a reaction from another session to a history target", () => {
    const reaction = { ...delta(2n), sessionId: 2n };
    expect(withChatReactions([target()], new Map([[1n, [reaction]]]))).toEqual([
      target(),
    ]);
  });
});
