import type { Detail } from "./body";

/** What a figure does now and then of its own accord, on top of its mood. */
export type Gesture =
  "peek" | "hop" | "tilt" | "wiggle" | "stretch" | "double" | "check" | "sway";

/** What suits each temperament. */
export const GESTURES: Readonly<Record<string, readonly Gesture[]>> = {
  relaxed: ["stretch", "sway", "tilt"],
  lively: ["hop", "double", "sway", "wiggle"],
  meticulous: ["check", "peek", "stretch"],
  shy: ["peek", "tilt", "check"],
  cool: ["tilt", "check", "sway"],
  quirky: ["wiggle", "tilt", "double", "sway"],
};

/**
 * How much of a gesture a size takes. A small figure squashes as far as a
 * large one, or nothing would show; only what leaves its box is held back.
 */
export interface Reach {
  readonly travel: number;
  readonly turn: number;
  readonly grow: number;
  readonly squash: number;
}

export function reachOf(detail: Detail): Reach {
  if (detail === "high") return { travel: 1, turn: 1, grow: 1, squash: 1 };
  const by = detail === "low" ? 0.65 : 1;
  return { travel: 0.6 * by, turn: 0.5, grow: 0.4 * by, squash: 0.95 };
}

/** Half of it, for a mood that already jumps and squashes. */
export const halved = ({ travel, turn, grow, squash }: Reach): Reach => ({
  travel: travel / 2,
  turn: turn / 2,
  grow: grow / 2,
  squash: squash / 2,
});

/** Percent of the figure, degrees, and factors. */
export type Bend = readonly [
  x?: number,
  y?: number,
  r?: number,
  sx?: number,
  sy?: number,
];

/** Not bent at all. */
export const REST: Bend = [];

const short = (value: number) => String(Math.round(value * 1000) / 1000);

export function bent(
  { travel, turn, grow, squash }: Reach,
  [x = 0, y = 0, r = 0, sx = 1, sy = 1]: Bend,
): string {
  const by = sy > 1 ? grow : squash;
  return `translate(${short(x * travel)}%,${short(y * travel)}%) rotate(${short(r * turn)}deg) scale(${short(1 + (sx - 1) * by)},${short(1 + (sy - 1) * by)})`;
}

const BENDS: Readonly<Record<Gesture, readonly Bend[]>> = {
  hop: [
    [0, 2, -2, 1.12, 0.84],
    [0, -14, 4, 0.9, 1.14],
    [0, 0, 1, 1.15, 0.82],
    [0, -1, -1, 0.96, 1.05],
  ],
  double: [
    [0, 1, 0, 1.1, 0.85],
    [0, -10, -4, 0.91, 1.12],
    [0, 0, 1, 1.13, 0.85],
    [0, -6, 4, 0.94, 1.08],
    [0, 0, -1, 1.08, 0.92],
  ],
  stretch: [
    [0, 1, -2, 1.08, 0.93],
    [0, -2, -5, 0.9, 1.16],
    [0, -2, 3, 0.91, 1.14],
    [0, 0, 1, 1.06, 0.94],
  ],
  peek: [
    [-1, 0, -2],
    [4, -1, 6],
    [4, -1, 6],
    [-1, 0, -2],
  ],
  check: [
    [-2, 0, -5],
    [-2, 0, -5],
    [2, -1, 5],
    [2, -1, 5],
    [0, 0, -1],
  ],
  tilt: [
    [0, 1, -3, 1.04, 0.96],
    [0, -1, 11, 0.96, 1.06],
    [0, -1, 9],
    [0, 0, -3],
    [0, 0, 1],
  ],
  wiggle: [
    [0, 1, -6, 1.1, 0.9],
    [0, -1, 7, 0.94, 1.08],
    [0, 0, -5, 1.06, 0.95],
    [0, 0, 3],
    [0, 0, -1],
  ],
  sway: [
    [-2, 1, -7, 1.06, 0.94],
    [2, -3, 9, 0.96, 1.07],
    [-1, 0, -5],
    [0, 0, 2],
  ],
};

/** A gesture as keyframes, from rest and back to it. */
export const keysOf = (gesture: Gesture, reach: Reach): Keyframe[] =>
  [REST, ...BENDS[gesture], REST].map((bend) => ({
    transform: bent(reach, bend),
    easing: "cubic-bezier(.35,0,.25,1)",
  }));
