import type { Mood } from "./mood";

/**
 * One eye is one soft shape around a spine: half its width, how far it reaches
 * above and below, how the spine arches (up is positive), how full its ends
 * are (1 an oval, near 0 a capsule), and how much lower its outer end is.
 */
export interface Eye {
  w: number;
  up: number;
  down: number;
  arc: number;
  full: number;
  tilt: number;
}

/** All of a face but its eyes. */
export interface Rest {
  /** From the middle to an eye. */
  gap: number;
  /** Gaze: how far the eyes slide over the face. */
  gx: number;
  gy: number;
  /** Brows: how much of each shows, height, and lift of the inner ends. */
  brow0: number;
  brow1: number;
  browY: number;
  browA: number;
  /**
   * Mouth: how far its upper edge is below the eyes' line, half width,
   * roundness of its corners, both lips, and lift of its right end.
   */
  drop: number;
  mw: number;
  ma: number;
  mt: number;
  mb: number;
  smirk: number;
  /** How far the middle of the lips is pulled up, as a cat's is. */
  cat: number;
  cheek: number;
}

/** Every number of an expression. All blend, so any mood can turn into any other. */
export interface Pose {
  readonly left: Eye;
  readonly right: Eye;
  readonly rest: Rest;
}

/** What the whole pastry does. */
export interface Stance {
  /** Turn of the head: the face slides over the body. `tilt` turns the face alone. */
  readonly tx: number;
  readonly ty: number;
  readonly rot: number;
  readonly tilt: number;
  readonly dy: number;
  readonly sx: number;
  readonly sy: number;
}

/** 1 for an open eye, 0 for a line. */
export const openness = ({ up, down }: Pick<Eye, "up" | "down">) =>
  Math.min(1, Math.max(0, (up + down - 1.7) / 1.6));

/** How large eyes are against the numbers below. */
export const EYE_SIZE = 0.88;

const eye = (
  w: number,
  up: number,
  down = up,
  arc = 0,
  full = 1,
  tilt = 0,
): Eye => {
  // A line gets shorter but no thinner.
  const by = 1 - (1 - EYE_SIZE) * openness({ up, down });
  return {
    w: w * EYE_SIZE,
    up: up * by,
    down: down * by,
    arc: arc * 0.93,
    full,
    tilt,
  };
};

const both = (own: Eye): readonly [left: Eye, right: Eye] => [own, own];

const rest = (own: Partial<Rest>): Rest => ({
  gap: 7.35,
  drop: 4.95,
  gx: 0,
  gy: 0,
  brow0: 0,
  brow1: 0,
  browY: -5.4,
  browA: 0,
  mw: 1.75,
  ma: 0.55,
  mt: 1.35,
  mb: 1.35,
  smirk: 0,
  cat: 0,
  cheek: 0.6,
  ...own,
});

const stance = (own: Partial<Stance>): Stance => ({
  tx: 0,
  ty: 0,
  rot: 0,
  tilt: 0,
  dy: 0,
  sx: 1,
  sy: 1,
  ...own,
});

/** What makes a mood that mood, whoever is in it. */
export const POSES: Readonly<
  Record<
    Mood,
    {
      readonly eyes: readonly [left: Eye, right: Eye];
      readonly rest: Rest;
      readonly stance: Stance;
    }
  >
> = {
  idle: { eyes: both(eye(1.95, 2.6)), rest: rest({}), stance: stance({}) },
  thinking: {
    eyes: both(eye(1.9, 2.3)),
    rest: rest({
      gx: 1.2,
      gy: -1.5,
      brow1: 1,
      browY: -5.2,
      mw: 0.9,
      ma: 1,
      mt: -0.85,
      mb: 0.85,
      cheek: 0.45,
    }),
    stance: stance({ tx: 0.9, ty: -0.6, rot: 2, tilt: 2 }),
  },
  working: {
    eyes: both(eye(2.05, 1.75, 2.25, 0, 0.95, -5)),
    // Both eyes a little closer, on something near and low.
    rest: rest({
      gap: 6.65,
      gy: 1.5,
      mw: 1.15,
      ma: 0.6,
      mt: 0.3,
      mb: 0.3,
      cheek: 0.5,
    }),
    stance: stance({ ty: 1.2, sx: 1.03, sy: 0.96 }),
  },
  asking: {
    eyes: [eye(1.95, 2.6), eye(2, 2.8)],
    rest: rest({ brow1: 1, browY: -5.9, mw: 1.65, ma: 1, mt: -2.3, mb: 2.3 }),
    stance: stance({ tx: 0.4, rot: 6, tilt: 4 }),
  },
  waiting: {
    eyes: both(eye(2.3, 2.95)),
    rest: rest({
      brow0: 1,
      brow1: 1,
      browY: -6.1,
      browA: 6,
      ma: 0.75,
      mt: 0.2,
      mb: 3.3,
      cheek: 0.9,
    }),
    stance: stance({ ty: -0.6, sx: 1.025, sy: 1.025 }),
  },
  blocked: {
    eyes: both(eye(2.2, 1.3, 1.95, 0.55, 0.88, 22)),
    rest: rest({
      gy: 0.5,
      brow0: 1,
      brow1: 1,
      browY: -4.7,
      browA: 27,
      mw: 2.05,
      mt: -2.4,
      mb: -2.4,
      cheek: 0.35,
    }),
    stance: stance({ ty: 2.2, rot: -4, dy: 0.4, sx: 1.055, sy: 0.905 }),
  },
  done: {
    eyes: both(eye(2.9, 0.84, 0.84, 2.9, 0.42)),
    rest: rest({ mw: 2.85, ma: 0.78, mt: 0.5, mb: 5.2, cheek: 1 }),
    stance: stance({ ty: -0.8 }),
  },
  stopped: {
    eyes: both(eye(2.4, 0.42, 1.25, -0.6, 0.72, 8)),
    rest: rest({ gy: 0.4, mw: 0.95, mt: 0.35, mb: 0.35, cheek: 0.4 }),
    stance: stance({ ty: 0.9, rot: -2, sx: 1.02, sy: 0.965 }),
  },
  offline: {
    eyes: both(eye(2.5, 0.65, 0.65, -1.4, 0.42)),
    rest: rest({ gy: 0.8, mw: 1.1, mt: 0.5, mb: 0.5, cheek: 0 }),
    stance: stance({ ty: 1.4, sx: 1.02, sy: 0.96 }),
  },
};

function between<T extends { readonly [K in keyof T]: number }>(
  from: T,
  to: T,
  by: number,
): T {
  const made = { ...to };
  for (const key in to) {
    made[key] = (from[key] + (to[key] - from[key]) * by) as T[typeof key];
  }
  return made;
}

/** An eye on its way to another shape. */
export const eyeBetween = (from: Eye, to: Eye, by: number): Eye =>
  between(from, to, by);

/** All but the eyes on its way to another expression. */
export const restBetween = (from: Rest, to: Rest, by: number): Rest =>
  between(from, to, by);

/** An eye closed `by` so much, as in a blink. */
export const closed = (eye: Eye, by: number): Eye =>
  eyeBetween(
    eye,
    {
      w: Math.max(eye.w, 2) * 1.08,
      up: 0.6,
      down: 0.6,
      arc: -0.55,
      full: 0.42,
      tilt: eye.tilt * 0.4,
    },
    by,
  );
