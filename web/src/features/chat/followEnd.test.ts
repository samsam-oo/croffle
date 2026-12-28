import { beforeEach, describe, expect, it, vi } from "vitest";

import { EndFollower } from "./followEnd";

const VIEW = 300;
const LINE = 21;

let frames = new Map<number, FrameRequestCallback>();
let now = 0;

/** Runs one animation frame. */
function frame() {
  const due = frames;
  frames = new Map();
  now += 1000 / 60;
  for (const callback of due.values()) {
    callback(now);
  }
}

/** A scroller that keeps whole pixels only, as a browser may. */
function scrollerOf(content: number) {
  let height = content;
  let top = 0;
  const element = document.createElement("div");
  const clamp = () => Math.max(0, Math.min(top, height - VIEW));
  Object.defineProperties(element, {
    clientHeight: { get: () => VIEW },
    scrollHeight: { get: () => height },
    scrollTop: {
      get: clamp,
      set: (value: number) => {
        top = Math.round(value);
        top = clamp();
      },
    },
  });
  return {
    element,
    grow: (by: number) => {
      height += by;
      top = clamp();
    },
  };
}

function motion(reduced: boolean) {
  vi.stubGlobal("matchMedia", () => ({ matches: reduced }));
}

beforeEach(() => {
  frames = new Map();
  let ids = 0;
  vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => {
    ids += 1;
    frames.set(ids, callback);
    return ids;
  });
  vi.stubGlobal("cancelAnimationFrame", (id: number) => frames.delete(id));
  motion(false);
});

/** At the end of a long log, with one more line just come in. */
function behind() {
  const scroller = scrollerOf(1000);
  const follower = new EndFollower();
  follower.follow(scroller.element, false);
  scroller.grow(LINE);
  follower.follow(scroller.element, true);
  return { ...scroller, follower };
}

describe("Following the end", () => {
  it("closes a new line over several frames, and one more on the way", () => {
    const { element, follower, grow } = behind();
    const steps: number[] = [];
    const step = () => {
      const before = element.scrollTop;
      frame();
      steps.push(element.scrollTop - before);
    };
    step();
    step();
    grow(LINE);
    follower.follow(element, true);
    for (let count = 0; follower.running && count < 20; count += 1) {
      step();
    }
    expect(element.scrollTop).toBe(1000 + 2 * LINE - VIEW);
    expect(Math.max(...steps)).toBeLessThan(LINE);
    expect(Math.min(...steps)).toBeGreaterThanOrEqual(0);
    expect(steps.length).toBeLessThan(16);
    expect(frames.size).toBe(0);
  });

  it("stops where the reader takes over, and knows they turned back", () => {
    const { element, follower } = behind();
    frame();
    element.scrollTop -= 5;
    const left = element.scrollTop;
    expect(follower.holds(element)).toBe(false);
    frame();
    frame();
    expect(element.scrollTop).toBe(left);
    expect(follower.running).toBe(false);
    expect(follower.turned).toBe(true);
    follower.giveWay(3);
    expect(follower.turned).toBe(false);
  });

  it.each([
    ["wheel", new WheelEvent("wheel", { deltaY: -100 }), false],
    ["wheel toward the end", new WheelEvent("wheel", { deltaY: 100 }), true],
    ["key", new KeyboardEvent("keydown", { key: "PageUp" }), false],
    ["typing", new KeyboardEvent("keydown", { key: "a" }), true],
  ])("hears of a %s before it moves anything", (_name, event, runs) => {
    const { element, follower } = behind();
    element.dispatchEvent(event);
    expect(follower.running).toBe(runs);
    expect(follower.turned).toBe(!runs);
  });

  it("takes shorter content for no one's move", () => {
    const { element, follower, grow } = behind();
    frame();
    grow(-2 * LINE);
    expect(follower.holds(element)).toBe(true);
    frame();
    expect(element.scrollTop).toBe(1000 - LINE - VIEW);
    expect(follower.running).toBe(false);
    expect(follower.turned).toBe(false);
  });

  it("is there at once from afar, with reduced motion, and on a hidden page", () => {
    const { element, follower, grow } = behind();
    grow(VIEW);
    follower.follow(element, true);
    expect(element.scrollTop).toBe(element.scrollHeight - VIEW);
    expect(follower.running).toBe(false);

    motion(true);
    grow(LINE);
    follower.follow(element, true);
    expect(element.scrollTop).toBe(element.scrollHeight - VIEW);

    motion(false);
    vi.spyOn(document, "hidden", "get").mockReturnValue(true);
    grow(LINE);
    follower.follow(element, true);
    expect(element.scrollTop).toBe(element.scrollHeight - VIEW);
    expect(frames.size).toBe(0);
  });
});
