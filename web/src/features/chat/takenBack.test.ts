import { create } from "@bufbuild/protobuf";
import { describe, expect, it } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { ChatEvent } from "../connection";
import { lastRewind, takenBack } from "./takenBack";

/** A log of `[cursor, kind, text, bot]`. */
function logOf(
  events: readonly (readonly [number, string, string?, number?])[],
): ChatEvent[] {
  return events.map(([cursor, kind, text = "", bot = 7]) =>
    create(EventSchema, {
      cursor: BigInt(cursor),
      kind,
      text,
      botId: BigInt(bot),
      sessionId: 10n,
    }),
  );
}

const job = (id: number, state: string) =>
  JSON.stringify({ id, state, started: 1 });

function gone(events: readonly ChatEvent[], first: bigint) {
  const { has, count } = takenBack(events, first);
  return {
    count,
    cursors: events.flatMap(({ cursor }) =>
      has(String(cursor)) ? [Number(cursor)] : [],
    ),
  };
}

describe("takenBack", () => {
  it("keeps native compaction with its answering turn across a queued message", () => {
    const events = logOf([
      [1, "user", "first"],
      [2, "ai_started"],
      [3, "user", "queued"],
      [4, "context_compacted"],
      [5, "assistant", "first answer"],
      [6, "ai_started", "3"],
      [7, "assistant", "queued answer"],
    ]);
    expect(gone(events, 3n)).toEqual({ count: 2, cursors: [3, 6, 7] });
    expect(gone(events, 1n)).toEqual({
      count: 4,
      cursors: [1, 2, 3, 4, 5, 6, 7],
    });
  });

  it("takes standalone compaction by position, not another bot's open turn", () => {
    const events = logOf([
      [1, "user", "first"],
      [2, "ai_started"],
      [3, "user", "queued"],
      [4, "context_compacted", "", 8],
      [5, "context_compacted"],
      [6, "assistant", "first answer"],
      [7, "context_compacted"],
    ]);
    expect(gone(events, 3n)).toEqual({ count: 1, cursors: [3, 4, 7] });
  });

  it("keeps compaction before a steering boundary but removes it after", () => {
    const events = logOf([
      [1, "user", "first"],
      [2, "ai_started"],
      [3, "user", "correction"],
      [4, "context_compacted"],
      [5, "ai_steered", "3:1"],
      [6, "context_compacted"],
      [7, "assistant", "corrected answer"],
    ]);
    expect(gone(events, 3n)).toEqual({ count: 1, cursors: [3, 5, 6, 7] });
  });

  it("leaves a reply to an earlier message that was still written", () => {
    // Messages 4 and 5 arrive while the reply to 1 runs, and wait.
    const events = logOf([
      [1, "user", "a"],
      [2, "ai_started"],
      [3, "ai_delta", "b"],
      [4, "user", "c"],
      [5, "user", "d"],
      [6, "ai_delta", "e"],
      [7, "assistant", "be"],
      [8, "ai_started", "4"],
      [9, "assistant", "f"],
      [10, "ai_started", "5"],
      [11, "assistant", "g"],
    ]);
    expect(gone(events, 4n)).toEqual({
      count: 4,
      cursors: [4, 5, 8, 9, 10, 11],
    });
    expect(gone(events, 5n)).toEqual({ count: 2, cursors: [5, 10, 11] });
  });

  it("cuts a reply where it took the message in, without counting it", () => {
    const events = logOf([
      [1, "user", "a"],
      [2, "ai_started"],
      [3, "user", "b"],
      [4, "ai_delta", "c"],
      [5, "ai_steered", "3:1"],
      [6, "ai_delta", "d"],
      [7, "assistant", "cd"],
    ]);
    expect(gone(events, 3n)).toEqual({ count: 1, cursors: [3, 5, 6, 7] });
  });

  it("counts no reply without a word, nor what a node command answered", () => {
    const events = logOf([
      [1, "user", "/run 2 ls"],
      [2, "result", "a"],
      [3, "user", "b"],
      [4, "ai_started"],
      [5, "ai_failed", "no_account"],
    ]);
    expect(gone(events, 1n)).toEqual({ count: 2, cursors: [1, 2, 3, 4, 5] });
  });

  it("counts a reply of images alone, once with its words", () => {
    const events = logOf([
      [1, "user", "a"],
      [2, "ai_started"],
      [3, "ai_tool", "/images generate"],
      [4, "result", '{"account":3}'],
      [5, "assistant_images"],
      [6, "ai_cancelled"],
      [7, "user", "b"],
      [8, "ai_started"],
      [9, "assistant_images"],
      [10, "assistant", "c"],
    ]);
    expect(gone(events, 7n).count).toBe(2);
    expect(gone(events, 1n).count).toBe(4);
    // The row of a picture goes with its step.
    expect(takenBack(events, 1n).has("03")).toBe(true);
    expect(takenBack(events, 7n).has("03")).toBe(false);
  });

  it("takes along what a command tells with the turn that began it", () => {
    const events = logOf([
      [1, "user", "a"],
      [2, "ai_started"],
      [3, "job_state", job(1, "running")],
      [4, "assistant", "b"],
      [5, "user", "c"],
      [6, "ai_started"],
      [7, "job_state", job(2, "running")],
      [8, "job_state", job(1, "succeeded")],
      // Began before what is loaded.
      [9, "job_state", job(9, "failed")],
      [10, "assistant", "d"],
      [11, "job_state", job(2, "succeeded")],
      [12, "job_done", "Background command 1 succeeded"],
      [13, "ai_started", "12"],
      [14, "assistant", "e"],
    ]);
    expect(gone(events, 5n)).toEqual({
      count: 3,
      cursors: [5, 6, 7, 10, 11, 12, 13, 14],
    });
  });
});

describe("lastRewind", () => {
  it("can still be undone once a command ended, but not once it is told", () => {
    const ended = logOf([
      [20, "chat_rewound", "3:2"],
      [21, "job_state", job(1, "succeeded")],
    ]);
    expect(lastRewind(ended, 10n)).toEqual({ id: 20n, count: 2 });
    const done = logOf([[22, "job_done", "Background command 1 succeeded"]]);
    expect(lastRewind([...ended, ...done], 10n)).toBeNull();
  });

  it("is the one before again once a later one was undone", () => {
    const events = logOf([
      [1, "user", "a"],
      [20, "chat_rewound", "5:4"],
      [21, "chat_rewound", "3:2"],
      [22, "chat_restored", "21"],
    ]);
    expect(lastRewind(events, 10n)).toEqual({ id: 20n, count: 4 });
  });

  it("takes the new ending of a reply that was cut for nothing said since", () => {
    const cut = logOf([
      [2, "ai_started"],
      [20, "chat_rewound", "3:1"],
      [21, "assistant", "c"],
    ]);
    expect(lastRewind(cut, 10n)).toEqual({ id: 20n, count: 1 });
    const answered = logOf([
      [20, "chat_rewound", "3:1"],
      [21, "user", "d"],
      [22, "ai_started"],
      [23, "assistant", "e"],
    ]);
    expect(lastRewind(answered, 10n)).toBeNull();
  });
});
