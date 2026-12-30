import { create } from "@bufbuild/protobuf";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { ChatEvent } from "../connection";
import { duration } from "./duration";
import type { JobState } from "./jobs";
import { JobStore, RETRY_MS } from "./store";

const CHAT = 10n;

function told(
  cursor: number,
  id: number,
  state: JobState,
  name: string | undefined = "Links",
): ChatEvent {
  return create(EventSchema, {
    cursor: BigInt(cursor),
    kind: "job_state",
    sessionId: CHAT,
    botId: 1n,
    text: JSON.stringify({ id, state, name, started: 1000, ended: 5000 }),
  });
}

const listed = (id: number, state: JobState = "running", name = "Links") => ({
  id,
  session_id: Number(CHAT),
  bot_id: 1,
  state,
  name,
  started_at_ms: 1000,
  ended_at_ms: state === "running" || state === "stopping" ? null : 5000,
});

/** Each request so far, with what answers it. */
let asked: {
  readonly path: string;
  readonly answer: (response: Response) => void;
}[] = [];

const flush = () => vi.advanceTimersByTimeAsync(0);

/** Answers the oldest open request, which has to be for `path`. */
async function answer(
  path: string,
  cursor: number,
  ...jobs: readonly ReturnType<typeof listed>[]
) {
  const request = asked.shift();
  expect(request?.path).toBe(path);
  request?.answer(Response.json({ cursor, jobs }));
  await flush();
}

const ALL = "/api/jobs";
const OPEN = "/api/jobs?session_id=10";
const known = (store: JobStore) =>
  store.chat(CHAT).map(({ id, state }) => `${String(id)} ${state}`);

beforeEach(() => {
  vi.useFakeTimers();
  asked = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(
      (path: string) =>
        new Promise<Response>((resolve) => {
          asked.push({ path, answer: resolve });
        }),
    ),
  );
});

afterEach(() => {
  vi.useRealTimers();
});

describe("JobStore", () => {
  it("keeps what an event said after the answer was made", async () => {
    const store = new JobStore("key");
    store.connect();
    store.take([told(11, 1, "succeeded"), told(12, 2, "running")], 0);
    await answer(ALL, 10, listed(1));
    expect(known(store)).toEqual(["1 succeeded", "2 running"]);
    expect(store.counts()).toEqual(new Map([[CHAT, 1]]));
  });

  it("does not bring back what ended before the answer", async () => {
    const store = new JobStore("key");
    const before = [told(3, 1, "running"), told(4, 2, "running")];
    store.take(before, 0);
    store.connect();
    // Only the second still runs; the replay goes on with old events.
    await answer(ALL, 20, listed(2));
    store.take([...before, told(8, 5, "running")], 0);
    expect(known(store)).toEqual(["2 running"]);
    // Its end is news all the same, for the list of what ended.
    store.take([...before, told(8, 5, "running"), told(9, 5, "failed")], 0);
    expect(known(store)).toEqual(["2 running", "5 failed"]);
  });

  it("starts over with another log, whose cursors are lower", async () => {
    const store = new JobStore("key");
    store.connect();
    await answer(ALL, 900, listed(1));
    store.take([told(5, 2, "running")], 1);
    expect(known(store)).toEqual(["2 running"]);
  });

  it("changes the numbers and lists only with the commands", async () => {
    const store = new JobStore("key");
    store.connect();
    await answer(ALL, 10, listed(1));
    const counts = store.counts();
    const jobs = store.chat(CHAT);
    store.take([told(11, 1, "running")], 0);
    expect(store.counts()).toBe(counts);
    expect(store.chat(CHAT)).toBe(jobs);
    store.take([told(11, 1, "running"), told(12, 1, "stopping")], 0);
    expect(store.counts()).toBe(counts);
    expect(known(store)).toEqual(["1 stopping"]);
  });

  it("follows commands on when messages are taken back", async () => {
    const store = new JobStore("key");
    store.connect();
    await answer(ALL, 10, listed(1), listed(3));
    store.take([told(11, 2, "running")], 0);
    // The chat's events went, with those never taken here: 1 ended, 4 began.
    const rewound = create(EventSchema, {
      cursor: 14n,
      kind: "chat_rewound",
      sessionId: CHAT,
      text: "9:2",
    });
    store.take([rewound], 0);
    expect(known(store)).toEqual(["1 running", "2 running", "3 running"]);
    // One answer from before that is not the last word.
    await answer(ALL, 13, listed(1), listed(2), listed(3));
    await answer(ALL, 14, listed(2), listed(3), listed(4));
    expect(known(store)).toEqual(["2 running", "3 running", "4 running"]);
    expect(asked).toEqual([]);
  });

  it("asks once more for a command whose event has no name", async () => {
    const store = new JobStore("key");
    store.open(CHAT);
    store.connect();
    await answer(ALL, 10);
    await answer(OPEN, 10);
    const events = [told(11, 1, "running", "")];
    store.take(events, 0);
    await answer(ALL, 11, listed(1, "running", "make -j4"));
    expect(store.chat(CHAT)).toMatchObject([{ id: 1, name: "make -j4" }]);
    // One the answer does not have either is not asked for again and again.
    store.take([...events, told(12, 2, "running", "")], 0);
    await answer(ALL, 11, listed(1, "running", "make -j4"));
    store.take([...events, told(12, 2, "stopping", "")], 0);
    expect(asked).toEqual([]);
  });

  it("keeps known commands after a refusal and recovers on a pushed invalidation", async () => {
    const store = new JobStore("key");
    const running = told(1, 1, "running");
    store.take([running], 0);
    const leave = store.connect();
    asked
      .shift()
      ?.answer(Response.json({ error: "not_found" }, { status: 404 }));
    await flush();
    await vi.advanceTimersByTimeAsync(10 * RETRY_MS);
    expect(known(store)).toEqual(["1 running"]);
    expect(asked).toEqual([]);

    const rewound = create(EventSchema, {
      cursor: 2n,
      kind: "chat_rewound",
      sessionId: CHAT,
      text: "1:1",
    });
    store.take([running, rewound], 0);
    await answer(ALL, 2, listed(2));
    expect(known(store)).toEqual(["2 running"]);
    leave();
  });

  it.each([429, 503])(
    "asks again after a %i failure, until the connection ends",
    async (status) => {
      const store = new JobStore("key");
      const leave = store.connect();
      asked.shift()?.answer(Response.json({ error: "x" }, { status }));
      await vi.advanceTimersByTimeAsync(RETRY_MS);
      asked.shift()?.answer(Response.json({ error: "x" }, { status }));
      await vi.advanceTimersByTimeAsync(2 * RETRY_MS);
      await answer(ALL, 10, listed(1));
      expect(known(store)).toEqual(["1 running"]);
      store.open(CHAT);
      asked.shift()?.answer(Response.json({ error: "x" }, { status }));
      await flush();
      leave();
      await vi.advanceTimersByTimeAsync(10 * RETRY_MS);
      expect(asked).toEqual([]);
    },
  );
});

it.each([
  [-5000, "0s"],
  [38_999, "38s"],
  [63_000, "1m 03s"],
  [252_000, "4m 12s"],
  [11_100_000, "3h 05m"],
  [183_600_000, "2d 3h"],
])("words %i ms as %s", (ms, text) => {
  expect(duration(ms)).toBe(text);
});
