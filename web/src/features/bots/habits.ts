import type { Mood } from "./mood";
import { breathe, glance, hops, type Loop, type Moves } from "./motion";

/** How high each temperament jumps; the cool one hardly leaves the ground. */
const SPRING: Readonly<Record<string, number>> = {
  lively: 1.3,
  quirky: 1.15,
  meticulous: 0.9,
  relaxed: 0.85,
  shy: 0.85,
};

/** Squashed once, and swinging until it is still. */
const jelly = (time: number, by: number): Loop => ({
  time,
  keys: [
    [0, {}],
    [0.12, { sx: 1 + by, sy: 1 - by }],
    [0.25, { sx: 1 - by * 0.65, sy: 1 + by * 0.8 }],
    [0.4, { sx: 1 + by * 0.4, sy: 1 - by * 0.4 }],
    [0.57, { sx: 1 - by * 0.15, sy: 1 + by * 0.2 }],
    [0.72, {}],
    [1, {}],
  ],
});

const loop = (time: number, ...keys: Loop["keys"]): Loop => ({
  time,
  keys: [[0, {}], ...keys, [1, {}]],
});

/**
 * What one of this temperament does in a mood. All loops start and end at rest
 * and touch only transform and opacity. A strong accent is followed by a pause.
 */
export function movesOf(mood: Mood, temper: string): Moves {
  const high = SPRING[temper] ?? 1;
  switch (mood) {
    case "idle":
      return {
        squash: breathe(0.981, 1.039, 3650),
        rig: loop(
          5100,
          [0.2, { r: -2.4 }],
          [0.45, { r: 2.6 }],
          [0.68, { r: -0.7 }],
          [0.84, {}],
        ),
      };
    // Leans back, looks up, and stays there for a while.
    case "thinking":
      return {
        squash: breathe(0.981, 1.045, 3900),
        rig: loop(
          4700,
          [0.12, { r: 1.5 }],
          [0.29, { r: -6, y: -1.5 }],
          [0.55, { r: -6, y: -1.5 }],
          [0.7, { r: 2 }],
          [0.87, {}],
        ),
        ...glance(4700, [0.18, -2, -2.2], [0.55, 1.5, -1.6], [0.8, 0, 0]),
      };
    case "working": {
      const cool = temper === "cool";
      const moves = hops(
        2950,
        [
          { at: 260, up: (cool ? 3 : 11) * high, air: 310, r: -4 },
          { at: 780, up: (cool ? 3 : 10) * high, air: 300, r: 4 },
          { at: 1280, up: (cool ? 2 : 8) * high, air: 260, r: -3 },
        ],
        { weight: cool ? 1.3 : 1 },
      );
      return cool ? { ...moves, squash: jelly(2950, 0.085) } : moves;
    }
    // Grows a little and leans over to hear.
    case "asking": {
      const near = { sx: 1.065, sy: 1.065 };
      return {
        squash: loop(
          3900,
          [0.1, { sx: 1.04, sy: 0.96 }],
          [0.26, near],
          [0.58, near],
          [0.72, { sx: 0.98, sy: 1.03 }],
          [0.9, {}],
        ),
        rig: loop(
          3900,
          [0.1, { r: -2 }],
          [0.27, { r: 7, y: -2 }],
          [0.56, { r: 7, y: -2 }],
          [0.72, { r: -2 }],
          [0.9, {}],
        ),
      };
    }
    case "waiting":
      return hops(
        3500,
        [
          { at: 270, up: 12 * high, air: 370, r: -3 },
          { at: 820, up: 6 * high, air: 280, r: 3 },
        ],
        { lean: [1650, 2150, 0.055] },
      );
    case "done":
      return hops(
        1900,
        [
          { at: 280, up: 21, air: 510, r: -6 },
          { at: 1020, up: 5, air: 260, r: 3 },
        ],
        { once: true, weight: 1.1 },
      );
    // Breathes in, lets it all out, and shakes its head.
    case "blocked":
      return {
        squash: loop(
          4400,
          [0.17, { sx: 0.97, sy: 1.075 }],
          [0.25, { sx: 0.97, sy: 1.075 }],
          [0.41, { sx: 1.1, sy: 0.88 }],
          [0.55, { sx: 1.055, sy: 0.93 }],
          [0.69, { sx: 0.98, sy: 1.025 }],
          [0.85, {}],
        ),
        rig: loop(
          4400,
          [0.25, { y: -1 }],
          [0.4, { y: 3, r: -3 }],
          [0.45, { y: 3, r: 4 }],
          [0.5, { y: 3, r: -4 }],
          [0.55, { y: 3, r: 2 }],
          [0.67, { r: -1 }],
          [0.87, {}],
        ),
      };
    // Nods off.
    case "stopped":
      return {
        squash: breathe(0.987, 1.03, 6000),
        rig: loop(
          6000,
          [0.24, { r: 4, y: 1 }],
          [0.48, { r: 7, y: 2 }],
          [0.62, { r: -2, y: -1 }],
          [0.8, { r: 1 }],
        ),
      };
    case "offline":
      return {};
  }
}
