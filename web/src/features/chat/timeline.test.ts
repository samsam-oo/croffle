import { create } from "@bufbuild/protobuf";
import { describe, expect, it } from "vitest";

import {
  EventSchema,
  type Event,
} from "../../generated/croffle/v1/envelope_pb";
import { compactTurn } from "../connection";
import { settleArchive } from "./archive";
import { participantsOf } from "./mention";
import {
  activityOf,
  buildTimeline,
  openReplies,
  openReply,
  Timeline,
  type Item,
} from "./timeline";

const SESSION = 10n;

function event(
  cursor: number,
  kind: string,
  text = "",
  fields: {
    botId?: bigint;
    approvalId?: bigint;
    actorId?: bigint;
    /** The step an outcome names; 0 for none, as in older logs. */
    callId?: number;
    /** When it was logged; 0 when not known. */
    at?: number;
  } = {},
): Event {
  return create(EventSchema, {
    cursor: BigInt(cursor),
    kind,
    botId: fields.botId ?? 1n,
    sessionId: SESSION,
    actorId: fields.actorId ?? 3n,
    approvalId: fields.approvalId ?? 0n,
    callId: BigInt(fields.callId ?? 0),
    createdAtMs: BigInt(fields.at ?? 0),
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

/** The timeline of `events`, the same read one by one as all at once. */
const timeline = (events: readonly Event[]) => {
  const items = buildTimeline(events, SESSION);
  const grown = new Timeline();
  for (let end = 1; end < events.length; end += 1) {
    grown.of(events.slice(0, end), SESSION);
  }
  expect(grown.of(events, SESSION)).toStrictEqual(items);
  return items;
};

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
  it("marks applied compaction without replacing any older messages", () => {
    const items = timeline([
      event(1, "user", "Keep this question"),
      event(2, "ai_started"),
      event(3, "assistant", "Keep this answer"),
      event(4, "context_compacted", "", { at: 1234 }),
      event(5, "user", "Continue"),
    ]);
    expect(shown(items)).toEqual([
      ["1", "user", "Keep this question"],
      ["2", "done", "Keep this answer"],
      ["4", "context_compacted"],
      ["5", "user", "Continue"],
    ]);
    expect(items[2]).toEqual({
      type: "context_compacted",
      key: "4",
      createdAtMs: 1234,
    });
  });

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

  it("keeps the steps but no words of a turn that ends in silence", () => {
    const turn = [
      event(1, "ai_started"),
      event(2, "ai_delta", "Let me look."),
      event(3, "ai_boundary", "12"),
      event(4, "ai_tool", "/schedule list"),
      event(5, "result", "none"),
      event(6, "assistant"),
    ];
    // Whole, and with a log that begins inside it.
    for (const events of [turn, turn.slice(1), turn.slice(2)]) {
      const items = timeline(events);
      expect(shown(items)).toEqual([["4", "tool", "/schedule list"]]);
      expect(activityOf(items)).toBe("idle");
    }
    expect(timeline([event(1, "ai_started"), event(2, "assistant")])).toEqual(
      [],
    );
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
    const start = [event(1, "ai_started"), event(2, "ai_tool", "/doc read")];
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

  it("takes the time of a clipped archive's tool from the live log", () => {
    const events = [
      event(1, "ai_started"),
      event(2, "ai_tool", "/nodes list", { at: 1000 }),
    ];
    const live = timeline([...events, event(3, "result", "ok", { at: 1250 })]);
    const { items } = settleArchive(timeline(events), live);
    expect(items.find((item) => item.type === "tool")).toMatchObject({
      outcome: { text: "ok" },
      elapsedMs: 250,
    });
  });
});

describe("buildTimeline with background commands", () => {
  const state = (state: string, id = 7) =>
    JSON.stringify({ id, state, name: "Links", started: 1000, ended: 39_000 });
  const done = (end = "succeeded", id = 7) =>
    `Background command ${String(id)} ${end}`;

  it("puts an end below the reply being written, which stays whole", () => {
    const events = [
      event(1, "ai_started"),
      event(2, "ai_delta", "Let me "),
      event(3, "ai_tool", "/job start"),
      event(4, "job_state", state("running")),
      event(5, "job_state", state("stopping")),
      event(6, "job_state", state("stopped"), { botId: 2n }),
      event(7, "ai_delta", "see."),
    ];
    expect(shown(timeline(events))).toEqual([
      ["1", "done", "Let me "],
      ["3", "tool", "/job start"],
      ["2", "streaming", "see."],
      ["6", "job"],
    ]);
    const ended = [...events, event(8, "assistant", "Let me see.")];
    expect(shown(timeline(ended))).toEqual([
      ["1", "done", "Let me "],
      ["3", "tool", "/job start"],
      ["2", "done", "see."],
      ["6", "job"],
    ]);
  });

  it("shows an end once, where it was, and as the cause of its reply", () => {
    const events = [
      event(1, "ai_started"),
      event(2, "job_state", state("succeeded")),
      event(3, "assistant", "Hi"),
      event(4, "job_done", done()),
      // Of another bot, between the cause and its turn.
      event(5, "job_state", state("lost", 8), { botId: 2n }),
      event(6, "ai_started", "4"),
      event(7, "ai_failed", "unavailable"),
    ];
    expect(timeline(events)).toMatchObject([
      { type: "reply", key: "1", text: "Hi" },
      {
        type: "job",
        key: "2",
        job: 7,
        name: "Links",
        tookMs: 38_000,
        woke: true,
        replyFailed: true,
      },
      { type: "job", job: 8, state: "lost", woke: false, replyFailed: false },
      { type: "reply", key: "6", state: "failed" },
    ]);
  });

  it("keeps the failed reply of another cause when a command ends between", () => {
    expect(
      timeline([
        event(1, "scheduled", "Report"),
        event(2, "job_state", state("failed")),
        event(3, "ai_started", "1"),
        event(4, "ai_failed", "unavailable"),
      ]),
    ).toMatchObject([
      { type: "automation", replyFailed: true },
      { type: "job", woke: false, replyFailed: false },
      { type: "reply" },
    ]);
  });

  it.each([
    ["succeeded", "succeeded"],
    ["failed", "failed"],
    ["was stopped", "stopped"],
    ["was lost", "lost"],
  ])("reads an older log that only says it %s", (text, end) => {
    expect(
      timeline([event(1, "job_done", done(text)), event(2, "ai_started", "1")]),
    ).toMatchObject([
      { type: "job", job: 7, state: end, name: null, tookMs: null, woke: true },
      { type: "reply" },
    ]);
  });

  it("is still busy with a command of the user when another one ends", () => {
    const events = [
      event(1, "user", "/run make"),
      event(2, "job_state", state("succeeded")),
    ];
    expect(activityOf(timeline(events))).toBe("running");
  });
});

describe("buildTimeline with notices between chats", () => {
  const FROM = 'Notice from bot Ada (#3), chat "Site" (#12):\n\nBuild is green';
  const TO = 'Notice to bot Ada (#3), chat "Site" (#12):\n\nMoved to 11:00';

  it("leaves a reply being written whole, above the notice that came in", () => {
    const events = [
      event(1, "user", "Hi"),
      event(2, "ai_started", "1"),
      event(3, "ai_delta", "One "),
      event(4, "notice", FROM),
      event(5, "ai_delta", "two"),
    ];
    const open = timeline(events);
    expect(shown(open)).toEqual([
      ["1", "user", "Hi"],
      ["2", "streaming", "One two"],
      ["4", "notice"],
    ]);
    expect(activityOf(open)).toBe("replying");
    const ending = event(6, "assistant", "One two");
    const whole = [
      ["1", "user", "Hi"],
      ["2", "done", "One two"],
      ["4", "notice"],
    ];
    expect(shown(timeline([...events, ending]))).toEqual(whole);
    expect(shown(timeline(compacted(events, ending)))).toEqual(whole);
  });

  it("goes on waiting for what ran when one came in", () => {
    const step = [event(1, "ai_started"), event(2, "ai_tool", "/run@2 make")];
    expect(activityOf(timeline([...step, event(3, "notice", FROM)]))).toBe(
      "running",
    );
    expect(
      shown(
        timeline([
          ...step,
          event(3, "notice", FROM),
          event(4, "result", "ok"),
          event(5, "ai_delta", "Built."),
        ]),
      ),
    ).toEqual([
      ["2", "tool", "/run@2 make"],
      ["1", "streaming", "Built."],
      ["3", "notice"],
    ]);
    const command = [event(1, "user", "/run make"), event(2, "notice", FROM)];
    expect(activityOf(timeline(command))).toBe("running");
  });

  it("puts one its turn sent between the words before and after", () => {
    const events = [
      event(1, "ai_started"),
      event(2, "ai_delta", "Moved. "),
      event(3, "ai_boundary", "7"),
      event(4, "notice_sent", TO),
      event(5, "ai_delta", "Bye"),
    ];
    const ending = event(6, "assistant", "Moved. Bye");
    for (const log of [[...events, ending], compacted(events, ending)]) {
      const items = timeline(log);
      expect(shown(items)).toEqual([
        ["1", "done", "Moved. "],
        ["4", "notice"],
        ["3", "done", "Bye"],
      ]);
      expect(items[1]).toMatchObject({
        direction: "out",
        chatId: 12,
        text: "Moved to 11:00",
        woke: false,
      });
    }
  });

  it("links a wake notice to its reply, and only that one", () => {
    const items = timeline([
      event(1, "notice", FROM),
      event(2, "notice", FROM),
      event(3, "ai_started", "2"),
      event(4, "ai_failed", "limited"),
    ]);
    expect(items).toMatchObject([
      { type: "notice", direction: "in", woke: false, replyFailed: false },
      { type: "notice", woke: true, replyFailed: true },
      { type: "reply", state: "failed" },
    ]);
  });

  it("shows one it cannot read as a plain note", () => {
    expect(timeline([event(1, "notice", "<b>odd</b>")])).toMatchObject([
      { type: "note", kind: "notice", text: "<b>odd</b>" },
    ]);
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

  it("puts a notice in the turn of the member that sent it, whole beside another's", () => {
    const TO = 'Notice to bot Eve (#9), chat "Site" (#12):\n\nMoved to 11:00';
    const events = [
      event(1, "user", "@Ada @Bo hi", by(ADA)),
      event(2, "ai_started", "1", by(ADA)),
      event(3, "ai_started", "1", by(BO)),
      event(4, "ai_delta", "Hey", by(BO)),
      event(5, "ai_delta", "Moved. ", by(ADA)),
      event(6, "ai_boundary", "7", by(ADA)),
      event(7, "notice_sent", TO, by(ADA)),
      event(8, "ai_delta", " there", by(BO)),
      event(9, "ai_delta", "Bye", by(ADA)),
    ];
    const ada = event(10, "assistant", "Moved. Bye", by(ADA));
    const bo = event(11, "assistant", "Hey there", by(BO));
    const whole = [
      ["1", "user", "@Ada @Bo hi"],
      ["2", "done", "Moved. "],
      ["3", "done", "Hey there"],
      ["7", "notice"],
      ["6", "done", "Bye"],
    ];
    for (const log of [
      [...events, ada, bo],
      compacted(compacted(events, ada), bo),
    ]) {
      const items = group(log);
      expect(shown(items)).toEqual(whole);
      expect(items[3]).toMatchObject({ by: ADA, botId: 9, direction: "out" });
      expect(items[4]).toMatchObject({ botId: ADA });
    }
    // Neither turn ended yet: both still reply, each with its own words.
    expect(open(group(events))).toEqual([
      [BO, "3"],
      [ADA, "6"],
    ]);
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
    // Bo's error leaves Ada's memory step running.
    expect(tools(group(start))).toEqual([
      ["6", null, false],
      ["7", "error", false],
    ]);
    expect(activityOf(group(start))).toBe("running");

    const going = group([...start, event(9, "ai_delta", " 다나 님.", by(ADA))]);
    expect(shown(going).slice(1)).toEqual([
      ["2", "done", "반가워요."],
      ["6", "tool", "/memory edit"],
      ["5", "streaming", " 다나 님."],
      ["7", "tool", "/nodes list"],
      ["3", "streaming", ""],
    ]);
    expect(tools(going)).toEqual([
      ["6", null, true],
      ["7", "error", false],
    ]);
    expect(activityOf(going)).toBe("replying");

    const failed = group([
      ...start,
      event(9, "error", "forbidden", by(ADA)),
      event(10, "ai_delta", " 저장하지 못했어요.", by(ADA)),
    ]);
    expect(shown(failed).slice(1)).toEqual([
      ["2", "done", "반가워요."],
      ["6", "tool", "/memory edit"],
      ["5", "streaming", " 저장하지 못했어요."],
      ["7", "tool", "/nodes list"],
      ["3", "streaming", ""],
    ]);
    expect(tools(failed)).toEqual([
      ["6", "error", false],
      ["7", "error", false],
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

describe("buildTimeline with a guest in a one-to-one chat", () => {
  const participants = participantsOf(
    1,
    [],
    [
      { id: 1, name: "Scout" },
      { id: 2, name: "Ada" },
    ],
  );
  const read = (events: readonly Event[]) =>
    buildTimeline(events, SESSION, participants);

  it("reads a command to a guest, and none where the own bot was asked", () => {
    const toGuest = read([event(1, "user", "@Ada /run ls", { botId: 2n })]);
    expect(toGuest).toMatchObject([{ type: "user", command: true, botId: 2n }]);
    expect(activityOf(toGuest)).toBe("running");
    expect(read([event(1, "user", "@Ada /run ls")])).toMatchObject([
      { type: "user", command: false },
    ]);
    expect(read([event(1, "user", "@Nobody /run ls")])).toMatchObject([
      { type: "user", command: false },
    ]);
  });

  it("keeps the turns of the own bot and the guest apart", () => {
    const items = read([
      event(1, "user", "@Ada @Scout compare"),
      event(2, "ai_started", "1"),
      event(3, "ai_started", "1", { botId: 2n }),
      event(4, "ai_delta", "Mine", { botId: 2n }),
      event(5, "assistant", "Own"),
    ]);
    expect(shown(items)).toEqual([
      ["1", "user", "@Ada @Scout compare"],
      ["2", "done", "Own"],
      ["3", "streaming", "Mine"],
    ]);
    expect(openReplies(items).map(({ botId }) => botId)).toEqual([2n]);
  });
});

describe("buildTimeline with questions to the user", () => {
  const id = "a".repeat(32);
  const resolved = (cursor: number) =>
    event(
      cursor,
      "ask_resolved",
      JSON.stringify({
        request_id: id,
        status: "answered",
        title: "Where to?",
        summary: "Place: Busan",
      }),
      { actorId: 7n },
    );
  const start = [
    event(1, "user", "Plan a trip"),
    event(2, "ai_started"),
    event(3, "ai_delta", "Let me ask. "),
    event(4, "ai_boundary", "12"),
    event(5, "ask_requested", id),
  ];

  it("shows no item while open, then the answer where the bot asked, live and compacted alike", () => {
    expect(shown(timeline(start))).toEqual([
      ["1", "user", "Plan a trip"],
      ["2", "done", "Let me ask. "],
      ["4", "streaming", ""],
    ]);
    const live = [
      ...start,
      event(6, "ai_delta", "Meanwhile, "),
      resolved(7),
      event(8, "ai_delta", "Busan it is."),
    ];
    const items = timeline(live);
    expect(shown(items)).toEqual([
      ["1", "user", "Plan a trip"],
      ["2", "done", "Let me ask. "],
      ["5", "ask"],
      ["4", "streaming", "Meanwhile, Busan it is."],
    ]);
    expect(items[2]).toMatchObject({
      botId: 1n,
      actorId: 7n,
      resolved: { status: "answered", summary: "Place: Busan" },
    });
    const ending = event(9, "assistant", "Let me ask. Meanwhile, Busan it is.");
    expect(shown(timeline(compacted(live, ending)))).toEqual(
      shown(timeline([...live, ending])),
    );
  });

  it("keeps a step that runs alongside waiting for its outcome", () => {
    const items = timeline([
      event(1, "ai_started"),
      event(2, "ai_tool", "/read@2 notes.txt"),
      event(3, "ask_requested", id),
      resolved(4),
    ]);
    expect(items.find(({ type }) => type === "tool")).toMatchObject({
      outcome: null,
      settled: false,
    });
  });

  it("shows an end whose question was not loaded, and skips one it cannot read", () => {
    expect(
      shown(timeline([event(6, "ask_resolved", "{"), resolved(7)])),
    ).toEqual([["7", "ask"]]);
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

describe("buildTimeline with tool details", () => {
  /** The action and detail of the one step logged as `text`. */
  const step = (text: string) => {
    const [item] = timeline([event(1, "ai_tool", text)]);
    if (item?.type !== "tool") {
      throw new Error("no tool call");
    }
    return [item.action, item.detail];
  };

  it("splits what the engine adds from the action it is about", () => {
    const longest = "가".repeat(21) + "a";
    for (const [action, detail] of [
      ["/mcp tools", { service: "Gmail", page: 2 }],
      ["/mcp tools", { service: "Gmail", continued: true }],
      ["/mcp tools", { page: 1 }],
      ["/mcp call", { service: "Gmail", tool: "GMAIL_FETCH_EMAILS" }],
      ["/mcp call", { service: '내 "서버" \\ 1', tool: "a.b-c_1" }],
      ["/mcp call", { service: longest }],
      ["/mcp query", { service: "Gmail" }],
      ["/memory read", { scope: "user" }],
      ["/memory edit", { scope: "soul" }],
      ["/memory edit", { scope: "thread" }],
      ["/memory link", { scope: "memory" }],
      ["/doc context", { scope: "context" }],
      ["/browser open", { host: "example.com" }],
      ["/browser@3 open", { host: "www.example.com" }],
      ["/browser@12 new_tab", { host: "xn--bcher-kva.de" }],
      ["/web search", { query: "가".repeat(66) + "ab" }],
      ["/web search", { sources: ["example.com"] }],
      ["/web read", { sources: ["www.example.com"] }],
      ["/shell command", { purpose: "package.json 확인 (v2.0)" }],
      ["/shell command", { purpose: "가".repeat(79) + "…" }],
      ["/shell tests", { purpose: "Check the login", programs: ["pnpm test"] }],
      ["/shell build", { programs: ["cargo build"] }],
      ["/shell lint", { programs: ["pnpm run lint"] }],
      ["/shell status", { programs: ["git status"] }],
      ["/shell diff", { programs: ["git diff"] }],
      ["/shell search", { programs: ["rg"] }],
      ["/shell list", { programs: ["ls"], more: true }],
      [
        "/shell command",
        {
          purpose: "Start it",
          programs: ["docker compose up", "python3", "7z", "g++"],
          more: true,
        },
      ],
      ["/shell command", { programs: ["a".repeat(40)] }],
    ] as const) {
      expect(step(`${action} ${JSON.stringify(detail)}`)).toEqual([
        action,
        detail,
      ]);
    }
  });

  it("drops whatever else follows such a label", () => {
    const secret = "private";
    for (const [action, rest] of [
      // Not one compact object, or one that names a field twice.
      ["/mcp call", secret],
      ["/mcp call", `{"service":"${secret}`],
      ["/mcp call", `["${secret}"]`],
      ["/mcp call", "null"],
      ["/mcp call", "{}"],
      ["/mcp call", `{"service": "${secret}"}`],
      ["/mcp call", `{"service":"${secret}"} `],
      ["/mcp call", `{"service":"${secret}","service":"Gmail"}`],
      ["/mcp call", `{"service":"Gmail"}\n${secret}`],
      // Fields that are not its own, beside ones that are.
      ["/mcp call", `{"service":"Gmail","arguments":{"q":"${secret}"}}`],
      ["/mcp call", `{"service":"Gmail","page":1}`],
      ["/mcp call", `{"service":"Gmail","__proto__":"${secret}"}`],
      ["/mcp list", `{"service":"${secret}"}`],
      ["/mcp tools", `{"service":"Gmail","tool":"${secret}"}`],
      ["/mcp query", `{"service":"Gmail","query":"${secret}"}`],
      ["/memory read", `{"scope":"user","id":7}`],
      ["/browser open", `{"host":"example.com","url":"${secret}"}`],
      ["/browser@3 click", `{"host":"example.com"}`],
      // Values that are not what the engine writes.
      ["/mcp call", `{"service":""}`],
      ["/mcp call", `{"service":" Gmail"}`],
      ["/mcp call", `{"service":"${"가".repeat(22)}"}`],
      ["/mcp call", `{"service":"dana@example.com"}`],
      ["/mcp call", `{"service":"https://example.com/${secret}"}`],
      ["/mcp call", `{"service":"Gmail\\n${secret}"}`],
      ["/mcp call", `{"service":"Gmail\u202e"}`],
      ["/mcp call", `{"service":1}`],
      ["/mcp call", `{"service":"Gmail","tool":"${secret} tool"}`],
      ["/mcp call", `{"tool":"${"a".repeat(129)}"}`],
      ["/mcp tools", `{"page":0}`],
      ["/mcp tools", `{"page":1.5}`],
      ["/mcp tools", `{"page":"2"}`],
      ["/mcp tools", `{"continued":false}`],
      ["/mcp tools", `{"page":2,"continued":true}`],
      ["/memory read", `{"scope":"${secret}"}`],
      ["/memory read", `{"scope":"context"}`],
      ["/doc context", `{"scope":"user"}`],
      ["/doc context", `{"scope":"context","query":"${secret}"}`],
      ["/browser open", `{"host":"example.com:8443"}`],
      ["/browser open", `{"host":"example.com/${secret}"}`],
      ["/browser open", `{"host":"dana@example.com"}`],
      ["/browser open", `{"host":"127.0.0.1"}`],
      ["/browser open", `{"host":"localhost"}`],
      ["/web read", `{"query":"${secret}"}`],
      ["/web read", `{"sources":"example.com"}`],
      ["/web read", `{"sources":["example.com"],"url":"${secret}"}`],
      ["/web read", `{"sources":["example.com","example.com"]}`],
      ["/web search", `{"query":"${secret}","sources":[]}`],
      ["/web search", `{"query":"${secret}","sources":[1]}`],
      ["/web search", `{"query":"${secret}","sources":["example.com/path"]}`],
      ["/web search", `{"sources":["office.internal"]}`],
      ["/web search", `{"sources":["tenant.example.com"]}`],
      ["/web search", `{"sources":["127.0.0.1"]}`],
      [
        "/web search",
        `{"sources":["a.co","b.co","c.co","d.co","e.co","f.co"]}`,
      ],
      ["/web search", `{"query":"${"가".repeat(67)}"}`],
      ["/web search", `{"query":"${secret}\\nline"}`],
      ["/web search", `{"query":"${secret}\u202e"}`],
      ["/web search", `{"query":"${secret}\u034f"}`],
      ["/web search", `{"query":"${secret}@example.com"}`],
      ["/web search", `{"query":"https://example.com/${secret}"}`],
      ["/web search", `{"query":"token=${secret}"}`],
    ] as const) {
      expect(step(`${action} ${rest}`), rest).toEqual([action, undefined]);
    }
  });

  it("reads a shell label that is not the engine's as only some command", () => {
    const secret = "private";
    for (const rest of [
      secret,
      "",
      "{}",
      `{"purpose":"${secret}`,
      `{"purpose": "${secret}"}`,
      `{"purpose":"${secret}"}\n${secret}`,
      `{"purpose":"${secret}","command":"rm ${secret}"}`,
      `{"purpose":"${secret}","service":"Gmail"}`,
      // A purpose the engine would have left out or cut.
      `{"purpose":""}`,
      `{"purpose":" ${secret}"}`,
      `{"purpose":1}`,
      `{"purpose":"${"가".repeat(80)}a"}`,
      `{"purpose":"${secret}\\nline"}`,
      `{"purpose":"${secret}\\u0007"}`,
      `{"purpose":"${secret}\u202e"}`,
      `{"purpose":"${secret}\u200d"}`,
      `{"purpose":"${secret}\u2028"}`,
      `{"purpose":"Get https://example.com/${secret}"}`,
      `{"purpose":"Mail dana@example.com"}`,
      `{"purpose":"Check ${"0a".repeat(32)}"}`,
      `{"purpose":"Use ${"aB3".repeat(8)}"}`,
      // Programs that are not from a fixed table, or not a list of them.
      `{"programs":"${secret}"}`,
      `{"programs":[]}`,
      `{"programs":[1]}`,
      `{"programs":["rm","rm"]}`,
      `{"programs":["a","b","c","d","e"]}`,
      `{"programs":["${"a".repeat(41)}"]}`,
      `{"programs":["/usr/bin/${secret}"]}`,
      `{"programs":["rm -rf"]}`,
      `{"programs":["git commit ${secret} now"]}`,
      `{"programs":["Rm"]}`,
      `{"programs":["rm\u200b"]}`,
      `{"purpose":"Clean up","programs":["rm ${secret}/x"]}`,
      // More than nothing named.
      `{"more":true}`,
      `{"purpose":"Clean up","more":true}`,
      `{"programs":["rm"],"more":false}`,
    ]) {
      expect(step(`/shell tests ${rest}`), rest).toEqual([
        "/shell command",
        undefined,
      ]);
    }
    // Only the operation's own label carries them.
    expect(step('/mcp call {"purpose":"Clean up"}')).toEqual([
      "/mcp call",
      undefined,
    ]);
  });

  it("keeps every other action as it was logged", () => {
    for (const text of [
      "/mcp list",
      "/mcp call",
      "/memory read",
      "/browser open",
      "/browser@3 screenshot",
      "/shell status",
      "/doc context",
      '/doc read {"scope":"user"}',
      '/read /mcp call {"service":"Gmail"}',
      '/write notes.txt\n/memory read {"scope":"user"}',
      '/computer {"type":"screenshot"}',
    ]) {
      expect(step(text)).toEqual([text, undefined]);
    }
  });

  it("leaves the text of an approval alone", () => {
    const text = '/browser open {"host":"example.com"}';
    expect(
      timeline([event(1, "approval_requested", text, { approvalId: 7n })])[0],
    ).toMatchObject({ type: "approval", action: text });
  });
});

describe("buildTimeline with tool times", () => {
  /** A turn's log of `[kind, text, time]`, each logged after the other. */
  const turn = (
    ...log: readonly (readonly [string, string, number])[]
  ): readonly Item[] =>
    timeline([
      event(1, "ai_started"),
      ...log.map(([kind, text, at], index) =>
        event(index + 2, kind, text, { at }),
      ),
    ]);
  /** Each step's outcome and time. */
  const times = (items: readonly Item[]) =>
    items.flatMap((item) =>
      item.type === "tool"
        ? [[item.action, item.outcome?.text, item.elapsedMs]]
        : [],
    );

  it("times each step that ran on its own", () => {
    expect(
      times(
        turn(
          ["ai_tool", '/doc context {"scope":"context"}', 1000],
          ["result", "ok", 1040],
          ["ai_tool", '/memory edit {"scope":"user"}', 2000],
          ["result", "ok", 2100],
          ["ai_tool", '/mcp call {"service":"Gmail"}', 3000],
          ["result", "MCP tool failed", 4500],
          ["ai_tool", "/shell status", 5000],
          ["result", "Command succeeded", 5000],
          ["ai_tool", '/browser open {"host":"example.com"}', 6000],
          ["error", "unavailable", 6010],
          ["ai_tool", "/room call 2", 7000],
          ["error", "forbidden", 7005],
        ),
      ),
    ).toEqual([
      ["/doc context", "ok", 40],
      ["/memory edit", "ok", 100],
      ["/mcp call", "MCP tool failed", 1500],
      ["/shell status", "Command succeeded", 0],
      ["/browser open", "unavailable", 10],
      ["/room call 2", "forbidden", 5],
    ]);
  });

  it("gives no time without both, or when they run backwards", () => {
    for (const [began, ended] of [
      [0, 0],
      [0, 1000],
      [1000, 0],
      [1000, 999],
    ] as const) {
      const [, tool] = timeline([
        event(1, "user", "nodes?"),
        event(2, "ai_tool", "/nodes list", { at: began }),
        event(3, "result", "ok", { at: ended }),
      ]);
      expect(tool).toMatchObject({ outcome: { text: "ok" } });
      expect(tool).not.toHaveProperty("elapsedMs");
    }
  });

  it("gives no time to a step cut short or without an outcome", () => {
    for (const [kind, text] of [
      ["ai_cancelled", ""],
      ["ai_failed", "unavailable"],
      ["assistant", "Done."],
    ] as const) {
      const items = turn(["ai_tool", "/nodes list", 1000], [kind, text, 2000]);
      expect(times(items)).toEqual([["/nodes list", undefined, undefined]]);
    }
  });

  it("times no step that overlapped another until all have answered", () => {
    const items = turn(
      ["ai_tool", "/nodes list", 1000],
      ["ai_tool", "/bots list", 1100],
      ["result", "ok", 1200],
      // One of the two may still answer.
      ["ai_tool", "/task list", 1300],
      ["result", "ok", 1400],
      ["result", "ok", 1500],
      ["ai_tool", "/skill list", 2000],
      ["result", "ok", 2300],
    );
    expect(times(items)).toEqual([
      ["/nodes list", undefined, undefined],
      ["/bots list", "ok", undefined],
      ["/task list", "ok", undefined],
      ["/skill list", "ok", 300],
    ]);
  });

  it("never times a failure that a step before it may have logged", () => {
    const after = (kind: string, text: string) =>
      times(
        turn(
          ["ai_tool", "/doc read", 1000],
          ["ai_tool", "/mcp call", 2000],
          [kind, text, 2500],
        ),
      ).at(-1);
    // A document step logs no success, so a result is never its own.
    expect(after("result", "ok")).toEqual(["/mcp call", "ok", 500]);
    expect(after("error", "conflict")).toEqual([
      "/mcp call",
      "conflict",
      undefined,
    ]);
  });

  it("times each bot's steps apart", () => {
    const [ada, bo] = [{ botId: 2n }, { botId: 3n }];
    const items = timeline([
      event(1, "ai_started", "", ada),
      event(2, "ai_started", "", bo),
      event(3, "ai_tool", "/nodes list", { ...ada, at: 1000 }),
      event(4, "ai_tool", "/bots list", { ...bo, at: 1100 }),
      event(5, "result", "ok", { ...ada, at: 1400 }),
      event(6, "error", "limited", { ...bo, at: 1900 }),
    ]);
    expect(times(items)).toEqual([
      ["/nodes list", "ok", 400],
      ["/bots list", "limited", 800],
    ]);
  });

  describe("with a memory step beside another step", () => {
    const memory = '/memory read {"scope":"user"}';
    const mcp = '/mcp call {"service":"Gmail"}';
    /** Both steps at once, then their outcomes, whichever logs first. */
    const beside = (
      steps: readonly [string, string],
      ...outcomes: readonly (readonly [string, string])[]
    ) => {
      const items = turn(
        ...steps.map(
          (action, index) => ["ai_tool", action, 1000 + index] as const,
        ),
        ...outcomes.map(
          ([kind, text], index) => [kind, text, 1100 + index] as const,
        ),
      );
      // No outcome shows on its own, apart from its step, or with a time.
      expect(items.some((item) => item.type === "outcome")).toBe(false);
      expect(
        items.some((item) => item.type === "tool" && "elapsedMs" in item),
      ).toBe(false);
      return new Map(
        items.flatMap((item) =>
          item.type === "tool" ? [[item.action, item] as const] : [],
        ),
      );
    };
    const orders = <T>(one: T, other: T) =>
      [
        [one, other],
        [other, one],
      ] as const;

    it("gives each its own when only one of them can have logged it", () => {
      const context = '/doc context {"scope":"context"}';
      for (const [recall, action, text] of [
        [memory, mcp, "MCP tool failed"],
        [context, mcp, "MCP tool failed"],
        [memory, "/shell tests", "Command failed"],
        [memory, "/browser click", "Browser action failed"],
      ] as const) {
        for (const steps of orders<string>(recall, action)) {
          for (const texts of orders<string>("ok", text)) {
            const tools = beside(
              steps,
              ["result", texts[0]],
              ["result", texts[1]],
            );
            expect(tools.get(recall.split(" {")[0] ?? "")).toMatchObject({
              outcome: { kind: "result", text: "ok" },
              unclear: false,
            });
            expect(tools.get(action.split(" {")[0] ?? "")).toMatchObject({
              outcome: { kind: "result", text },
              unclear: false,
            });
          }
        }
      }
    });

    it("gives both the outcome they share", () => {
      for (const [kind, text] of [
        ["result", "ok"],
        ["error", "unavailable"],
      ] as const) {
        const tools = beside([memory, mcp], [kind, text], [kind, text]);
        for (const tool of tools.values()) {
          expect(tool).toMatchObject({ outcome: { kind, text } });
        }
      }
    });

    it("tells of neither when either may have failed", () => {
      const unknown = { outcome: null, settled: true, unclear: true };
      for (const steps of [
        ...orders<string>(memory, mcp),
        ...orders<string>('/doc context {"scope":"context"}', "/schedule list"),
      ]) {
        for (const outcomes of orders<readonly [string, string]>(
          ["result", "ok"],
          ["error", "unavailable"],
        )) {
          for (const tool of beside(steps, ...outcomes).values()) {
            expect(tool).toMatchObject(unknown);
          }
        }
      }
    });

    it("tells nothing until both have answered, and then goes on", () => {
      const start = [
        ["ai_tool", memory, 1000],
        ["ai_tool", mcp, 1010],
        ["result", "ok", 1100],
      ] as const;
      const running = turn(...start);
      expect(times(running)).toEqual([
        ["/memory read", undefined, undefined],
        ["/mcp call", undefined, undefined],
      ]);
      expect(activityOf(running)).toBe("running");
      expect(
        times(
          turn(
            ...start,
            ["result", "MCP tool failed", 1200],
            ["ai_tool", "/nodes list", 2000],
            ["result", "ok", 2300],
          ),
        ),
      ).toEqual([
        ["/memory read", "ok", undefined],
        ["/mcp call", "MCP tool failed", undefined],
        ["/nodes list", "ok", 300],
      ]);
    });

    it("times the steps after an older memory step, which logged no result", () => {
      expect(
        times(
          turn(
            ["ai_tool", "/doc context", 1000],
            ["ai_tool", "/memory read", 1500],
            ["ai_tool", "/nodes list", 2000],
            ["result", "ok", 2100],
            ["ai_tool", "/mcp call", 3000],
            ["result", "ok", 3400],
          ),
        ),
      ).toEqual([
        ["/doc context", undefined, undefined],
        ["/memory read", undefined, undefined],
        ["/nodes list", "ok", 100],
        ["/mcp call", "ok", 400],
      ]);
    });
  });
});

describe("buildTimeline with outcomes that name their step", () => {
  /** Each step's outcome, time, and whether it still shows as running. */
  const steps = (items: readonly Item[]) =>
    items.flatMap((item) =>
      item.type === "tool"
        ? [
            [
              item.key,
              item.outcome?.text ?? null,
              item.elapsedMs,
              item.outcome === null && !item.settled,
            ],
          ]
        : [],
    );
  const memory = '/memory read {"scope":"user"}';

  it("gives overlapping steps their own outcomes and times in any order", () => {
    const both = [
      event(1, "ai_started"),
      event(2, "ai_tool", "/shell tests", { at: 1000 }),
      event(3, "ai_tool", "/read notes.txt", { at: 1100 }),
    ];
    expect(steps(timeline(both))).toEqual([
      ["2", null, undefined, true],
      ["3", null, undefined, true],
    ]);
    const one = [...both, event(4, "result", "milk", { callId: 3, at: 1300 })];
    expect(steps(timeline(one))).toEqual([
      ["2", null, undefined, true],
      ["3", "milk", 200, false],
    ]);
    expect(activityOf(timeline(one))).toBe("running");
    // A step or words that come in meanwhile end neither.
    const more = [
      ...one,
      event(5, "ai_tool", "/task list", { at: 1400 }),
      event(6, "ai_delta", "Still testing."),
    ];
    expect(steps(timeline(more))).toEqual([
      ["2", null, undefined, true],
      ["3", "milk", 200, false],
      ["5", null, undefined, true],
    ]);
    const all = [
      ...more,
      event(7, "result", "ok", { callId: 5, at: 1500 }),
      event(8, "result", "Command succeeded", { callId: 2, at: 4000 }),
    ];
    const ending = event(9, "assistant", "Still testing.");
    for (const log of [all, [...all, ending], compacted(all, ending)]) {
      const items = timeline(log);
      expect(steps(items)).toEqual([
        ["2", "Command succeeded", 3000, false],
        ["3", "milk", 200, false],
        ["5", "ok", 100, false],
      ]);
      expect(items.some((item) => item.type === "outcome")).toBe(false);
      expect(items.some((item) => item.type === "tool" && item.unclear)).toBe(
        false,
      );
    }
  });

  it("keeps a failure among overlapping steps on the step that failed", () => {
    const items = timeline([
      event(1, "ai_started"),
      event(2, "ai_tool", "/shell build", { at: 1000 }),
      event(3, "ai_tool", "/mcp call", { at: 1010 }),
      event(4, "ai_tool", "/read notes.txt", { at: 1020 }),
      event(5, "error", "forbidden", { callId: 3, at: 1050 }),
      event(6, "result", "milk", { callId: 4, at: 1100 }),
      event(7, "result", "Command succeeded", { callId: 2, at: 1900 }),
      event(8, "assistant", "Done."),
    ]);
    expect(
      items.flatMap((item) =>
        item.type === "tool"
          ? [[item.outcome?.kind, item.outcome?.text, item.elapsedMs]]
          : [],
      ),
    ).toEqual([
      ["result", "Command succeeded", 900],
      ["error", "forbidden", 40],
      ["result", "milk", 80],
    ]);
  });

  it("keeps quiet memory and document steps apart from a shell command", () => {
    const items = timeline([
      event(1, "ai_started"),
      event(2, "ai_tool", "/shell tests", { at: 1000 }),
      event(3, "ai_tool", memory, { at: 1010 }),
      event(4, "ai_tool", "/doc read", { at: 1020 }),
      event(5, "error", "conflict", { callId: 4, at: 1030 }),
      event(6, "result", "Command failed", { callId: 2, at: 1500 }),
      event(7, "result", "ok", { callId: 3, at: 1600 }),
      event(8, "assistant", "Done."),
    ]);
    expect(steps(items)).toEqual([
      ["2", "Command failed", 500, false],
      ["3", "ok", 590, false],
      ["4", "conflict", 10, false],
    ]);
  });

  it("shows a refused call of other members beside a running step", () => {
    const start = [
      event(1, "ai_started"),
      event(2, "ai_tool", "/shell tests"),
      event(3, "ai_tool", "/room call 2"),
    ];
    const refused = timeline([
      ...start,
      event(4, "error", "forbidden", { callId: 3 }),
    ]);
    expect(steps(refused)).toEqual([
      ["2", null, undefined, true],
      ["3", "forbidden", undefined, false],
    ]);
    const answered = timeline([
      ...start,
      event(4, "result", "ok", { callId: 3 }),
      event(5, "ai_cancelled"),
    ]);
    // It answered, so the stop does not bring it into sight.
    expect(shown(answered)).toEqual([
      ["2", "tool", "/shell tests"],
      ["1", "stopped", ""],
    ]);
    expect(answered[0]).toMatchObject({ interrupted: "stopped" });
  });

  it("shows no outcome whose step is not loaded, and each once it is", () => {
    const log = [
      event(1, "ai_started"),
      event(2, "ai_tool", "/shell tests", { at: 1000 }),
      event(3, "ai_tool", "/read notes.txt", { at: 1100 }),
      event(4, "error", "unavailable", { callId: 2, at: 1200 }),
      event(5, "result", "milk", { callId: 3, at: 1300 }),
      event(6, "assistant", "Done."),
    ];
    // Never given to the one step that is loaded.
    expect(steps(timeline(log.slice(2, 4)))).toEqual([
      ["3", null, undefined, true],
    ]);
    expect(shown(timeline(log.slice(2)))).toEqual([
      ["3", "tool", "/read notes.txt"],
      ["6", "done", "Done."],
    ]);
    expect(shown(timeline(log.slice(3)))).toEqual([["6", "done", "Done."]]);
    expect(steps(timeline(log))).toEqual([
      ["2", "unavailable", 200, false],
      ["3", "milk", 200, false],
    ]);
  });

  it("clips every step of a stretch whose outcomes are past it", () => {
    const log = [
      event(1, "ai_started"),
      event(2, "ai_tool", "/shell tests"),
      event(3, "ai_tool", "/read notes.txt"),
    ];
    const { clipped } = settleArchive(timeline(log), []);
    expect([...clipped]).toEqual(["2", "3"]);
  });

  it("stops every step still running with its turn", () => {
    const items = timeline([
      event(1, "ai_started"),
      event(2, "ai_tool", "/shell tests"),
      event(3, "ai_tool", "/read notes.txt"),
      event(4, "ai_cancelled"),
    ]);
    expect(
      items.flatMap((item) => (item.type === "tool" ? item.interrupted : [])),
    ).toEqual(["stopped", "stopped"]);
  });

  it("reads turns of older logs beside newer ones by their order as before", () => {
    /** Two overlapping steps, their outcomes the other way around. */
    const turn = (first: number, named: boolean) => [
      event(first, "ai_started"),
      event(first + 1, "ai_tool", "/shell tests", { at: 1000 }),
      event(first + 2, "ai_tool", "/read notes.txt", { at: 1100 }),
      event(first + 3, "result", "milk", {
        callId: named ? first + 2 : 0,
        at: 1200,
      }),
      event(first + 4, "result", "Command succeeded", {
        callId: named ? first + 1 : 0,
        at: 1300,
      }),
      event(first + 5, "ai_tool", "/task list", { at: 2000 }),
      event(first + 6, "result", "ok", {
        callId: named ? first + 5 : 0,
        at: 2100,
      }),
      event(first + 7, "assistant", "Done."),
    ];
    const old = steps(timeline(turn(1, false)));
    // Which of the two an old result is of cannot be told.
    expect(old).toEqual([
      ["2", null, undefined, false],
      ["3", null, undefined, false],
      ["6", "ok", 100, false],
    ]);
    const items = timeline([
      ...turn(1, false),
      ...turn(11, true),
      ...turn(21, false),
    ]);
    expect(steps(items)).toEqual([
      ...old,
      ["12", "Command succeeded", 300, false],
      ["13", "milk", 100, false],
      ["16", "ok", 100, false],
      ...old.map(([key, ...rest]) => [String(Number(key) + 20), ...rest]),
    ]);
  });

  it("answers each bot's steps while members answer at once", () => {
    const [ada, bo] = [{ botId: 2n }, { botId: 3n }];
    const items = timeline([
      event(1, "ai_started", "", ada),
      event(2, "ai_started", "", bo),
      event(3, "ai_tool", "/shell tests", ada),
      event(4, "ai_tool", "/shell build", bo),
      event(5, "ai_tool", "/task list", ada),
      event(6, "result", "Command failed", { ...bo, callId: 4 }),
      event(7, "result", "Command succeeded", { ...ada, callId: 3 }),
    ]);
    expect(steps(items)).toEqual([
      ["3", "Command succeeded", undefined, false],
      ["4", "Command failed", undefined, false],
      ["5", null, undefined, true],
    ]);
  });
});

describe("buildTimeline with memory steps", () => {
  it("shows memory steps and splits the reply at them, live and replayed", () => {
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
      ["3", "tool", "/doc context"],
      ["2", "done", "좋아요."],
      ["6", "tool", "/memory edit"],
      ["5", "streaming", ""],
    ]);
    // The first answered, as the turn went on; the latest still runs.
    expect(running[1]).toMatchObject({ outcome: null, settled: true });
    expect(running[3]).toMatchObject({ outcome: null, settled: false });
    expect(waiting(running)).toEqual(["5"]);
    expect(activityOf(running)).toBe("running");

    const live = [...start, event(7, "ai_delta", "이제 다날이에요.")];
    const going = timeline(live);
    expect(shown(going).at(-1)).toEqual(["5", "streaming", "이제 다날이에요."]);
    expect(going[3]).toMatchObject({ settled: true, interrupted: null });
    expect(activityOf(going)).toBe("replying");

    const ending = event(8, "assistant", "좋아요.이제 다날이에요.");
    const done = timeline([...live, ending]);
    expect(shown(done)).toEqual([
      ["1", "user", "넌 지금부터 다날이야"],
      ["3", "tool", "/doc context"],
      ["2", "done", "좋아요."],
      ["6", "tool", "/memory edit"],
      ["5", "done", "이제 다날이에요."],
    ]);
    expect(timeline(compacted(live, ending))).toEqual(done);

    // Memory steps in a row sit next to each other, between the words.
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
    ).toEqual([
      ["1", "done", "Got it "],
      ["3", "tool", "/memory read"],
      ["4", "tool", "/memory link"],
      ["2", "done", "Dana."],
    ]);
  });

  it("keeps each outcome on its own call around memory steps", () => {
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
      ["10", "tool", "/memory read"],
      ["11", "tool", "/schedule list"],
    ]);
    expect(
      items.flatMap((item) =>
        item.type === "tool" ? [[item.key, item.outcome?.text ?? null]] : [],
      ),
    ).toEqual([
      ["2", "12:00"],
      ["6", "unavailable"],
      ["10", null],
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
      ["4", "tool", "/doc context"],
      ["5", "approval", '/doc {"op":"edit","id":7}'],
      ["1", "done", "Done."],
    ]);
    expect(items[3]).toMatchObject({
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

  it("never shows a command's result as that of a memory step beside it", () => {
    const outcomes = (command: string, ...results: readonly string[]) =>
      timeline([
        event(1, "ai_started"),
        event(2, "ai_tool", command),
        event(3, "ai_tool", "/memory read"),
        ...results.map((text, index) => event(4 + index, "result", text)),
        event(9, "assistant", "Done."),
      ]).flatMap((item) =>
        item.type === "tool" || item.type === "outcome"
          ? [[item.key, item.type === "tool" ? item.outcome : item.text]]
          : [],
      );
    const none = [
      ["2", null],
      ["3", null],
    ];
    expect(outcomes("/run cat key", "private\n[exit status 0]")).toEqual(none);
    // The memory step may answer before the command does.
    expect(outcomes("/shell tests", "ok", "Command succeeded")).toEqual(none);
  });

  describe("with images the bot sent", () => {
    const gallery = (cursor: number, imageCount: number, text = "") => {
      const sent = event(cursor, "assistant_images", text);
      sent.imageCount = imageCount;
      return sent;
    };

    it("splits the words at them, live and once the pieces are dropped", () => {
      const start = [
        event(1, "ai_started"),
        event(2, "ai_delta", "Here: "),
        event(3, "ai_boundary", "6"),
        gallery(4, 2),
        gallery(5, 1, "Last"),
      ];
      const open = timeline(start);
      expect(shown(open)).toEqual([
        ["1", "done", "Here: "],
        ["4", "images"],
        ["5", "images"],
        ["3", "streaming", ""],
      ]);
      expect(open.slice(1, 3)).toMatchObject([
        { images: 2, text: "", botId: 1n },
        { images: 1, text: "Last", botId: 1n },
      ]);
      expect(activityOf(open)).toBe("replying");

      const live = [...start, event(6, "ai_delta", "done.")];
      const ending = event(7, "assistant", "Here: done.");
      const done = shown(timeline([...live, ending]));
      expect(done).toEqual([
        ["1", "done", "Here: "],
        ["4", "images"],
        ["5", "images"],
        ["3", "done", "done."],
      ]);
      expect(shown(timeline(compacted(live, ending)))).toEqual(done);
    });

    it("leaves only them of an answer without words", () => {
      const start = [event(1, "ai_started"), gallery(2, 3)];
      expect(shown(timeline(start))).toEqual([
        ["2", "images"],
        ["1", "streaming", ""],
      ]);
      expect(shown(timeline([...start, event(3, "assistant", "")]))).toEqual([
        ["2", "images"],
      ]);
      expect(
        shown(timeline([...start, event(3, "ai_failed", "limited")])),
      ).toEqual([
        ["2", "images"],
        ["1", "failed", ""],
      ]);
    });

    it("leaves a step that still runs beside them waiting", () => {
      const start = [
        event(1, "ai_started"),
        event(2, "ai_tool", "/mcp list"),
        gallery(3, 1),
      ];
      const running = timeline(start);
      expect(running[0]).toMatchObject({ outcome: null, settled: false });
      expect(activityOf(running)).toBe("running");
      expect(timeline([...start, event(4, "result", "ok")])[0]).toMatchObject({
        outcome: { text: "ok" },
      });
    });

    it("keeps each bot's among its own words in concurrent turns", () => {
      const other = gallery(5, 1);
      other.botId = 2n;
      expect(
        shown(
          timeline([
            event(1, "ai_started"),
            event(2, "ai_started", "", { botId: 2n }),
            event(3, "ai_delta", "One"),
            event(4, "ai_delta", "Two", { botId: 2n }),
            other,
            event(6, "ai_delta", " more"),
            event(7, "assistant", "One more"),
            event(8, "assistant", "Two", { botId: 2n }),
          ]),
        ),
      ).toEqual([
        ["1", "done", "One more"],
        ["2", "done", "Two"],
        ["5", "images"],
      ]);
    });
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

  it("shows a memory step outside any loaded turn, but a call of others only when it failed", () => {
    const alone = (action: string, kind: string, text: string) =>
      timeline([event(5, "ai_tool", action), event(6, kind, text)]);
    const answered = alone("/memory edit", "ai_delta", "Hi");
    expect(shown(answered)).toEqual([
      ["5", "tool", "/memory edit"],
      ["6", "streaming", "Hi"],
    ]);
    expect(answered[0]).toMatchObject({ settled: true, interrupted: null });
    expect(shown(alone("/memory edit", "error", "forbidden"))).toEqual([
      ["5", "tool", "/memory edit"],
    ]);

    expect(shown(alone("/room call 2", "ai_delta", "Hi"))).toEqual([
      ["6", "streaming", "Hi"],
    ]);
    expect(shown(alone("/room call", "error", "forbidden"))).toEqual([
      ["5", "tool", "/room call"],
    ]);
  });
});
