import { describe, expect, it, vi } from "vitest";

import { CATCHUP_MS, Pacer } from "./paced";

const FRAME = 1000 / 60;

/** Animation frames that run only when a test says, at the times it says. */
function frames() {
  let next = 1;
  let queue = new Map<number, FrameRequestCallback>();
  let time = 0;
  vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => {
    const id = next;
    next += 1;
    queue.set(id, callback);
    return id;
  });
  vi.stubGlobal("cancelAnimationFrame", (id: number) => {
    queue.delete(id);
  });
  return {
    get time() {
      return time;
    },
    get pending() {
      return queue.size;
    },
    /** Runs the frame that comes `gap` ms after the last one. */
    run(gap = FRAME) {
      time += gap;
      const due = queue;
      queue = new Map();
      for (const callback of due.values()) {
        callback(time);
      }
    },
    /** Runs frames until none is asked for. */
    settle() {
      for (let count = 0; queue.size > 0; count += 1) {
        expect(count).toBeLessThan(100);
        this.run();
      }
    },
  };
}

/** Every length `pacer` shows from now on. */
function watch(pacer: Pacer): number[] {
  const seen: number[] = [];
  pacer.subscribe(() => {
    seen.push(pacer.snapshot());
  });
  return seen;
}

describe("Pacer", () => {
  it("lets bursts flow in steadily, each in full within the catch-up time", () => {
    const clock = frames();
    const pacer = new Pacer("", true);
    const seen = watch(pacer);
    const pieces = [
      "The quick brown fox ",
      "jumps over the lazy dog. ",
      "그리고 한국어 문장도 ",
      "부드럽게 나타난다.",
    ];
    const arrived: { end: number; time: number }[] = [];
    let text = "";
    for (const piece of pieces) {
      text += piece;
      pacer.update(text, true);
      // The next frame is the first to see the piece.
      arrived.push({ end: text.length, time: clock.time + FRAME });
      for (let frame = 0; frame < 12; frame += 1) {
        clock.run();
        for (const piece of arrived) {
          if (piece.time + CATCHUP_MS <= clock.time) {
            expect(pacer.snapshot()).toBeGreaterThanOrEqual(piece.end);
          }
        }
        // Never more than what came.
        expect(pacer.snapshot()).toBeLessThanOrEqual(text.length);
      }
    }
    clock.run(CATCHUP_MS);
    expect(pacer.snapshot()).toBe(text.length);
    expect(clock.pending).toBe(0);
    // Growing only, in many more steps than pieces.
    expect(seen).toEqual([...new Set(seen)].sort((a, b) => a - b));
    expect(seen.length).toBeGreaterThan(pieces.length * 6);
  });

  it("never cuts inside a grapheme", () => {
    const clock = frames();
    const text = "한글 👩‍👩‍👧‍👦 e\u0301 \u1112\u1161\u11ab 🇰🇷 끝";
    const ends = new Set(
      Array.from(
        new Intl.Segmenter(undefined, { granularity: "grapheme" }).segment(
          text,
        ),
        ({ index, segment }) => index + segment.length,
      ),
    );
    const pacer = new Pacer("", true);
    const seen = watch(pacer);
    pacer.update(text, true);
    clock.settle();
    expect(seen.at(-1)).toBe(text.length);
    expect(seen.length).toBeGreaterThan(3);
    for (const length of seen) {
      expect(ends).toContain(length);
    }
  });

  it("shows text that was already there at once, without playing it again", () => {
    const clock = frames();
    const pacer = new Pacer("An earlier reply", false);
    expect(pacer.snapshot()).toBe(16);
    pacer.update("An earlier reply", true);
    expect(clock.pending).toBe(0);
    expect(pacer.snapshot()).toBe(16);
  });

  it("shows everything at once when no longer paced", () => {
    const clock = frames();
    const pacer = new Pacer("", true);
    pacer.update("Some words that are still coming in", true);
    clock.run();
    clock.run();
    expect(pacer.snapshot()).toBeGreaterThan(0);
    expect(pacer.snapshot()).toBeLessThan(35);

    pacer.update("Some words that are still coming in, cut", false);
    expect(pacer.snapshot()).toBe(40);
    expect(clock.pending).toBe(0);
  });

  it("keeps what shows when the stored text differs from the pieces", () => {
    const clock = frames();
    const pacer = new Pacer("", true);
    const seen = watch(pacer);
    pacer.update("Hello wor", true);
    clock.settle();
    expect(pacer.snapshot()).toBe(9);

    pacer.update("Hello, world", true);
    expect(pacer.snapshot()).toBe(9);
    clock.settle();
    expect(pacer.snapshot()).toBe(12);
    expect(seen).toEqual([...new Set(seen)].sort((a, b) => a - b));
  });

  it("catches up at once when frames resume after a pause", () => {
    const clock = frames();
    const pacer = new Pacer("", true);
    const text = "A long answer that arrived while the tab was hidden. ".repeat(
      4,
    );
    pacer.update(text, true);
    clock.run();
    expect(pacer.snapshot()).toBeLessThan(text.length);
    clock.run(5000);
    expect(pacer.snapshot()).toBe(text.length);
    expect(clock.pending).toBe(0);
  });
});
