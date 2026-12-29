import type { Mood } from "./mood";

/** Offsets in percent of the figure (a glance in its own units), degrees and factors. */
interface Spot {
  readonly x?: number;
  readonly y?: number;
  readonly r?: number;
  readonly sx?: number;
  readonly sy?: number;
  readonly o?: number;
}
type Key = readonly [at: number, spot: Spot, easing?: string | undefined];
export interface Loop {
  readonly keys: readonly Key[];
  readonly time: number;
  readonly once?: boolean;
}
export type Moves = Readonly<
  Partial<Record<"rig" | "squash" | "drift" | "gaze", Loop>>
>;

const EASE = "cubic-bezier(.45,0,.55,1)";
/**
 * Leaving the ground slows down to the top, falling speeds up from it: a
 * thrown thing's curves.
 */
const UP = "cubic-bezier(.33,.67,.67,1)";
const DOWN = "cubic-bezier(.33,0,.67,.33)";

export const breathe = (sx: number, sy: number, time: number): Loop => ({
  keys: [
    [0, {}],
    [0.45, { sx, sy }],
    [1, {}],
  ],
  time,
});

/** Looks at each place for a while and gets there quickly, as eyes do. */
export function glance(
  time: number,
  ...places: readonly (readonly [at: number, x: number, y: number])[]
): Moves {
  const trail = (by: number, lag: number): Loop => {
    const keys: Key[] = [[0, {}]];
    let last: Spot = {};
    for (const [at, x, y] of places) {
      keys.push([at + lag, last]);
      last = { x: x * by, y: y * by };
      keys.push([Math.min(0.985, at + 0.045 + lag), last]);
    }
    keys.push([0.99, last], [1, {}]);
    return { keys, time };
  };
  return { gaze: trail(1, 0), drift: trail(0.9, 0.01) };
}

/**
 * One jump: when it leaves the ground, how high, how long in the air, and how
 * far it is turned up there.
 */
interface Hop {
  readonly at: number;
  readonly up: number;
  readonly air: number;
  readonly r?: number;
}

/**
 * Jumps with weight: a crouch before, a stretch on the way, a squash where it
 * lands, a small settle. All times are milliseconds within `time`; what is
 * left after the last one is rest. `lean` comes closer for a while.
 */
export function hops(
  time: number,
  list: readonly Hop[],
  {
    once = false,
    weight = 1,
    turns = [],
    lean,
  }: {
    readonly once?: boolean;
    readonly weight?: number;
    readonly turns?: readonly (readonly [at: number, r: number])[];
    readonly lean?: readonly [from: number, to: number, by: number];
  } = {},
): Moves {
  const rig: Key[] = [];
  const squash: Key[] = [];
  const flat = (by: number): Spot => ({ sx: 1 + by * 0.1, sy: 1 - by * 0.15 });
  const long = (by: number): Spot => ({ sx: 1 - by * 0.07, sy: 1 + by * 0.1 });
  let carried = 0;
  list.forEach(({ at, up, air, r = 0 }, index) => {
    const force = weight * Math.min(1.2, 0.35 + up / 20);
    const last = list[index - 1];
    const next = list[index + 1];
    const end = at + air;
    // A hop right after another starts from the squash of that one.
    if (!last || at - last.at - last.air > 230) {
      squash.push([Math.max(0, at - 230), {}], [at - 80, flat(force)]);
    }
    rig.push([at, { r: carried }, UP], [at + air / 2, { y: -up, r }, DOWN]);
    carried = r * 0.35;
    rig.push([end, { r: carried }]);
    squash.push(
      [at + 30, long(force)],
      [at + air * 0.5, long(force * 0.15)],
      [end - 25, long(force * 0.6)],
      [end + 60, flat(force * 1.12)],
    );
    if (!next || next.at - end > 230) {
      squash.push([end + 190, long(force * 0.35)], [end + 320, {}]);
      rig.push([end + 240, {}]);
      carried = 0;
    }
  });
  for (const [at, r] of turns) rig.push([at, { r }]);
  if (lean) {
    const [from, to, by] = lean;
    const near = { sx: 1 + by, sy: 1 + by };
    squash.push([from - 180, {}], [from, near], [to, near], [to + 220, {}]);
  }
  const loop = (keys: Key[]): Loop => ({
    time,
    once,
    keys: [
      [0, {}],
      ...keys
        .sort((a, b) => a[0] - b[0])
        .map(([at, ...rest]): Key => [at / time, ...rest]),
      [1, {}],
    ],
  });
  return { rig: loop(rig), squash: loop(squash) };
}

/** A quick turn that goes a little too far, holds, and comes back. */
const tilt = (time: number, r: number, hold: number): Loop => ({
  time,
  keys: [
    [0, {}],
    [500 / time, {}],
    [620 / time, { r: -r * 0.3 }],
    [800 / time, { r: r * 1.35 }],
    [960 / time, { r: r * 0.9 }],
    [1080 / time, { r }],
    [(1080 + hold) / time, { r }],
    [(1380 + hold) / time, {}],
    [1, {}],
  ],
});

/**
 * What everyone does. All loops start and end at rest and touch only
 * transform and opacity. A strong accent is followed by a pause.
 */
export const MOVES: Readonly<Record<Mood, Moves>> = {
  idle: { squash: breathe(0.988, 1.028, 3800) },
  thinking: {
    squash: breathe(0.993, 1.018, 4200),
    rig: {
      keys: [
        [0, {}],
        [0.3, { r: -3.4 }],
        [0.7, { r: 2 }],
        [1, {}],
      ],
      time: 6200,
    },
    ...glance(5200, [0.28, -2.7, -0.2], [0.66, -1, 0.3], [0.92, 0, 0]),
  },
  working: hops(3200, [
    { at: 260, up: 7, air: 330 },
    { at: 720, up: 7, air: 330 },
    { at: 1180, up: 7, air: 330 },
  ]),
  asking: { squash: breathe(0.99, 1.022, 4400), rig: tilt(4400, 5, 1100) },
  waiting: hops(
    3800,
    [
      { at: 300, up: 10, air: 370 },
      { at: 820, up: 5, air: 260 },
    ],
    { lean: [1620, 2500, 0.05] },
  ),
  // Breathes in, and lets it all out.
  blocked: {
    squash: {
      keys: [
        [0, {}],
        [0.22, { sx: 0.985, sy: 1.04 }],
        [0.3, { sx: 0.985, sy: 1.045 }],
        [0.42, { sx: 1.045, sy: 0.93 }],
        [0.62, { sx: 1.035, sy: 0.945 }],
        [0.85, {}],
        [1, {}],
      ],
      time: 5200,
    },
    rig: {
      keys: [
        [0, {}],
        [0.3, { r: 1 }],
        [0.44, { r: -2.5 }],
        [0.64, { r: -2 }],
        [0.88, {}],
        [1, {}],
      ],
      time: 5200,
    },
  },
  done: hops(
    1500,
    [
      { at: 260, up: 17, air: 480 },
      { at: 850, up: 5, air: 260 },
    ],
    { once: true },
  ),
  stopped: { squash: breathe(0.998, 1.007, 7600) },
  offline: {},
};

/**
 * The keyframes of a loop. `amp` is how far it goes, `unit` what an offset is
 * counted in, `turn` how much of its turning is left.
 */
export function frames(
  { keys }: Loop,
  amp: number,
  unit: "%" | "px",
  turn: number,
): Keyframe[] {
  const by = (value: number) => String(Math.round(value * amp * 1000) / 1000);
  const scale = (value: number) =>
    String(Math.round((1 + (value - 1) * amp) * 1000) / 1000);
  return keys.map(
    ([offset, { x = 0, y = 0, r = 0, sx = 1, sy = 1, o = 1 }, easing]) => ({
      offset,
      easing: easing ?? EASE,
      opacity: 1 + (o - 1) * Math.min(1, amp),
      transform: `translate(${by(x)}${unit},${by(y)}${unit}) rotate(${by(r * turn)}deg) scale(${scale(sx)},${scale(sy)})`,
    }),
  );
}

/** The shadow shrinks and pales as the figure rises. */
export const under = (loop: Loop): Loop => ({
  ...loop,
  keys: loop.keys.map(([at, { y = 0 }, easing]) => {
    const size = 1 + y * 0.022;
    return [
      at,
      { sx: size, sy: size, o: Math.max(0.25, 1 + y * 0.036) },
      easing,
    ];
  }),
});

/** A hat follows a moment later, and hangs in the air a little longer. */
export const after = (loop: Loop): Loop => ({
  ...loop,
  keys: loop.keys.map(([at, { y = 0, r = 0 }, easing]) => [
    at === 0 || at === 1 ? at : Math.min(0.99, at + 45 / loop.time),
    { y: y * 0.07, r: r * 0.2 },
    easing,
  ]),
});
