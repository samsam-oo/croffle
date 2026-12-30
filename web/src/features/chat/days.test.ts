import { create } from "@bufbuild/protobuf";
import { describe, expect, it } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { ChatEvent } from "../connection";
import { dayBreaks } from "./days";
import { buildTimeline } from "./timeline";

const SESSION = 10n;

/** Local time on a December 2026 day, so the test holds in any time zone. */
function at(day: number, hour: number, minute = 0): number {
  return new Date(2026, 11, day, hour, minute).getTime();
}

function event(
  cursor: bigint,
  kind: string,
  time: number,
  text = "",
): ChatEvent {
  return create(EventSchema, {
    cursor,
    kind,
    botId: 1n,
    sessionId: SESSION,
    text,
    actorId: 3n,
    createdAtMs: BigInt(time),
  });
}

function breaksOf(events: readonly ChatEvent[]): ReadonlyMap<string, number> {
  return dayBreaks(buildTimeline(events, SESSION), events, false);
}

describe("dayBreaks", () => {
  it("dates only the first entry of each new local day, never the first one", () => {
    const events = [
      event(1n, "user", at(19, 10), "morning"),
      event(2n, "user", at(19, 23, 59), "before midnight"),
      event(3n, "user", at(20, 0), "at midnight"),
      event(4n, "user", at(20, 9), "same day"),
      event(5n, "user", at(22, 9), "two days on"),
    ];

    expect(breaksOf(events)).toEqual(
      new Map([
        ["3", at(20, 0)],
        ["5", at(22, 9)],
      ]),
    );
    expect(breaksOf(events.slice(3, 4)).size).toBe(0);
  });

  it("dates the first dated entry too once nothing comes before it", () => {
    const events = [
      event(1n, "user", 0, "legacy"),
      event(2n, "user", at(19, 10), "first dated"),
      event(3n, "user", at(19, 11), "same day"),
    ];
    expect(dayBreaks(buildTimeline(events, SESSION), events, true)).toEqual(
      new Map([["2", at(19, 10)]]),
    );
  });

  it("dates the first entry shown, not a channel message before it", () => {
    const events = [
      event(1n, "user", at(19, 10), "hello"),
      event(2n, "channel", at(20, 8), "slack 1.1 in U0PERSON1\nhi"),
      event(3n, "user", at(20, 9), "next day"),
      event(4n, "channel", at(21, 8), "slack 1.2 out Scout\nhi"),
    ];

    expect(breaksOf(events)).toEqual(new Map([["3", at(20, 9)]]));
  });

  it("dates nothing logged without a time", () => {
    const events = [
      event(1n, "user", 0, "legacy"),
      event(2n, "user", at(19, 10), "first dated"),
      event(3n, "user", 0, "legacy again"),
      event(4n, "user", at(20, 10), "next day"),
    ];

    expect(breaksOf(events)).toEqual(new Map([["4", at(20, 10)]]));
    expect(breaksOf([event(1n, "user", 0), event(2n, "user", 0)]).size).toBe(0);
  });

  it("keeps a reply that waited below its tool call in the call's day", () => {
    const events = [
      event(1n, "user", at(19, 23, 58), "check"),
      event(2n, "ai_started", at(19, 23, 59)),
      event(3n, "ai_tool", at(20, 0, 1), "time"),
      event(4n, "result", at(20, 0, 1), "00:01"),
      event(5n, "assistant", at(20, 0, 2), "Past midnight."),
      event(6n, "user", at(20, 0, 3), "thanks"),
    ];
    const items = buildTimeline(events, SESSION);
    // The reply, keyed by its start on the day before, sits below the call.
    expect(items.map((item) => item.key)).toEqual(["1", "3", "2", "6"]);

    expect(dayBreaks(items, events, false)).toEqual(
      new Map([["3", at(20, 0, 1)]]),
    );
  });

  it("keeps the dates in place while a reply waits below a call, then speaks", () => {
    const events = [
      event(1n, "user", at(19, 23, 57), "check"),
      event(2n, "ai_started", at(19, 23, 58)),
      event(3n, "ai_delta", at(19, 23, 58), "Checking."),
      event(4n, "ai_boundary", at(19, 23, 59), "9"),
      event(5n, "ai_tool", at(20, 0, 1), "/time"),
      event(6n, "result", at(20, 0, 2), "00:02"),
      event(7n, "ai_delta", at(20, 0, 3), " Past midnight."),
      event(8n, "assistant", at(20, 0, 4), "Checking. Past midnight."),
    ];
    // From the running call to the stored reply, only the call opens the day.
    for (let count = 5; count <= events.length; count += 1) {
      expect(breaksOf(events.slice(0, count))).toEqual(
        new Map([["5", at(20, 0, 1)]]),
      );
    }
  });
});
