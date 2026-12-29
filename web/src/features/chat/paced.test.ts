import { describe, expect, it, vi } from "vitest";

import { Pacer } from "./paced";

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
        expect(count).toBeLessThan(200);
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
  /**
   * Reveals pieces that come as `waits` (ms) and `sizes` say; the length
   * shown at every frame until the last one came.
   */
  function flow(waits: readonly number[], sizes: readonly number[]) {
    const clock = frames();
    const pacer = new Pacer("", true);
    const shown: number[] = [];
    let text = "";
    for (const [index, wait] of waits.entries()) {
      for (const until = clock.time + wait; clock.time < until;) {
        clock.run();
        shown.push(pacer.snapshot());
      }
      text += "가".repeat(sizes[index % sizes.length] ?? 0);
      pacer.update(text, true);
      expect(pacer.snapshot()).toBeLessThanOrEqual(text.length);
    }
    return { clock, pacer, text, shown };
  }

  it.each([
    ["steady", [100], [9]],
    ["uneven", [50, 420, 120, 600, 90, 300, 550, 70], [6, 30, 12, 44, 5, 20]],
    ["rare", [500], [40]],
  ])("lets %s pieces flow without a stop or a surge", (_name, waits, sizes) => {
    const { shown } = flow(
      Array.from({ length: 40 }, (_, at) => waits[at % waits.length] ?? 0),
      sizes,
    );
    // Once it knows how the pieces come.
    const settled = shown.slice(shown.length / 4);
    let still = 0;
    let longest = 0;
    for (const [index, length] of settled.entries()) {
      still = length === settled[index - 1] ? still + 1 : 0;
      longest = Math.max(longest, still);
    }
    expect(longest * FRAME).toBeLessThan(100);
    const total = (settled.at(-1) ?? 0) - (settled[0] ?? 0);
    const usual = (6 * total) / settled.length;
    for (let at = 6; at < settled.length; at += 6) {
      const came = (settled[at] ?? 0) - (settled[at - 6] ?? 0);
      expect(came).toBeLessThan(3 * usual + 1);
    }
  });

  it("stays shortly behind, and shows the rest soon once it is whole", () => {
    const { clock, pacer, text } = flow(
      Array.from({ length: 40 }, () => 100),
      [9],
    );
    // Less than half a second of the text.
    expect(text.length - pacer.snapshot()).toBeLessThan(45);
    pacer.update(text, true, true);
    for (let time = 0; time < 700; time += FRAME) {
      clock.run();
    }
    expect(pacer.snapshot()).toBe(text.length);
    expect(clock.pending).toBe(0);
  });

  it.each([
    [
      "a link's address",
      "See [the page](https://example.com/",
      ") now, please.",
    ],
    [
      "the line under a table's head",
      "| a | b |\n|--------|--------",
      "|\n| 1 | 2 |",
    ],
    [
      "the line that opens a fence",
      "Run this:\n```a-long-language-name",
      "\nls -la\n```",
    ],
  ])("takes no time for %s, which never shows", (_name, head, tail) => {
    const clock = frames();
    const pacer = new Pacer("", true);
    const seen = watch(pacer);
    pacer.update(head + "-".repeat(head.includes("|") ? 40 : 0) + tail, true);
    clock.settle();
    // One step past all of it, not a frame for each of its characters.
    const steps = seen.map((length, at) => length - (seen[at - 1] ?? 0));
    expect(Math.max(...steps)).toBeGreaterThan(18);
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
