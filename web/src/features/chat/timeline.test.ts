import { create } from "@bufbuild/protobuf";
import { describe, expect, it } from "vitest";

import {
  EventSchema,
  type Event,
} from "../../generated/croffle/v1/envelope_pb";
import { compactTurn } from "../connection";
import { settleArchive } from "./archive";
import {
  activityOf,
  buildTimeline,
  openReplies,
  openReply,
  type Item,
} from "./timeline";

const SESSION = 10n;

function event(
  cursor: number,
  kind: string,
  text = "",
  fields: { botId?: bigint; approvalId?: bigint; actorId?: bigint } = {},
): Event {
  return create(EventSchema, {
    cursor: BigInt(cursor),
    kind,
    botId: fields.botId ?? 1n,
    sessionId: SESSION,
    actorId: fields.actorId ?? 3n,
    approvalId: fields.approvalId ?? 0n,
    text,
  });
}

/** Each item as key, type, and what it shows: text and state, or action. */
function shown(items: readonly Item[]) {
  return items.map((item) => {
    switch (item.type) {
      case "reply":
        return [item.key, item.state, item.text];
      case "tool":
      case "approval":
        return [item.key, item.type, item.action];
      case "user":
      case "note":
      case "outcome":
        return [item.key, item.type, item.text];
      default:
        return [item.key, item.type];
    }
  });
}

const timeline = (events: readonly Event[]) => buildTimeline(events, SESSION);

/** The log as the client keeps it once `ending` completes the turn. */
const compacted = (events: readonly Event[], ending: Event) => {
  const kept = events.slice();
  compactTurn(kept, ending);
  return [...kept, ending];
};

/** The keys of the open replies that have nothing to show yet. */
const waiting = (items: readonly Item[]) =>
  openReplies(items)
    .filter((reply) => reply.text === "")
    .map((reply) => reply.key);

describe("buildTimeline", () => {
  it("splits a turn at its tool call, giving words held across it to the message before", () => {
    const start = [
      event(1, "user", "what time is it?"),
      event(2, "ai_started"),
      event(3, "ai_delta", "Let me "),
      // The guard still holds "check" back: the offset counts it.
      event(4, "ai_boundary", "12"),
      event(5, "ai_tool", "/time"),
    ];
    const running = timeline(start);
    expect(shown(running)).toEqual([
      ["1", "user", "what time is it?"],
      ["2", "done", "Let me "],
      ["5", "tool", "/time"],
      ["4", "streaming", ""],
    ]);
    // One reply waits below the call; Stop still ends the turn.
    expect(openReplies(running)).toHaveLength(1);
    expect(openReply(running)?.turn).toBe(2n);
    expect(activityOf(running)).toBe("running");

    const live = [
      ...start,
      event(6, "result", "12:00"),
      event(7, "ai_delta", "check It is "),
      event(8, "user", "and tomorrow?"),
      event(9, "ai_delta", "noon."),
    ];
    expect(shown(timeline(live))).toEqual([
      ["1", "user", "what time is it?"],
      ["2", "done", "Let me check"],
      ["5", "tool", "/time"],
      ["4", "streaming", " It is noon."],
      ["8", "user", "and tomorrow?"],
    ]);

    const ending = event(10, "assistant", "Let me check It is noon.");
    const done = shown(timeline([...live, ending]));
    // Once the pieces are dropped, the stored text splits the same way.
    const compacted = live.filter((item) => item.kind !== "ai_delta");
    expect(shown(timeline([...compacted, ending]))).toEqual(done);
    expect(done).toEqual([
      ["1", "user", "what time is it?"],
      ["2", "done", "Let me check"],
      ["5", "tool", "/time"],
      ["4", "done", " It is noon."],
      ["8", "user", "and tomorrow?"],
    ]);
  });

  it("counts offsets in UTF-16 units across parts, Korean, and emoji", () => {
    const items = timeline([
      event(1, "ai_started"),
      event(2, "ai_boundary", "6"),
      event(3, "ai_tool", "/time"),
      event(4, "result", "12:00"),
      event(5, "ai_boundary", "9"),
      event(6, "approval_requested", "/run date", { approvalId: 7n }),
      event(7, "approval_approved", "", { approvalId: 7n }),
      event(8, "result", "Mon", { approvalId: 7n }),
      event(9, "assistant_part", "지금 😀 "),
      event(10, "assistant", "정오 끝"),
    ]);
    expect(shown(items)).toEqual([
      ["1", "done", "지금 😀 "],
      ["3", "tool", "/time"],
      ["2", "done", "정오 "],
      ["6", "approval", "/run date"],
      ["5", "done", "끝"],
    ]);
  });

  it("splits an older turn without boundaries where its pieces stopped", () => {
    const live = [
      event(1, "ai_started"),
      event(2, "ai_delta", "Let me "),
      event(3, "ai_delta", "check 😀"),
      event(4, "ai_tool", "/schedule list"),
      event(5, "result", "none"),
      event(6, "ai_tool", "/schedule now"),
      event(7, "ai_delta", " Done"),
    ];
    // The reply waits below each call by the key its words then take.
    for (const calls of [4, 5, 6]) {
      const running = timeline(live.slice(0, calls));
      expect(waiting(running)).toEqual(["3"]);
      expect(running.at(-1)?.key).toBe("3");
    }
    const ending = event(8, "assistant", "Let me check 😀 Done");
    const expected = [
      ["1", "done", "Let me check 😀"],
      ["4", "tool", "/schedule list"],
      ["6", "tool", "/schedule now"],
      ["3", "done", " Done"],
    ];
    expect(shown(timeline([...live, ending]))).toEqual(expected);
    // The app marks the split where the last piece before the call was.
    const marked = [
      event(1, "ai_started"),
      event(3, "ai_boundary", "15"),
      event(4, "ai_tool", "/schedule list"),
      event(5, "result", "none"),
      event(6, "ai_tool", "/schedule now"),
      ending,
    ];
    expect(shown(timeline(marked))).toEqual(expected);
  });

  it("shows a turn that calls a tool first as one reply below the call", () => {
    const start = [
      event(1, "user", "list them"),
      event(2, "ai_started"),
      event(3, "ai_tool", "/schedule list"),
    ];
    const running = timeline(start);
    expect(shown(running)).toEqual([
      ["1", "user", "list them"],
      ["3", "tool", "/schedule list"],
      ["2", "streaming", ""],
    ]);
    // The reply goes on waiting below the call, and Stop stays.
    expect(waiting(running)).toEqual(["2"]);
    expect(activityOf(running)).toBe("running");
    expect(openReply(running)?.key).toBe("2");

    const answered = timeline([...start, event(4, "result", "none")]);
    expect(shown(answered)).toEqual(shown(running));
    expect(activityOf(answered)).toBe("replying");

    const done = timeline([
      ...start,
      event(4, "result", "none"),
      event(5, "assistant", "Nothing is scheduled."),
    ]);
    expect(shown(done).slice(1)).toEqual([
      ["3", "tool", "/schedule list"],
      ["2", "done", "Nothing is scheduled."],
    ]);
  });

  it("keeps one reply waiting at the end through every step after its words", () => {
    const steps = [
      event(1, "ai_started"),
      event(2, "ai_delta", "Checking."),
      event(3, "ai_boundary", "9"),
      event(4, "ai_tool", "/time"),
      event(5, "result", "12:00"),
      event(6, "ai_tool", "/schedule list"),
      event(7, "error", "unavailable"),
      event(8, "ai_boundary", "9"),
      event(9, "approval_requested", "/run date", { approvalId: 7n }),
      event(10, "approval_approved", "", { approvalId: 7n }),
      event(11, "result", "Mon", { approvalId: 7n }),
    ];
    for (let count = 4; count <= steps.length; count += 1) {
      const items = timeline(steps.slice(0, count));
      expect(shown(items)[0]).toEqual(["1", "done", "Checking."]);
      expect(openReplies(items).map((reply) => reply.key)).toEqual(["3"]);
      expect(shown(items).at(-1)).toEqual(["3", "streaming", ""]);
    }
    // The first words after the last step take its place.
    expect(
      shown(timeline([...steps, event(12, "ai_delta", " Monday.")])).at(-1),
    ).toEqual(["3", "streaming", " Monday."]);
    // Each ending leaves nothing waiting.
    for (const ending of [
      event(12, "assistant", "Checking."),
      event(12, "ai_cancelled"),
      event(12, "ai_failed", "unavailable"),
    ]) {
      const ended = timeline([...steps, ending]);
      expect(openReplies(ended)).toEqual([]);
      expect(activityOf(ended)).toBe("idle");
    }
  });

  it("waits once when a call overtakes the words before it", () => {
    // The guard still holds all of "Let me check": only its length is known.
    const start = [
      event(1, "ai_started"),
      event(2, "ai_boundary", "12"),
      event(3, "ai_tool", "/time"),
    ];
    expect(shown(timeline(start))).toEqual([
      ["3", "tool", "/time"],
      ["1", "streaming", ""],
    ]);

    const released = timeline([...start, event(4, "ai_delta", "Let me check")]);
    expect(shown(released)).toEqual([
      ["1", "done", "Let me check"],
      ["3", "tool", "/time"],
      ["2", "streaming", ""],
    ]);
  });

  it("makes no message of the blank lines before a call, live and replayed", () => {
    const live = [
      event(1, "ai_started"),
      event(2, "ai_delta", "\n\n"),
      event(3, "ai_boundary", "2"),
      event(4, "ai_tool", "/time"),
      event(5, "result", "12:00"),
    ];
    expect(shown(timeline(live))).toEqual([
      ["4", "tool", "/time"],
      ["1", "streaming", ""],
    ]);
    const spoken = [...live, event(6, "ai_delta", "Noon.")];
    const ending = event(7, "assistant", "\n\nNoon.");
    const done = shown(timeline([...spoken, ending]));
    expect(done).toEqual([
      ["4", "tool", "/time"],
      ["1", "done", "Noon."],
    ]);
    expect(shown(timeline(compacted(spoken, ending)))).toEqual(done);
  });

  it("waits by one key of its own in a turn cut at its last words", () => {
    // The first piece loaded is also the last before the call.
    const live = [
      event(5, "ai_delta", "Checking."),
      event(6, "ai_tool", "/time"),
      event(7, "result", "12:00"),
      event(8, "ai_delta", " Noon."),
    ];
    const key = timeline(live).at(-1)?.key;
    for (const count of [2, 3, 4]) {
      const items = timeline(live.slice(0, count));
      expect(items.at(-1)).toMatchObject({ key, state: "streaming" });
      expect(new Set(items.map((item) => item.key)).size).toBe(3);
    }
  });

  it("leaves no empty message when nothing follows the last call", () => {
    const items = timeline([
      event(1, "ai_started"),
      event(2, "ai_delta", "Scheduled."),
      event(3, "ai_boundary", "10"),
      event(4, "ai_tool", "/schedule now"),
      event(5, "result", "ok"),
      event(6, "assistant", "Scheduled."),
    ]);
    expect(shown(items)).toEqual([
      ["1", "done", "Scheduled."],
      ["4", "tool", "/schedule now"],
    ]);
    expect(activityOf(items)).toBe("idle");
  });

  it("shows a failure after a tool once, below the call", () => {
    const start = [
      event(1, "ai_started"),
      event(2, "ai_delta", "Checking. "),
      event(3, "ai_boundary", "10"),
      event(4, "ai_tool", "/schedule list"),
      event(5, "result", "none"),
    ];
    expect(
      shown(timeline([...start, event(6, "ai_failed", "unavailable")])),
    ).toEqual([
      ["1", "done", "Checking. "],
      ["4", "tool", "/schedule list"],
      ["3", "failed", ""],
    ]);
    // Words after the call keep the failure with them.
    const after = timeline([
      ...start,
      event(6, "ai_delta", "None"),
      event(7, "ai_failed", "unavailable"),
    ]);
    expect(shown(after)).toEqual([
      ["1", "done", "Checking. "],
      ["4", "tool", "/schedule list"],
      ["3", "failed", "None"],
    ]);
    expect(after.filter((item) => item.type === "reply")).toHaveLength(2);
    // A turn cut off by the next one fails the same way.
    const cut = timeline([...start, event(6, "ai_started")]);
    expect(shown(cut).slice(2)).toEqual([
      ["3", "failed", ""],
      ["6", "streaming", ""],
    ]);
  });

  it("keeps words together when a refused call logged nothing after its boundary", () => {
    const items = timeline([
      event(1, "ai_started"),
      event(2, "ai_delta", "One "),
      event(3, "ai_boundary", "4"),
      event(4, "ai_delta", "two"),
      event(5, "assistant", "One two"),
    ]);
    expect(shown(items)).toEqual([["1", "done", "One two"]]);
  });

  it("settles a call that logs no outcome once its turn goes on or ends", () => {
    const start = [
      event(1, "ai_started"),
      event(2, "ai_tool", "/doc read notes"),
    ];
    const tool = (items: readonly Item[]) =>
      items.find((item) => item.type === "tool");
    expect(tool(timeline(start))).toMatchObject({
      settled: false,
      interrupted: null,
    });
    expect(
      tool(timeline([...start, event(3, "ai_delta", "Read it.")])),
    ).toMatchObject({ settled: true, interrupted: null });
    expect(tool(timeline([...start, event(3, "ai_cancelled")]))).toMatchObject({
      settled: true,
      interrupted: "stopped",
    });
    expect(
      tool(timeline([...start, event(3, "ai_failed", "unavailable")])),
    ).toMatchObject({ settled: true, interrupted: "failed" });
    // The next call settles it; that one now runs.
    const next = timeline([...start, event(3, "ai_tool", "/time")]);
    expect(tool(next)).toMatchObject({ settled: true });
    expect(activityOf(next)).toBe("running");
  });

  it("keeps the answering bot on every message of a group turn", () => {
    const items = buildTimeline(
      [
        event(1, "ai_started", "", { botId: 2n }),
        event(2, "ai_delta", "Looking", { botId: 2n }),
        event(3, "ai_boundary", "7", { botId: 2n }),
        event(4, "ai_tool", "/history", { botId: 2n }),
        event(5, "result", "[]", { botId: 2n }),
        event(6, "ai_delta", " Found it", { botId: 2n }),
      ],
      SESSION,
      [
        { id: 1, name: "Scout", label: "Scout" },
        { id: 2, name: "Ada", label: "Ada" },
      ],
    );
    expect(
      items.map((item) =>
        item.type === "reply" ? [item.botId, item.turn] : item.type,
      ),
    ).toEqual([[2n, 1n], "tool", [2n, 1n]]);
  });

  it("lines up a turn cut at the front by its boundaries and stored text", () => {
    const items = timeline([
      event(5, "ai_delta", "two "),
      event(6, "ai_boundary", "8"),
      event(7, "ai_tool", "/time"),
      event(8, "result", "12:00"),
      event(9, "ai_delta", "three"),
      event(10, "assistant", "one two three"),
    ]);
    expect(shown(items)).toEqual([
      ["5", "done", "two "],
      ["7", "tool", "/time"],
      ["6", "done", "three"],
    ]);
  });

  it("settles a clipped archive from the live log, keeping a tool settled", () => {
    const events = [
      event(1, "ai_started"),
      event(2, "ai_tool", "/doc read notes"),
    ];
    const live = timeline([...events, event(3, "assistant", "Read.")]);
    const { items, clipped } = settleArchive(timeline(events), live);
    expect(items.find((item) => item.type === "tool")).toMatchObject({
      settled: true,
    });
    expect(clipped.size).toBe(0);
  });
});

describe("buildTimeline with members answering at once", () => {
  const ADA = 2n;
  const BO = 3n;
  const people = [
    { id: 1, name: "Scout", label: "Scout" },
    { id: 2, name: "Ada", label: "Ada" },
    { id: 3, name: "Bo", label: "Bo" },
  ];
  const group = (events: readonly Event[]) =>
    buildTimeline(events, SESSION, people);
  const by = (botId: bigint) => ({ botId });
  /** The bots of the open turns and their open messages, by key. */
  const open = (items: readonly Item[]) =>
    openReplies(items).map((reply) => [reply.botId, reply.key]);
  const tools = (items: readonly Item[]) =>
    items.flatMap((item) =>
      item.type === "tool"
        ? [[item.key, item.outcome?.kind ?? null, item.settled]]
        : [],
    );

  it("keeps interleaved words apart and the other reply open once one ends", () => {
    const live = [
      event(1, "user", "@Ada @Bo hi", by(ADA)),
      event(2, "ai_started", "1", by(ADA)),
      event(3, "ai_started", "1", by(BO)),
      event(4, "ai_delta", "Hey", by(BO)),
      event(5, "ai_delta", "Hello", by(ADA)),
      event(6, "ai_delta", " there", by(BO)),
      event(7, "ai_delta", " you", by(ADA)),
    ];
    const both = group(live);
    expect(shown(both)).toEqual([
      ["1", "user", "@Ada @Bo hi"],
      ["2", "streaming", "Hello you"],
      ["3", "streaming", "Hey there"],
    ]);
    expect(open(both)).toEqual([
      [ADA, "2"],
      [BO, "3"],
    ]);

    const ended = [...live, event(8, "assistant", "Hello you", by(ADA))];
    const one = group(ended);
    expect(shown(one).slice(1)).toEqual([
      ["2", "done", "Hello you"],
      ["3", "streaming", "Hey there"],
    ]);
    // The reply still streaming stays open, whichever message is last.
    expect(open(one)).toEqual([[BO, "3"]]);
    expect(openReply(one)?.botId).toBe(BO);
    expect(activityOf(one)).toBe("replying");
    // Ada's pieces dropped once her turn completed; Bo's stay.
    const compacted = ended.filter(
      (item) => item.kind !== "ai_delta" || item.botId !== ADA,
    );
    expect(shown(group(compacted))).toEqual(shown(one));

    const done = group([...ended, event(9, "assistant", "Hey there", by(BO))]);
    expect(open(done)).toEqual([]);
    expect(activityOf(done)).toBe("idle");
  });

  it("answers and splits each bot's own tool calls, an error included", () => {
    const start = [
      event(1, "user", "@Ada @Bo time?", by(ADA)),
      event(2, "ai_started", "1", by(ADA)),
      event(3, "ai_started", "1", by(BO)),
      event(4, "ai_delta", "Let me look", by(ADA)),
      event(5, "ai_delta", "Checking", by(BO)),
      event(6, "ai_boundary", "11", by(ADA)),
      event(7, "ai_tool", "/time", by(ADA)),
      event(8, "ai_boundary", "8", by(BO)),
      event(9, "ai_tool", "/nodes list", by(BO)),
      event(10, "error", "unavailable", by(BO)),
    ];
    const running = group(start);
    expect(tools(running)).toEqual([
      ["7", null, false],
      ["9", "error", false],
    ]);
    // Each bot waits below its own call.
    expect(shown(running).slice(1)).toEqual([
      ["2", "done", "Let me look"],
      ["3", "done", "Checking"],
      ["7", "tool", "/time"],
      ["6", "streaming", ""],
      ["9", "tool", "/nodes list"],
      ["8", "streaming", ""],
    ]);
    expect(open(running)).toEqual([
      [ADA, "6"],
      [BO, "8"],
    ]);
    // Ada's call still runs while Bo goes on.
    expect(activityOf(running)).toBe("running");

    const live = [
      ...start,
      event(11, "result", "12:00", by(ADA)),
      event(12, "ai_delta", " failed.", by(BO)),
      event(13, "ai_delta", " It is noon.", by(ADA)),
    ];
    const items = group(live);
    expect(shown(items).slice(1)).toEqual([
      ["2", "done", "Let me look"],
      ["3", "done", "Checking"],
      ["7", "tool", "/time"],
      ["6", "streaming", " It is noon."],
      ["9", "tool", "/nodes list"],
      ["8", "streaming", " failed."],
    ]);
    expect(tools(items)).toEqual([
      ["7", "result", false],
      ["9", "error", false],
    ]);
    expect(open(items)).toEqual([
      [ADA, "6"],
      [BO, "8"],
    ]);

    const ended = group([
      ...live,
      event(14, "ai_failed", "unavailable", by(BO)),
      event(15, "assistant", "Let me look It is noon.", by(ADA)),
    ]);
    expect(shown(ended).slice(1)).toEqual([
      ["2", "done", "Let me look"],
      ["3", "done", "Checking"],
      ["7", "tool", "/time"],
      ["6", "done", " It is noon."],
      ["9", "tool", "/nodes list"],
      ["8", "failed", " failed."],
    ]);
    expect(open(ended)).toEqual([]);
  });

  it("settles only the ending turn's calls, and a stop ends each turn", () => {
    const start = [
      event(1, "ai_started", "", by(ADA)),
      event(2, "ai_started", "", by(BO)),
      event(3, "ai_tool", "/doc read notes", by(ADA)),
      event(4, "ai_fallback", "codex:5", by(BO)),
      event(5, "ai_failed", "unavailable", by(BO)),
    ];
    const items = group(start);
    expect(shown(items)).toEqual([
      ["2", "failed", ""],
      ["3", "tool", "/doc read notes"],
      ["1", "streaming", ""],
    ]);
    expect(tools(items)).toEqual([["3", null, false]]);
    expect(
      items.flatMap((item) =>
        item.type === "reply" ? [[item.botId, item.fallbacks.length]] : [],
      ),
    ).toEqual([
      [BO, 1],
      [ADA, 0],
    ]);
    expect(waiting(items)).toEqual(["1"]);
    expect(activityOf(items)).toBe("running");

    const stopped = group([...start, event(6, "ai_cancelled", "", by(ADA))]);
    expect(stopped.find((item) => item.type === "tool")).toMatchObject({
      settled: true,
      interrupted: "stopped",
    });
    expect(shown(stopped).at(-1)).toEqual(["1", "stopped", ""]);
    expect(activityOf(stopped)).toBe("idle");
  });

  it("keeps a sibling's approval its own and the others running", () => {
    const items = group([
      event(1, "ai_started", "", by(ADA)),
      event(2, "ai_started", "", by(BO)),
      event(3, "approval_requested", "/run ls", {
        botId: BO,
        approvalId: 7n,
      }),
      event(4, "ai_delta", "Sure", by(ADA)),
      event(5, "approval_denied", "expired", { botId: BO, approvalId: 7n }),
      event(6, "ai_failed", "unavailable", by(BO)),
    ]);
    expect(items.find((item) => item.type === "approval")).toMatchObject({
      byBot: true,
      decision: { approve: false, expired: true },
    });
    expect(open(items)).toEqual([[ADA, "1"]]);
    expect(shown(items).find((row) => row[0] === "1")).toEqual([
      "1",
      "streaming",
      "Sure",
    ]);
  });

  it("cuts off turns left open only when a later batch starts", () => {
    const items = group([
      event(1, "ai_started", "", by(ADA)),
      event(2, "ai_started", "", by(BO)),
      event(3, "ai_delta", "a", by(ADA)),
      event(4, "user", "next", by(ADA)),
      event(5, "ai_started", "4", by(ADA)),
    ]);
    expect(shown(items)).toEqual([
      ["1", "failed", "a"],
      ["2", "failed", ""],
      ["4", "user", "next"],
      ["5", "streaming", ""],
    ]);
    expect(open(items)).toEqual([[ADA, "5"]]);
  });

  it("pairs memory steps with their own bot while members answer at once", () => {
    const start = [
      event(1, "user", "@Ada @Bo 내 이름은 다나야", by(ADA)),
      event(2, "ai_started", "1", by(ADA)),
      event(3, "ai_started", "1", by(BO)),
      event(4, "ai_delta", "반가워요.", by(ADA)),
      event(5, "ai_boundary", "5", by(ADA)),
      event(6, "ai_tool", "/memory edit", by(ADA)),
      event(7, "ai_tool", "/nodes list", by(BO)),
      event(8, "error", "unavailable", by(BO)),
    ];
    const going = group([...start, event(9, "ai_delta", " 다나 님.", by(ADA))]);
    expect(shown(going).slice(1)).toEqual([
      ["2", "streaming", "반가워요. 다나 님."],
      ["7", "tool", "/nodes list"],
      ["3", "streaming", ""],
    ]);
    expect(tools(going)).toEqual([["7", "error", false]]);
    expect(activityOf(going)).toBe("replying");

    const failed = group([
      ...start,
      event(9, "error", "forbidden", by(ADA)),
      event(10, "ai_delta", " 저장하지 못했어요.", by(ADA)),
    ]);
    expect(shown(failed).slice(1)).toEqual([
      ["2", "done", "반가워요."],
      ["7", "tool", "/nodes list"],
      ["3", "streaming", ""],
      ["6", "tool", "/memory edit"],
      ["5", "streaming", " 저장하지 못했어요."],
    ]);
    expect(tools(failed)).toEqual([
      ["7", "error", false],
      ["6", "error", false],
    ]);
  });

  it("reads a node action addressed to one member only", () => {
    const command = (text: string) =>
      group([event(1, "user", text, by(ADA))]).find(
        (item) => item.type === "user",
      );
    expect(command("/run ls")).toMatchObject({ command: true });
    expect(command("@Ada /run ls")).toMatchObject({ command: true });
    expect(command("@Ada @Bo /run ls")).toMatchObject({ command: false });
    expect(command("@all /run ls")).toMatchObject({ command: false });
  });

  it("steers only the turn of the bot the message asked", () => {
    const start = [
      event(1, "user", "@Ada @Bo hi", by(ADA)),
      event(2, "ai_started", "1", by(ADA)),
      event(3, "ai_started", "1", by(BO)),
      event(4, "ai_delta", "A1", by(ADA)),
      event(5, "ai_delta", "B1", by(BO)),
    ];
    const rest = [
      event(7, "ai_steered", "6:2", by(BO)),
      event(8, "ai_delta", " A2", by(ADA)),
      event(9, "ai_delta", " B2", by(BO)),
    ];
    const items = group([
      ...start,
      event(6, "user", "@Bo shorter", by(BO)),
      ...rest,
    ]);
    expect(shown(items)).toEqual([
      ["1", "user", "@Ada @Bo hi"],
      ["2", "streaming", "A1 A2"],
      ["3", "done", "B1"],
      ["6", "user", "@Bo shorter"],
      ["7", "streaming", " B2"],
    ]);
    expect(open(items)).toEqual([
      [ADA, "2"],
      [BO, "7"],
    ]);

    // A mark naming a message that asked another bot moves nothing.
    expect(
      shown(
        group([...start, event(6, "user", "@Ada shorter", by(ADA)), ...rest]),
      ),
    ).toEqual([
      ["1", "user", "@Ada @Bo hi"],
      ["2", "streaming", "A1 A2"],
      ["3", "streaming", "B1 B2"],
      ["6", "user", "@Ada shorter"],
    ]);
  });

  it("steers only the lead with a message that names no one", () => {
    const steered = (botId: bigint) =>
      group([
        event(1, "user", "@all a story"),
        event(2, "ai_started", "1"),
        event(3, "ai_started", "1", by(BO)),
        event(4, "ai_delta", "Once", by(botId)),
        event(5, "user", "with a cat"),
        event(6, "ai_steered", "5:4", by(botId)),
        event(7, "ai_delta", " a cat", by(botId)),
      ]);
    expect(shown(steered(1n))).toEqual([
      ["1", "user", "@all a story"],
      ["2", "done", "Once"],
      ["3", "streaming", ""],
      ["5", "user", "with a cat"],
      ["6", "streaming", " a cat"],
    ]);
    expect(shown(steered(BO))).toEqual([
      ["1", "user", "@all a story"],
      ["2", "streaming", ""],
      ["3", "streaming", "Once a cat"],
      ["5", "user", "with a cat"],
    ]);
  });

  it("shows those the lead called below its reply, and not the call, live and replayed", () => {
    const live = [
      event(1, "user", "compare these"),
      event(2, "ai_started", "1"),
      event(3, "ai_delta", "Ada and Bo know."),
      event(4, "ai_boundary", "16"),
      event(5, "ai_tool", "/room call 2 3"),
    ];
    expect(shown(group(live))).toEqual([
      ["1", "user", "compare these"],
      ["2", "streaming", "Ada and Bo know."],
    ]);
    expect(activityOf(group(live))).toBe("replying");

    live.push(event(6, "result", "ok"), event(7, "ai_delta", " One moment."));
    const ending = event(8, "assistant", "Ada and Bo know. One moment.");
    const called = [
      event(9, "ai_started", "1", by(ADA)),
      event(10, "ai_started", "1", by(BO)),
      event(11, "ai_delta", "B1", by(BO)),
      event(12, "ai_delta", "A1", by(ADA)),
    ];
    const items = group([...live, ending, ...called]);
    expect(shown(items)).toEqual([
      ["1", "user", "compare these"],
      ["2", "done", "Ada and Bo know. One moment."],
      ["9", "streaming", "A1"],
      ["10", "streaming", "B1"],
    ]);
    expect(open(items)).toEqual([
      [ADA, "9"],
      [BO, "10"],
    ]);
    expect(shown(group([...compacted(live, ending), ...called]))).toEqual(
      shown(items),
    );
  });

  describe("with a message sent before the turn that takes it in", () => {
    // The first message still waited in line when the second was logged.
    const sent = [
      event(1, "user", "@Bo a story", by(BO)),
      event(2, "user", "@Bo with a cat", by(BO)),
    ];
    const begun = [
      ...sent,
      event(3, "ai_started", "1", by(BO)),
      event(4, "ai_delta", "Once", by(BO)),
    ];

    it("shows it where the turn took it in, live and replayed", () => {
      const live = [
        ...begun,
        event(5, "ai_steered", "2:4", by(BO)),
        event(6, "ai_delta", " a cat", by(BO)),
      ];
      const taken = group(live);
      expect(shown(taken)).toEqual([
        ["1", "user", "@Bo a story"],
        ["3", "done", "Once"],
        ["2", "user", "@Bo with a cat"],
        ["5", "streaming", " a cat"],
      ]);
      expect(open(taken)).toEqual([[BO, "5"]]);

      for (const [ending, state, whole] of [
        [event(7, "assistant", "Once a cat", by(BO)), "done", true],
        [event(7, "ai_cancelled", "", by(BO)), "stopped", false],
        [event(7, "ai_failed", "limited", by(BO)), "failed", false],
      ] as const) {
        const ended = group([...live, ending]);
        expect(shown(ended)).toEqual([
          ["1", "user", "@Bo a story"],
          ["3", "done", "Once"],
          ["2", "user", "@Bo with a cat"],
          ["5", state, " a cat"],
        ]);
        expect(activityOf(ended)).toBe("idle");
        if (whole) {
          expect(shown(group(compacted(live, ending)))).toEqual(shown(ended));
        }
      }
    });

    it("keeps it above a reply that had said nothing yet", () => {
      const items = group([
        ...sent,
        event(3, "ai_started", "1", by(BO)),
        event(4, "ai_steered", "2:0", by(BO)),
        event(5, "ai_delta", "Once a cat", by(BO)),
      ]);
      expect(shown(items)).toEqual([
        ["1", "user", "@Bo a story"],
        ["2", "user", "@Bo with a cat"],
        ["3", "streaming", "Once a cat"],
      ]);
    });

    it("shows it below the steps before it was taken in", () => {
      const items = group([
        ...begun,
        event(5, "ai_boundary", "4", by(BO)),
        event(6, "ai_tool", "/time", by(BO)),
        event(7, "result", "12:00", by(BO)),
        event(8, "ai_steered", "2:4", by(BO)),
        event(9, "ai_delta", " a cat", by(BO)),
      ]);
      expect(shown(items)).toEqual([
        ["1", "user", "@Bo a story"],
        ["3", "done", "Once"],
        ["6", "tool", "/time"],
        ["2", "user", "@Bo with a cat"],
        ["8", "streaming", " a cat"],
      ]);
    });

    it("keeps messages waiting behind it below it", () => {
      const steered = [
        ...sent,
        event(3, "user", "@Bo and a dog", by(BO)),
        event(4, "ai_started", "1", by(BO)),
        event(5, "ai_delta", "Once", by(BO)),
        event(6, "ai_steered", "2:4", by(BO)),
        event(7, "ai_delta", " a cat", by(BO)),
      ];
      const items = group(steered);
      expect(shown(items)).toEqual([
        ["1", "user", "@Bo a story"],
        ["4", "done", "Once"],
        ["2", "user", "@Bo with a cat"],
        ["6", "streaming", " a cat"],
        ["3", "user", "@Bo and a dog"],
      ]);

      const next = group([
        ...steered,
        event(8, "assistant", "Once a cat", by(BO)),
        event(9, "ai_started", "3", by(BO)),
      ]);
      expect(shown(next).slice(3)).toEqual([
        ["6", "done", " a cat"],
        ["3", "user", "@Bo and a dog"],
        ["9", "streaming", ""],
      ]);
    });

    it("keeps it in place when its own turn answers it", () => {
      const ending = event(5, "assistant", "Once.", by(BO));
      const answer = [
        event(6, "ai_started", "2", by(BO)),
        event(7, "ai_delta", "A cat.", by(BO)),
      ];
      const items = group([...begun, ending, ...answer]);
      expect(shown(items)).toEqual([
        ["1", "user", "@Bo a story"],
        ["2", "user", "@Bo with a cat"],
        ["3", "done", "Once."],
        ["6", "streaming", "A cat."],
      ]);
      expect(open(items)).toEqual([[BO, "6"]]);
      expect(shown(group([...compacted(begun, ending), ...answer]))).toEqual(
        shown(items),
      );
    });
  });
});

describe("buildTimeline with steered messages", () => {
  it("shows the words after a steered message below it, in the same turn", () => {
    const sent = [
      event(1, "user", "write a poem"),
      event(2, "ai_started", "1"),
      event(3, "ai_delta", "Roses "),
      event(4, "user", "make it short"),
    ];
    // Shown at once, below the words so far.
    expect(shown(timeline(sent))).toEqual([
      ["1", "user", "write a poem"],
      ["2", "streaming", "Roses "],
      ["4", "user", "make it short"],
    ]);

    // The guard still holds "are" back: the offset counts it.
    const steered = [...sent, event(5, "ai_steered", "4:9")];
    const taken = timeline(steered);
    expect(shown(taken)).toEqual([
      ["1", "user", "write a poem"],
      ["2", "done", "Roses "],
      ["4", "user", "make it short"],
      ["5", "streaming", ""],
    ]);
    expect(openReplies(taken).map((reply) => [reply.key, reply.turn])).toEqual([
      ["5", 2n],
    ]);
    expect(activityOf(taken)).toBe("replying");

    const live = [
      ...steered,
      event(6, "ai_delta", "are"),
      event(7, "ai_delta", " Short."),
    ];
    expect(shown(timeline(live))).toEqual([
      ["1", "user", "write a poem"],
      ["2", "done", "Roses are"],
      ["4", "user", "make it short"],
      ["5", "streaming", " Short."],
    ]);

    const ending = event(8, "assistant", "Roses are Short.");
    const done = timeline([...live, ending]);
    expect(shown(done)).toEqual([
      ["1", "user", "write a poem"],
      ["2", "done", "Roses are"],
      ["4", "user", "make it short"],
      ["5", "done", " Short."],
    ]);
    expect(new Set(done.map((item) => item.key)).size).toBe(done.length);
    expect(shown(timeline(compacted(live, ending)))).toEqual(shown(done));
  });

  it("keeps a running tool call and its outcome across a steered message", () => {
    const live = [
      event(1, "user", "time?"),
      event(2, "ai_started", "1"),
      event(3, "ai_delta", "Checking"),
      event(4, "ai_boundary", "8"),
      event(5, "ai_tool", "/time"),
      event(6, "user", "and the date"),
      event(7, "ai_steered", "6:8"),
    ];
    const running = timeline(live);
    expect(shown(running)).toEqual([
      ["1", "user", "time?"],
      ["2", "done", "Checking"],
      ["5", "tool", "/time"],
      ["6", "user", "and the date"],
      ["7", "streaming", ""],
    ]);
    expect(running.find((item) => item.type === "tool")).toMatchObject({
      outcome: null,
      settled: false,
    });
    expect(activityOf(running)).toBe("running");

    const answered = [
      ...live,
      event(8, "result", "12:00"),
      event(9, "ai_delta", "Noon, Dec 20."),
    ];
    const items = timeline(answered);
    expect(shown(items)).toEqual([
      ["1", "user", "time?"],
      ["2", "done", "Checking"],
      ["5", "tool", "/time"],
      ["6", "user", "and the date"],
      ["7", "streaming", "Noon, Dec 20."],
    ]);
    expect(items.find((item) => item.type === "tool")).toMatchObject({
      outcome: { kind: "result", text: "12:00" },
    });

    const ending = event(10, "assistant", "CheckingNoon, Dec 20.");
    const done = shown(timeline([...answered, ending]));
    expect(done.at(-1)).toEqual(["7", "done", "Noon, Dec 20."]);
    expect(shown(timeline(compacted(answered, ending)))).toEqual(done);
  });

  it("moves a steered reply with nothing said yet below a tool call that follows", () => {
    const live = [
      event(1, "user", "hi"),
      event(2, "ai_started", "1"),
      event(3, "ai_delta", "Sure."),
      event(4, "user", "use the clock"),
      event(5, "ai_steered", "4:5"),
      event(6, "ai_boundary", "5"),
      event(7, "ai_tool", "/time"),
    ];
    const running = timeline(live);
    expect(shown(running)).toEqual([
      ["1", "user", "hi"],
      ["2", "done", "Sure."],
      ["4", "user", "use the clock"],
      ["7", "tool", "/time"],
      ["5", "streaming", ""],
    ]);

    const items = timeline([
      ...live,
      event(8, "result", "12:00"),
      event(9, "ai_delta", "Noon."),
      event(10, "assistant", "Sure.Noon."),
    ]);
    expect(shown(items)).toEqual([
      ["1", "user", "hi"],
      ["2", "done", "Sure."],
      ["4", "user", "use the clock"],
      ["7", "tool", "/time"],
      ["5", "done", "Noon."],
    ]);
  });

  it("leaves the other messages where they were sent", () => {
    const items = timeline([
      event(1, "user", "a story"),
      event(2, "ai_started", "1"),
      event(3, "ai_delta", "Once"),
      event(4, "user", "me too", { actorId: 9n }),
      event(5, "user", "with a cat"),
      event(6, "user", "then a dog"),
      event(7, "ai_steered", "5:4"),
      event(8, "ai_delta", " a cat"),
    ]);
    expect(shown(items)).toEqual([
      ["1", "user", "a story"],
      ["2", "done", "Once"],
      ["4", "user", "me too"],
      ["5", "user", "with a cat"],
      ["7", "streaming", " a cat"],
      ["6", "user", "then a dog"],
    ]);
  });

  it("moves a reply with nothing said yet below the steered message", () => {
    const items = timeline([
      event(1, "user", "hi"),
      event(2, "ai_started", "1"),
      event(3, "user", "in Korean"),
      event(4, "ai_steered", "3:0"),
      event(5, "ai_delta", "안녕"),
    ]);
    expect(shown(items)).toEqual([
      ["1", "user", "hi"],
      ["3", "user", "in Korean"],
      ["2", "streaming", "안녕"],
    ]);
  });

  it("ends the turn below the steered message", () => {
    const steered = [
      event(1, "user", "hi"),
      event(2, "ai_started", "1"),
      event(3, "ai_delta", "Hel"),
      event(4, "user", "stop rambling"),
      event(5, "ai_steered", "4:3"),
    ];
    expect(shown(timeline([...steered, event(6, "ai_cancelled", "")]))).toEqual(
      [
        ["1", "user", "hi"],
        ["2", "done", "Hel"],
        ["4", "user", "stop rambling"],
        ["5", "stopped", ""],
      ],
    );
    // Nothing more said: the words before stay the whole reply.
    expect(shown(timeline([...steered, event(6, "assistant", "Hel")]))).toEqual(
      [
        ["1", "user", "hi"],
        ["2", "done", "Hel"],
        ["4", "user", "stop rambling"],
      ],
    );
  });

  it("keeps the words together until the steered message is loaded", () => {
    const rest = [
      event(12, "ai_steered", "11:2"),
      event(13, "ai_delta", " there"),
    ];
    // The turn and the message lie before the loaded part of the log.
    expect(shown(timeline([event(10, "ai_delta", "Hi"), ...rest]))).toEqual([
      ["10", "streaming", "Hi there"],
    ]);
    const items = timeline([
      event(10, "ai_delta", "Hi"),
      event(11, "user", "and then?"),
      ...rest,
    ]);
    expect(shown(items)).toEqual([
      ["10", "done", "Hi"],
      ["11", "user", "and then?"],
      ["12", "streaming", " there"],
    ]);
    // A malformed mark shows nothing and moves nothing.
    expect(
      shown(
        timeline([
          event(10, "ai_delta", "Hi"),
          event(11, "user", "and then?"),
          event(12, "ai_steered", "11:x"),
          event(13, "ai_delta", " there"),
        ]),
      ),
    ).toEqual([
      ["10", "streaming", "Hi there"],
      ["11", "user", "and then?"],
    ]);
  });
});

describe("buildTimeline with memory steps", () => {
  it("keeps a reply one message across memory steps, live and replayed", () => {
    const start = [
      event(1, "user", "넌 지금부터 다날이야"),
      event(2, "ai_started"),
      event(3, "ai_tool", "/doc context"),
      event(4, "ai_delta", "좋아요."),
      event(5, "ai_boundary", "4"),
      event(6, "ai_tool", "/memory edit"),
    ];
    const running = timeline(start);
    expect(shown(running)).toEqual([
      ["1", "user", "넌 지금부터 다날이야"],
      ["2", "streaming", "좋아요."],
    ]);
    // Still a plain reply in progress: Stop stays, nothing waits on a call.
    expect(running.at(-1)).toMatchObject({ beforeStep: false });
    expect(openReply(running)?.key).toBe("2");
    expect(activityOf(running)).toBe("replying");
    expect(waiting(running)).toEqual([]);

    const live = [...start, event(7, "ai_delta", "이제 다날이에요.")];
    // The words on both sides of the call join exactly as they were stored.
    expect(shown(timeline(live)).at(-1)).toEqual([
      "2",
      "streaming",
      "좋아요.이제 다날이에요.",
    ]);
    const ending = event(8, "assistant", "좋아요.이제 다날이에요.");
    const done = shown(timeline([...live, ending]));
    expect(done).toEqual([
      ["1", "user", "넌 지금부터 다날이야"],
      ["2", "done", "좋아요.이제 다날이에요."],
    ]);
    const compacted = live.filter((item) => item.kind !== "ai_delta");
    expect(shown(timeline([...compacted, ending]))).toEqual(done);

    // Words with a space between them keep it, and only it.
    expect(
      shown(
        timeline([
          event(1, "ai_started"),
          event(2, "ai_boundary", "7"),
          event(3, "ai_tool", "/memory read"),
          event(4, "ai_tool", "/memory link"),
          event(5, "assistant", "Got it Dana."),
        ]),
      ),
    ).toEqual([["1", "done", "Got it Dana."]]);
  });

  it("shows a memory step that failed like any call, each outcome on its own call", () => {
    const items = timeline([
      event(1, "ai_started"),
      event(2, "ai_tool", "/time"),
      event(3, "result", "12:00"),
      event(4, "ai_delta", "Saving."),
      event(5, "ai_boundary", "7"),
      event(6, "ai_tool", "/memory edit"),
      event(7, "error", "unavailable"),
      event(8, "ai_delta", " It did not save."),
      event(9, "ai_boundary", "24"),
      event(10, "ai_tool", "/memory read"),
      event(11, "ai_tool", "/schedule list"),
      event(12, "error", "limited"),
      event(13, "assistant", "Saving. It did not save."),
    ]);
    expect(shown(items)).toEqual([
      ["2", "tool", "/time"],
      ["1", "done", "Saving."],
      ["6", "tool", "/memory edit"],
      ["5", "done", " It did not save."],
      ["11", "tool", "/schedule list"],
    ]);
    expect(
      items.flatMap((item) =>
        item.type === "tool" ? [[item.key, item.outcome?.text ?? null]] : [],
      ),
    ).toEqual([
      ["2", "12:00"],
      ["6", "unavailable"],
      ["11", "limited"],
    ]);
  });

  it("shows a call of other members only when it was refused or cut short", () => {
    const start = [
      event(1, "ai_started"),
      event(2, "ai_delta", "One."),
      event(3, "ai_boundary", "4"),
    ];
    const refused = timeline([
      ...start,
      event(4, "ai_tool", "/room call"),
      event(5, "error", "forbidden"),
      event(6, "assistant", "One. Two."),
    ]);
    expect(shown(refused)).toEqual([
      ["1", "done", "One."],
      ["4", "tool", "/room call"],
      ["3", "done", " Two."],
    ]);
    const stopped = timeline([
      ...start,
      event(4, "ai_tool", "/room call 2"),
      event(5, "ai_cancelled"),
    ]);
    expect(stopped[1]).toMatchObject({
      action: "/room call 2",
      interrupted: "stopped",
    });
  });

  it("shows a memory step its reply ended before it answered", () => {
    const start = [
      event(1, "ai_started"),
      event(2, "ai_delta", "One."),
      event(3, "ai_boundary", "4"),
      event(4, "ai_tool", "/memory read"),
    ];
    const stopped = timeline([...start, event(5, "ai_cancelled")]);
    expect(shown(stopped)).toEqual([
      ["1", "done", "One."],
      ["4", "tool", "/memory read"],
      ["3", "stopped", ""],
    ]);
    expect(stopped[1]).toMatchObject({ interrupted: "stopped" });
    expect(
      timeline([...start, event(5, "ai_failed", "unavailable")])[1],
    ).toMatchObject({ type: "tool", interrupted: "failed" });
    // A new turn starting means the one before was cut off.
    expect(timeline([...start, event(5, "ai_started")])[1]).toMatchObject({
      type: "tool",
      interrupted: "failed",
    });
  });

  it("keeps ordinary document actions and approvals in sight", () => {
    const items = timeline([
      event(1, "ai_started"),
      event(2, "ai_tool", "/doc edit"),
      event(3, "ai_tool", "/doc search"),
      event(4, "ai_tool", "/doc context"),
      event(5, "approval_requested", '/doc {"op":"edit","id":7}', {
        approvalId: 9n,
      }),
      event(6, "approval_approved", "", { approvalId: 9n }),
      event(7, "result", "document 7 version 2", { approvalId: 9n }),
      event(8, "assistant", "Done."),
    ]);
    expect(shown(items)).toEqual([
      ["2", "tool", "/doc edit"],
      ["3", "tool", "/doc search"],
      ["5", "approval", '/doc {"op":"edit","id":7}'],
      ["1", "done", "Done."],
    ]);
    expect(items[2]).toMatchObject({
      outcome: { kind: "result", text: "document 7 version 2" },
    });
  });

  it("never takes a silent step's outcome for that of an old command", () => {
    const secret = "private\n[exit status 0]";
    /** The command and the file read after it, with the result logged last. */
    const steps = (
      silent: string,
      kind: string,
      text: string,
      last: string,
    ) => {
      const items = timeline([
        event(1, "ai_started"),
        event(2, "ai_tool", silent),
        event(3, "ai_tool", "/run cat key"),
        event(4, kind, text),
        event(5, "ai_tool", "/read notes.txt"),
        event(6, "result", last),
        event(7, "assistant", "Done."),
      ]);
      expect(items.some((item) => item.type === "outcome")).toBe(false);
      return ["3", "5"].map((key) => items.find((item) => item.key === key));
    };
    // The silent step answers first, then the command, below a later step.
    const withheld = { type: "tool", outcome: null, unclear: true };
    for (const [silent, kind, text] of [
      ["/memory read", "result", "ok"],
      ["/memory read", "error", "conflict"],
      ["/doc read", "error", "conflict"],
    ] as const) {
      expect(steps(silent, kind, text, secret)).toMatchObject([
        withheld,
        withheld,
      ]);
    }

    // Recalling documents logs no result: this one is the command's own, and
    // the file read after it keeps its answer.
    expect(steps("/doc context", "result", secret, "milk")).toMatchObject([
      { outcome: { text: secret }, unclear: false },
      { outcome: { text: "milk" }, unclear: false },
    ]);
  });

  it("shows nothing for the screen a tool call acted on", () => {
    const before = [
      event(1, "ai_started"),
      event(2, "ai_delta", "Looking."),
      event(3, "ai_tool", "/computer 4 screenshot"),
    ];
    const marked = [...before, event(4, "ai_screen", "1:4")];
    expect(timeline(marked)).toEqual(timeline(before));
  });

  it("shows a memory step outside any loaded turn only when it failed", () => {
    expect(
      shown(
        timeline([
          event(5, "ai_tool", "/memory edit"),
          event(6, "ai_delta", "Hi"),
        ]),
      ),
    ).toEqual([["6", "streaming", "Hi"]]);
    expect(
      shown(
        timeline([
          event(5, "ai_tool", "/memory edit"),
          event(6, "error", "forbidden"),
        ]),
      ),
    ).toEqual([["5", "tool", "/memory edit"]]);
  });
});
