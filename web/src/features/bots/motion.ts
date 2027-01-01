/** Offsets in percent of the figure (a glance in its own units), degrees and factors. */
interface Spot {
  readonly x?: number;
  readonly y?: number;
  readonly r?: number;
  readonly sx?: number;
  readonly sy?: number;
  readonly o?: number;
}
type Key = readonly [at: number, spot: Spot, curve?: Curve | undefined];
export interface Loop {
  readonly keys: readonly Key[];
  readonly time: number;
  readonly once?: boolean;
}
export type Moves = Readonly<
  Partial<Record<"rig" | "squash" | "drift" | "gaze", Loop>>
>;

/** How one key turns into the next: for the browser, and to work it out here. */
interface Curve {
  readonly css: string;
  readonly at: (time: number) => number;
}

/** The `cubic-bezier()` of CSS. */
function curve(x1: number, y1: number, x2: number, y2: number): Curve {
  const on = (a: number, b: number, t: number) =>
    ((1 - 3 * b + 3 * a) * t + 3 * b - 6 * a) * t * t + 3 * a * t;
  return {
    css: `cubic-bezier(${[x1, y1, x2, y2].join()})`,
    at(time) {
      let [least, most] = [0, 1];
      // Halved to a 4000th, far below what shows.
      for (let step = 0; step < 12; step++) {
        const half = (least + most) / 2;
        if (on(x1, x2, half) < time) least = half;
        else most = half;
      }
      return on(y1, y2, (least + most) / 2);
    },
  };
}

const EASE = curve(0.45, 0, 0.55, 1);
/**
 * Leaving the ground slows down to the top, falling speeds up from it: a
 * thrown thing's curves.
 */
const UP = curve(0.33, 0.67, 0.67, 1);
const DOWN = curve(0.33, 0, 0.67, 0.33);

/** One deep breath, which swings on a little as jelly would. */
export const breathe = (sx: number, sy: number, time: number): Loop => ({
  keys: [
    [0, {}],
    [0.36, { sx: 1 + (sx - 1) * 2, sy: 1 + (sy - 1) * 1.7 }],
    [0.58, { sx: 1 - (sx - 1) * 1.5, sy: 1 - (sy - 1) * 1.1 }],
    [0.74, { sx: 1 + (sx - 1) * 0.7, sy: 1 + (sy - 1) * 0.5 }],
    [0.87, { sx: 1 - (sx - 1) * 0.3, sy: 1 - (sy - 1) * 0.2 }],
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
 * lands, and a swing that dies away. All times are milliseconds within `time`; what is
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
  const flat = (by: number): Spot => ({ sx: 1 + by * 0.14, sy: 1 - by * 0.19 });
  const long = (by: number): Spot => ({ sx: 1 - by * 0.11, sy: 1 + by * 0.15 });
  let carried = 0;
  list.forEach(({ at, up: height, air, r = 0 }, index) => {
    const up = height * 1.15;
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
      // It swings on for as long as there is time before what follows.
      const until = Math.min(
        time,
        next ? next.at - 230 : time,
        lean ? lean[0] - 180 : time,
      );
      const by = Math.min(1, (until - end - 60) / 520);
      squash.push(
        [end + 60 + 130 * by, long(force * 0.7)],
        [end + 60 + 250 * by, flat(force * 0.42)],
        [end + 60 + 360 * by, long(force * 0.2)],
        [end + 60 + 510 * by, {}],
      );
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

/** Where a part is, with nothing left out. */
export type Place = Required<Spot>;

export const REST: Place = { x: 0, y: 0, r: 0, sx: 1, sy: 1, o: 1 };

/** How far a loop goes, and how much of its turning is left. */
export interface Measure {
  readonly amp: number;
  readonly turn: number;
}

function measured(
  { x = 0, y = 0, r = 0, sx = 1, sy = 1, o = 1 }: Spot,
  { amp, turn }: Measure,
): Place {
  return {
    x: x * amp,
    y: y * amp,
    r: r * amp * turn,
    sx: 1 + (sx - 1) * amp,
    sy: 1 + (sy - 1) * amp,
    o: 1 + (o - 1) * Math.min(1, amp),
  };
}

/** `by` of the way from one place to another. */
export function placeBetween(from: Place, to: Place, by: number): Place {
  const part = (key: keyof Place) => from[key] + (to[key] - from[key]) * by;
  return {
    x: part("x"),
    y: part("y"),
    r: part("r"),
    sx: part("sx"),
    sy: part("sy"),
    o: part("o"),
  };
}

/** Where a loop is at `at`, from 0 to 1, of its time. */
export function placeIn({ keys }: Loop, at: number, measure: Measure): Place {
  const next = keys.findIndex(([offset]) => offset > at);
  const [start, from, by = EASE] = keys[next < 0 ? 0 : next - 1] ?? [0, {}];
  const [end, to] = keys[Math.max(0, next)] ?? [1, {}];
  if (from === to || end <= start) return measured(from, measure);
  return placeBetween(
    measured(from, measure),
    measured(to, measure),
    by.at((at - start) / (end - start)),
  );
}

const short = (value: number) => String(Math.round(value * 1000) / 1000);

/** A place as a transform, with `unit` what an offset is counted in. */
export const transformOf = (
  { x, y, r, sx, sy }: Place,
  unit: "%" | "px" = "%",
): string =>
  `translate(${short(x)}${unit},${short(y)}${unit}) rotate(${short(r)}deg) scale(${short(sx)},${short(sy)})`;

/**
 * Far less than shows. Each time a layer comes to stand exactly as it is
 * painted, or no longer does, Chrome sorts all layers of the page anew.
 */
const OFF = 0.001;

/** The same as the two halves that one element can play apart. */
export const moveOf = ({ x, y, r }: Place) => ({
  translate: `${short(x + OFF)}% ${short(y + OFF)}%`,
  rotate: `${short(r + OFF)}deg`,
});
export const scaleOf = ({ sx, sy }: Place) => ({
  scale: `${short(sx + OFF)} ${short(sy + OFF)}`,
});

/** The keyframes of a loop, each place as `style` has it. */
export const frames = (
  { keys }: Loop,
  measure: Measure,
  style: (place: Place) => Keyframe,
): Keyframe[] =>
  keys.map(([offset, spot, { css } = EASE]) => ({
    offset,
    easing: css,
    ...style(measured(spot, measure)),
  }));

/** The shadow shrinks and pales as the figure rises. */
export const under = (loop: Loop): Loop => ({
  ...loop,
  keys: loop.keys.map(([at, { y = 0 }, by]) => {
    const size = 1 + y * 0.022;
    return [at, { sx: size, sy: size, o: Math.max(0.25, 1 + y * 0.036) }, by];
  }),
});

/** A hat follows a moment later, and hangs in the air a little longer. */
export const after = (loop: Loop): Loop => ({
  ...loop,
  keys: loop.keys.map(([at, { y = 0, r = 0 }, by]) => [
    at === 0 || at === 1 ? at : Math.min(0.99, at + 45 / loop.time),
    { y: y * 0.07, r: r * 0.2 },
    by,
  ]),
});
