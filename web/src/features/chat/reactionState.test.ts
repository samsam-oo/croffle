import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { AskedReactions, withGiven } from "./reactionState";

const shown = (asked: AskedReactions) => Object.fromEntries(asked.of("1"));

/** A `send` whose answers the test gives, in order. */
function answering() {
  const answers: PromiseWithResolvers<undefined>[] = [];
  const send = vi.fn<(on: boolean) => Promise<void>>(() => {
    const answer = Promise.withResolvers<undefined>();
    answers.push(answer);
    return answer.promise;
  });
  return { send, answers };
}

const settle = () => vi.advanceTimersByTimeAsync(0);

describe("reactions on their way", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("shows one from the press until the log has it", async () => {
    const asked = new AskedReactions();
    const { send, answers } = answering();
    asked.tell("1", new Set());
    asked.ask("1", "👍", true, send, vi.fn());
    expect(shown(asked)).toEqual({ "👍": true });
    answers[0]?.resolve(undefined);
    await settle();
    // Answered, but its event is yet to come: it must not flicker.
    expect(shown(asked)).toEqual({ "👍": true });
    asked.tell("1", new Set(["👍"]));
    expect(shown(asked)).toEqual({});
    // Another device takes it back: nothing here stands in the way.
    asked.tell("1", new Set());
    expect(shown(asked)).toEqual({});
  });

  it("waits for the answer even where the event comes first", async () => {
    const asked = new AskedReactions();
    const { send, answers } = answering();
    asked.ask("1", "👍", true, send, vi.fn());
    asked.tell("1", new Set(["👍"]));
    answers[0]?.resolve(undefined);
    await settle();
    expect(shown(asked)).toEqual({});
  });

  it("takes a refused one back and says why", async () => {
    const asked = new AskedReactions();
    const { send, answers } = answering();
    const refused = vi.fn();
    asked.ask("1", "👍", true, send, refused);
    const error = new Error("limited");
    answers[0]?.reject(error);
    await settle();
    expect(shown(asked)).toEqual({});
    expect(refused).toHaveBeenCalledExactlyOnceWith(error);
  });

  it("sends only the last of several presses, one after the other", async () => {
    const asked = new AskedReactions();
    const { send, answers } = answering();
    for (const on of [true, false, true, false]) {
      asked.ask("1", "👍", on, send, vi.fn());
    }
    expect(shown(asked)).toEqual({ "👍": false });
    expect(send.mock.calls).toEqual([[true]]);
    answers[0]?.resolve(undefined);
    await settle();
    expect(send.mock.calls).toEqual([[true], [false]]);
    answers[1]?.resolve(undefined);
    await settle();
    expect(send).toHaveBeenCalledTimes(2);
  });

  it("lets go of one whose event never comes", async () => {
    const asked = new AskedReactions();
    const { send, answers } = answering();
    asked.ask("1", "👍", true, send, vi.fn());
    answers[0]?.resolve(undefined);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(shown(asked)).toEqual({});
  });
});

it("adds and takes away only what the user gave", () => {
  const log = [
    { emoji: "👍", by: ["bot", "user"] },
    { emoji: "🎉", by: ["user"] },
  ];
  expect(
    withGiven(
      log,
      new Map([
        ["👍", false],
        ["🎉", false],
        ["🫡", true],
      ]),
      "user",
    ),
  ).toEqual([
    { emoji: "👍", by: ["bot"] },
    { emoji: "🫡", by: ["user"] },
  ]);
});
