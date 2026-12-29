import { render } from "@testing-library/react";
import { createElement } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { Textarea } from "../../ui";
import { EndFollower } from "./followEnd";

const VIEW = 300;
const LINE = 21;

let now = 0;

/** The glides drawn on a row, each until it is cancelled. */
class Glide {
  startTime: number | null = null;
  cancelled = false;
  onfinish: (() => void) | null = null;
  readonly #ys: readonly number[];
  readonly #duration: number;

  constructor(
    { transform }: { transform: string[] },
    { duration }: { duration: number },
  ) {
    this.#ys = transform.map((value) => Number.parseFloat(value.slice(11)));
    this.#duration = duration;
  }

  cancel() {
    this.cancelled = true;
  }

  /** How far down it draws the row now, as a browser would. */
  get y(): number {
    const passed = this.startTime === null ? 0 : now - this.startTime;
    const at =
      Math.min(1, Math.max(0, passed / this.#duration)) * (this.#ys.length - 1);
    const from = this.#ys[Math.floor(at)] ?? 0;
    return from + ((this.#ys[Math.ceil(at)] ?? 0) - from) * (at % 1);
  }
}

function motion(reduced: boolean) {
  vi.stubGlobal("matchMedia", () => ({ matches: reduced }));
}

beforeEach(() => {
  now = 1000;
  vi.spyOn(performance, "now").mockImplementation(() => now);
  Object.defineProperty(document, "timeline", {
    configurable: true,
    value: {
      get currentTime() {
        return now;
      },
    },
  });
  motion(false);
});

/** At the end of a log `content` tall whose scroller keeps whole pixels. */
function log(content = 1000) {
  let height = content;
  let top = 0;
  const scroller = document.createElement("div");
  const list = document.createElement("ol");
  const row = document.createElement("li");
  list.append(row);
  scroller.append(list);
  const clamp = () => Math.max(0, Math.min(top, height - VIEW));
  Object.defineProperties(scroller, {
    clientHeight: { get: () => VIEW },
    scrollHeight: { get: () => Math.max(VIEW, height) },
    scrollTop: {
      get: clamp,
      set: (value: number) => {
        top = Math.round(value);
        top = clamp();
      },
    },
  });
  const glides: Glide[] = [];
  const animate = (
    frames: { transform: string[] },
    options: { duration: number },
  ) => {
    const glide = new Glide(frames, options);
    glides.push(glide);
    return glide;
  };
  Object.assign(list, { animate });
  Object.assign(row, { animate });
  // The last row always shows.
  vi.spyOn(row, "getBoundingClientRect").mockReturnValue(
    new DOMRect(0, 0, 100, VIEW),
  );
  const follower = new EndFollower();
  follower.follow(scroller, list, false);
  const drawn = () => {
    const last = glides.at(-1);
    return last === undefined || last.cancelled ? 0 : last.y;
  };
  return {
    scroller,
    follower,
    glides,
    drawn,
    /** How far up what shows has moved. */
    seen: () => scroller.scrollTop - drawn(),
    grow: (by: number, options?: { shift?: number; pushed?: boolean }) => {
      height += by;
      // As a browser does for good, also once it is taller again.
      top = clamp();
      follower.follow(scroller, list, true, options);
    },
    /** The first frame that shows it starts a glide. */
    frame: () => {
      const last = glides.at(-1);
      if (last !== undefined) last.startTime ??= now;
      now += 1000 / 60;
    },
  };
}

describe("Following the end", () => {
  it("goes to a new end in one motion that more content only lengthens", () => {
    const { scroller, seen, grow, frame } = log();
    const start = seen();
    grow(4 * LINE);
    // The scroller is there; what shows has yet to move.
    expect(scroller.scrollTop).toBe(1000 + 4 * LINE - VIEW);
    expect(seen()).toBeCloseTo(start);

    const steps: number[] = [];
    let last = seen();
    for (let count = 0; count < 60; count += 1) {
      if (count === 6) {
        grow(3 * LINE);
        expect(seen()).toBeCloseTo(last, 0);
      }
      frame();
      steps.push(seen() - last);
      last = seen();
    }
    expect(last).toBeCloseTo(start + 7 * LINE, 1);
    // Never back, never far in one frame, and no change of pace that shows.
    expect(Math.min(...steps)).toBeGreaterThanOrEqual(-0.01);
    expect(Math.max(...steps)).toBeLessThan(LINE);
    const jolts = steps.map((step, at) =>
      Math.abs(step - (steps[at - 1] ?? 0)),
    );
    expect(Math.max(...jolts)).toBeLessThan(LINE / 5);
  });

  it("stays put for a line that goes and comes again", () => {
    const { scroller, seen, grow, frame } = log();
    const start = seen();
    grow(-LINE);
    expect(scroller.scrollTop).toBe(1000 - LINE - VIEW);
    expect(seen()).toBeCloseTo(start);
    frame();
    frame();
    const before = seen();
    grow(LINE);
    expect(seen()).toBeCloseTo(before, 0);
    expect(start - before).toBeLessThan(LINE / 4);
  });

  it("draws a thread shorter than the view where it was, too", () => {
    const { scroller, drawn, grow } = log(200);
    grow(LINE, { shift: -LINE });
    expect(scroller.scrollTop).toBe(0);
    expect(drawn()).toBe(LINE);
  });

  it("sets off faster after a send", () => {
    const [sent, received] = [true, false].map((pushed) => {
      const { seen, grow, frame } = log();
      grow(4 * LINE, { pushed });
      const before = seen();
      frame();
      return seen() - before;
    });
    expect(sent).toBeGreaterThan(2 * (received ?? 0));
  });

  it("leaves a glide alone when nothing came in", () => {
    const { glides, grow, frame } = log();
    grow(LINE);
    frame();
    grow(0);
    expect(glides).toHaveLength(1);
  });

  it.each([
    ["wheel", new WheelEvent("wheel", { deltaY: -100 }), false],
    ["wheel toward the end", new WheelEvent("wheel", { deltaY: 100 }), true],
    ["key", new KeyboardEvent("keydown", { key: "PageUp" }), false],
    ["typing", new KeyboardEvent("keydown", { key: "a" }), true],
  ])("hears of a %s before it moves anything", (_name, event, goesOn) => {
    const { scroller, follower, seen, grow, frame } = log();
    grow(4 * LINE);
    frame();
    frame();
    const before = seen();
    scroller.dispatchEvent(event);
    expect(follower.running).toBe(goesOn);
    expect(follower.turned).toBe(!goesOn);
    // It stays where it was, but for whole pixels.
    expect(Math.abs(seen() - before)).toBeLessThan(1);
  });

  it("takes only input that scrolls the log itself for turning back", () => {
    const { scroller, follower } = log();
    follower.setWriting(true);
    const row = scroller.querySelector("li");
    const box = document.createElement("div");
    row?.append(box);
    const { container } = render(createElement(Textarea), { container: box });
    box.scrollTop = 40;
    const wheel = (deltaY: number, more: WheelEventInit = {}) =>
      new WheelEvent("wheel", { deltaY, bubbles: true, ...more });
    box.dispatchEvent(wheel(-100));
    box.scrollTop = 0;
    container.firstElementChild?.dispatchEvent(
      new KeyboardEvent("keydown", { key: "ArrowUp", bubbles: true }),
    );
    scroller.dispatchEvent(wheel(-100, { ctrlKey: true }));
    scroller.dispatchEvent(wheel(-0.5));
    expect(follower.turned).toBe(false);

    // Up and, before anything moved, down again: no scroll event says so.
    row?.dispatchEvent(wheel(-100));
    expect(follower.turned).toBe(true);
    row?.dispatchEvent(wheel(100));
    expect(follower.turned).toBe(false);
  });

  it("knows a reader who turned back from one who only nudged the log", () => {
    const { follower } = log();
    follower.giveWay(-5);
    expect(follower.turned).toBe(false);
    follower.setWriting(true);
    follower.giveWay(-5);
    expect(follower.turned).toBe(true);
    follower.giveWay(3);
    expect(follower.turned).toBe(false);
  });

  it("is there at once from afar, with reduced motion, and on a hidden page", () => {
    const { scroller, follower, drawn, grow } = log();
    const there = () => {
      expect(scroller.scrollTop).toBe(scroller.scrollHeight - VIEW);
      expect(drawn()).toBe(0);
      expect(follower.running).toBe(false);
    };
    grow(VIEW);
    there();

    motion(true);
    grow(LINE);
    there();

    motion(false);
    vi.spyOn(document, "hidden", "get").mockReturnValue(true);
    grow(LINE);
    there();
  });
});
