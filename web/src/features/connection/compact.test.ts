import { create } from "@bufbuild/protobuf";
import { describe, expect, it } from "vitest";

import {
  EventSchema,
  type Event,
} from "../../generated/croffle/v1/envelope_pb";
import { compactReply } from "./compact";

function event(cursor: number, kind: string, text = "", sessionId = 1n) {
  return create(EventSchema, {
    cursor: BigInt(cursor),
    kind,
    botId: 4n,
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
      1n,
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
    expect(rows(compactReply(kept, 1n, true))).toEqual(rows(kept));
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
      1n,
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
      1n,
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
    expect(rows(compactReply(events, 1n, false))).toEqual(rows(events));
    // Nothing to mark: the pieces go as usual.
    expect(
      rows(
        compactReply([event(3, "ai_tool"), event(4, "ai_delta")], 1n, false),
      ),
    ).toEqual([[3, "ai_tool", ""]]);
  });
});
