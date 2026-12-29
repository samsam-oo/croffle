import { create } from "@bufbuild/protobuf";
import { describe, expect, it } from "vitest";

import {
  EventSchema,
  type Event,
} from "../../generated/croffle/v1/envelope_pb";
import { moodsIn } from "./moods";
import { buildTimeline } from "./timeline";

const SESSION = 10n;

/** The moods after `steps`, each a kind, a text, a bot, and an approval. */
function moods(
  own: number | null,
  ...steps: readonly (readonly [
    kind: string,
    text?: string,
    botId?: bigint,
    approvalId?: bigint,
  ])[]
) {
  const events: readonly Event[] = steps.map(
    ([kind, text = "", botId = 1n, approvalId = 0n], at) =>
      create(EventSchema, {
        cursor: BigInt(at + 1),
        kind,
        text,
        botId,
        approvalId,
        sessionId: SESSION,
        actorId: 3n,
      }),
  );
  return Object.fromEntries(
    moodsIn(buildTimeline(events, SESSION), events, own),
  );
}

const ASKED = [["user", "Hello"], ["ai_started"]] as const;

describe("the mood of a direct chat's bot", () => {
  it.each([
    ["nothing said", [], undefined],
    ["a message without a turn yet", [["user", "Hello"]], undefined],
    ["a reply begun", ASKED, "thinking"],
    ["words coming in", [...ASKED, ["ai_delta", "Well"]], "thinking"],
    ["a tool call", [...ASKED, ["ai_tool", "/time"]], "working"],
    [
      "a call answered",
      [...ASKED, ["ai_tool", "/time"], ["result", "ok"]],
      "thinking",
    ],
    [
      "an approval, also with words after it",
      [
        ...ASKED,
        ["approval_requested", "/run ls", 1n, 7n],
        ["ai_delta", "Waiting"],
      ],
      "waiting",
    ],
    [
      "an approved action running",
      [
        ...ASKED,
        ["approval_requested", "/run ls", 1n, 7n],
        ["approval_approved", "", 1n, 7n],
      ],
      "working",
    ],
    ["a person's command running", [["user", "/run ls"]], "working"],
    [
      "a command that worked",
      [
        ["user", "/run ls"],
        ["result", "notes.md"],
      ],
      "done",
    ],
    [
      "a command that failed",
      [
        ["user", "/run ls"],
        ["error", "unavailable"],
      ],
      "blocked",
    ],
    ["a reply that ended", [...ASKED, ["assistant", "Hi"]], "done"],
    ["a reply that failed", [...ASKED, ["ai_failed", "limited"]], "blocked"],
    ["a reply that was stopped", [...ASKED, ["ai_cancelled"]], "stopped"],
    [
      "a new message after a failure",
      [...ASKED, ["ai_failed", "limited"], ["user", "Again"]],
      undefined,
    ],
    [
      "a new turn after a stop",
      [...ASKED, ["ai_cancelled"], ["user", "Again"], ["ai_started"]],
      "thinking",
    ],
    [
      "a message sent to it as it works",
      [...ASKED, ["ai_tool", "/time"], ["user", "Hurry"]],
      "working",
    ],
  ] as const)("after %s", (_what, steps, mood) => {
    expect(moods(1, ...steps)[1]).toBe(mood);
  });
});

describe("the moods in a group", () => {
  const both = [
    ["user", "@Ada @Bo status?", 2n],
    ["ai_started", "1", 2n],
    ["ai_started", "1", 3n],
  ] as const;

  it("tells apart what each bot does", () => {
    expect(
      moods(null, ...both, ["ai_tool", "/time", 2n], ["ai_delta", "Well", 3n]),
    ).toEqual({ 2: "working", 3: "thinking" });
  });

  it("finds the bot whose action waits for approval", () => {
    expect(
      moods(
        null,
        ...both,
        ["approval_requested", "/run ls", 2n, 7n],
        ["ai_delta", "Well", 3n],
      ),
    ).toEqual({ 2: "waiting", 3: "thinking" });
  });

  it("gives an approval without a bot to the only one whose turn it is", () => {
    expect(
      moods(
        null,
        ["user", "@Bo status?", 3n],
        ["ai_started", "1", 3n],
        ["approval_requested", "/run ls", 0n, 7n],
      ),
    ).toEqual({ 3: "waiting" });
  });

  it("keeps how each reply to the latest message ended", () => {
    expect(
      moods(
        null,
        ...both,
        ["ai_failed", "limited", 2n],
        ["assistant", "Good", 3n],
      ),
    ).toEqual({ 2: "blocked", 3: "done" });
  });
});
