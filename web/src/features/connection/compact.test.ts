import { create } from "@bufbuild/protobuf";
import { describe, expect, it } from "vitest";

import {
  EventSchema,
  type Event,
} from "../../generated/croffle/v1/envelope_pb";
import { compactReply, compactTurn } from "./compact";
import { withChatReactions } from "./chatReactions";

/** The bot answering in session 1. */
const SPEAKER = { sessionId: 1n, botId: 4n };

function event(
  cursor: number,
  kind: string,
  text = "",
  sessionId = 1n,
  botId = 4n,
) {
  return create(EventSchema, {
    cursor: BigInt(cursor),
    kind,
    botId,
    sessionId,
    actorId: 5n,
    text,
  });
}

function rows(events: readonly Event[]) {
  return events.map((item) => [Number(item.cursor), item.kind, item.text]);
}

describe("compactReply", () => {
  it("marks where legacy pieces break around tool calls, in UTF-16 units", () => {
    const kept = compactReply(
      [
        event(2, "ai_delta", "Let me "),
        event(3, "ai_delta", "check 😀"),
        event(4, "ai_delta", "other", 9n),
        event(5, "ai_tool", "/schedule list"),
        event(6, "result", "none"),
        // No new text: no second mark.
        event(7, "approval_requested", "/schedule now"),
        event(8, "ai_delta", " Done"),
        event(9, "ai_tool", "/schedule list"),
        event(10, "ai_delta", " bye"),
        event(11, "assistant_part", "Let me check 😀 Done"),
      ],
      SPEAKER,
      true,
    );
    expect(rows(kept)).toEqual([
      [3, "ai_boundary", "15"],
      [4, "ai_delta", "other"],
      [5, "ai_tool", "/schedule list"],
      [6, "result", "none"],
      [7, "approval_requested", "/schedule now"],
      [8, "ai_boundary", "20"],
      [9, "ai_tool", "/schedule list"],
      [11, "assistant_part", "Let me check 😀 Done"],
    ]);
    expect(kept[0]).toMatchObject({ botId: 4n, sessionId: 1n, actorId: 5n });
    // Compacting again changes nothing.
    expect(rows(compactReply(kept, SPEAKER, true))).toEqual(rows(kept));
  });

  it.each([
    "ai_tool",
    "approval_requested",
    "ask_requested",
    "assistant_images",
    "notice_sent",
  ])(
    "preserves canonical reaction metadata on a legacy synthetic boundary before %s",
    (kind) => {
      const piece = event(3, "ai_delta", "there");
      piece.chatReactions = {
        $typeName: "croffle.v1.ChatReactions",
        changed: 8n,
        reactions: [
          { $typeName: "croffle.v1.PostReaction", emoji: "👍", by: ["user"] },
        ],
      };
      const kept = compactReply(
        [
          event(1, "ai_started"),
          event(2, "ai_delta", "Hi "),
          piece,
          event(4, kind, "/time"),
          event(5, "ai_delta", "Done"),
          event(6, "assistant", "Hi thereDone"),
        ],
        SPEAKER,
        true,
      );
      expect(kept.find(({ cursor }) => cursor === 3n)).toMatchObject({
        kind: "ai_boundary",
        text: "8",
        chatReactions: piece.chatReactions,
      });
      expect(kept.some(({ kind }) => kind === "ai_delta")).toBe(false);
      const delta = event(
        9,
        "chat_react",
        '{"of":3,"emoji":"👍","on":true,"by":"bot"}',
      );
      expect(
        withChatReactions(kept, new Map([[3n, [delta]]])).find(
          ({ cursor }) => cursor === 3n,
        )?.chatReactions,
      ).toMatchObject({
        changed: 9n,
        reactions: [{ emoji: "👍", by: ["user", "bot"] }],
      });
    },
  );

  it("marks where legacy pieces break around a gallery", () => {
    const kept = compactReply(
      [
        event(2, "ai_delta", "Look:"),
        event(3, "assistant_images", "two cats"),
        event(4, "ai_delta", " cute"),
      ],
      SPEAKER,
      true,
    );
    expect(rows(kept)).toEqual([
      [2, "ai_boundary", "5"],
      [3, "assistant_images", "two cats"],
    ]);
  });

  it("trusts the engine's own marks over the pieces from its first one on", () => {
    const kept = compactReply(
      [
        event(2, "ai_delta", "Hi"),
        // The guard held back " there" when the tool began.
        event(3, "ai_boundary", "8"),
        event(4, "ai_tool", "/schedule now"),
        event(5, "ai_delta", " there"),
        event(6, "ai_tool", "/schedule list"),
      ],
      SPEAKER,
      true,
    );
    expect(rows(kept)).toEqual([
      [3, "ai_boundary", "8"],
      [4, "ai_tool", "/schedule now"],
      [6, "ai_tool", "/schedule list"],
    ]);
  });

  it("marks only tool calls before the first kept mark when a page rejoins a compacted turn", () => {
    // Raw pieces of the page, then the held part already compacted whole.
    const kept = compactReply(
      [
        event(2, "ai_delta", "ab"),
        event(3, "ai_tool", "/a"),
        event(4, "ai_delta", "cd"),
        event(6, "ai_boundary", "7"),
        event(7, "ai_tool", "/b"),
      ],
      SPEAKER,
      true,
    );
    expect(rows(kept)).toEqual([
      [2, "ai_boundary", "2"],
      [3, "ai_tool", "/a"],
      [6, "ai_boundary", "7"],
      [7, "ai_tool", "/b"],
    ]);
  });

  it("keeps a legacy tool turn cut off at its start as it is", () => {
    const events = [
      event(2, "ai_delta", "ab"),
      event(3, "ai_tool", "/a"),
      event(4, "ai_delta", "cd"),
    ];
    expect(rows(compactReply(events, SPEAKER, false))).toEqual(rows(events));
    // Nothing to mark: the pieces go as usual.
    expect(
      rows(
        compactReply(
          [event(3, "ai_tool"), event(4, "ai_delta")],
          SPEAKER,
          false,
        ),
      ),
    ).toEqual([[3, "ai_tool", ""]]);
  });

  it("compacts one bot's turn and leaves the turns other bots run alongside it whole", () => {
    // Bots 4 and 6 answer the same message in session 1 at once.
    const events = [
      event(1, "user", "@all hi"),
      event(2, "ai_started"),
      event(3, "ai_started", "", 1n, 6n),
      event(4, "ai_delta", "Hel", 1n, 6n),
      event(5, "ai_delta", "Hi"),
      event(6, "ai_tool", "/time", 1n, 6n),
      event(7, "ai_delta", "lo", 1n, 6n),
      event(8, "ai_tool", "/time"),
    ];
    const ended = event(9, "assistant", "Hi");
    compactTurn(events, ended);
    events.push(ended);
    expect(rows(events)).toEqual([
      [1, "user", "@all hi"],
      [2, "ai_started", ""],
      [3, "ai_started", ""],
      [4, "ai_delta", "Hel"],
      [5, "ai_boundary", "2"],
      [6, "ai_tool", "/time"],
      [7, "ai_delta", "lo"],
      [8, "ai_tool", "/time"],
      [9, "assistant", "Hi"],
    ]);
    // The other bot's turn compacts from its own start once it ends, its
    // break placed by its own pieces only.
    const other = event(10, "assistant", "Hello", 1n, 6n);
    compactTurn(events, other);
    events.push(other);
    expect(rows(events)).toEqual([
      [1, "user", "@all hi"],
      [2, "ai_started", ""],
      [3, "ai_started", ""],
      [4, "ai_boundary", "3"],
      [5, "ai_boundary", "2"],
      [6, "ai_tool", "/time"],
      [8, "ai_tool", "/time"],
      [9, "assistant", "Hi"],
      [10, "assistant", "Hello"],
    ]);
    expect(events.map((item) => item.botId)).toEqual([
      4n,
      4n,
      6n,
      6n,
      4n,
      6n,
      4n,
      4n,
      6n,
    ]);
  });

  it("keeps a steered message and its mark while dropping the pieces", () => {
    const kept = compactReply(
      [
        event(2, "ai_delta", "Hel"),
        event(3, "user", "shorter please"),
        // The guard still held "lo" when the message went in.
        event(4, "ai_steered", "3:5"),
        event(5, "ai_delta", "lo. Ok"),
        event(6, "ai_boundary", "11"),
        event(7, "ai_tool", "/time"),
      ],
      { sessionId: 1n, botId: 4n },
      true,
    );
    expect(rows(kept)).toEqual([
      [3, "user", "shorter please"],
      [4, "ai_steered", "3:5"],
      [6, "ai_boundary", "11"],
      [7, "ai_tool", "/time"],
    ]);
  });
});
