import { HABITS } from "./habits";
import type { Mood } from "./mood";
import type { Moves } from "./motion";
import {
  openness,
  POSES,
  type Eye,
  type Pose,
  type Rest,
  type Stance,
} from "./poses";
import type { Shape } from "./shapes";

/** Changes of an eye: factors on its size, additions to its arch and slant. */
interface Cut {
  readonly w?: number;
  readonly up?: number;
  readonly down?: number;
  readonly arc?: number;
  readonly tilt?: number;
}

/** A character: the cut and place of its eyes, how it says each mood, and how it moves. */
export interface Temper {
  readonly id: string;
  /** Added to the gap between the eyes. */
  readonly gap: number;
  readonly eyes: Cut;
  /** The right eye's size against the left one's. */
  readonly odd?: number;
  /** Factor on the width of the mouth, and how much lower it is. */
  readonly mouth: number;
  readonly drop: number;
  readonly cheek: number;
  readonly stance: Partial<Stance>;
  readonly moods: Readonly<
    Partial<
      Record<
        Mood,
        Partial<Rest> & {
          readonly eyes?: Cut;
          readonly wink?: boolean;
          readonly stance?: Partial<Stance>;
        }
      >
    >
  >;
  readonly tempo: number;
  readonly amp: number;
  /** Factors on how often and how fast, and the chance of a second one or of one eye alone. */
  readonly blink: {
    readonly every: number;
    readonly speed: number;
    readonly twice: number;
    readonly solo?: number;
  };
}

/** A name gives one by its place here, so the order stays. */
export const TEMPERS: readonly Temper[] = [
  {
    id: "relaxed",
    gap: 0.55,
    eyes: { w: 1.2, up: 0.72, down: 0.8, tilt: 4 },
    mouth: 1.35,
    drop: 0.1,
    cheek: 1,
    stance: { ty: 0.7, sx: 1.02, sy: 0.98 },
    moods: {
      idle: { mt: 1.2, mb: 1.2 },
      working: { eyes: { w: 1.12, up: 0.95, down: 0.92, tilt: 3 } },
      waiting: { eyes: { w: 1.12, up: 0.75, down: 0.88 }, mw: 1.45, mb: 2.4 },
      done: { eyes: { arc: -0.4 }, mt: 1.7, mb: 4 },
      blocked: { mt: -1.8, mb: -1.8, browA: 20 },
    },
    tempo: 0.62,
    amp: 0.8,
    blink: { every: 1.3, speed: 0.45, twice: 0 },
  },
  {
    id: "lively",
    gap: 0.3,
    eyes: { w: 1.15, up: 1.1, down: 1.1 },
    mouth: 1.3,
    drop: 0.3,
    cheek: 1.15,
    stance: { ty: -0.9 },
    moods: {
      idle: {
        mw: 1.95,
        ma: 0.6,
        mt: 2.5,
        mb: 2.5,
        stance: { rot: 2.5, tilt: 1.5 },
      },
      thinking: { gy: -1.5 },
      working: { mw: 1.2, mt: 0.45, mb: 0.45 },
      waiting: { mw: 1.85, mb: 4 },
      blocked: { mw: 1.75, ma: 0.85, mt: -3.8, mb: -0.5 },
      done: { eyes: { arc: 0.4 }, mw: 2.75, mb: 6.4 },
    },
    tempo: 1.32,
    amp: 1.4,
    blink: { every: 0.6, speed: 1.35, twice: 0.3 },
  },
  {
    id: "meticulous",
    gap: -0.8,
    eyes: { w: 0.88, up: 0.87, down: 0.87 },
    mouth: 0.78,
    drop: -0.25,
    cheek: 0.5,
    stance: {},
    moods: {
      idle: { mt: 0.5, mb: 0.5 },
      working: {
        eyes: { w: 0.88, up: 0.85, down: 0.8, tilt: -2 },
        mt: 0.1,
        mb: 0.1,
      },
      waiting: { mb: 2.5 },
      blocked: { mt: -1.8, mb: -1.8, browA: 20 },
      done: { eyes: { w: 0.88, arc: -0.3 }, ma: 0.55, mt: 2.6, mb: 3.4 },
    },
    tempo: 1.15,
    amp: 0.5,
    blink: { every: 0.9, speed: 1.2, twice: 0 },
  },
  {
    id: "shy",
    gap: -0.55,
    eyes: { w: 0.95, up: 1.04, down: 1.04, tilt: 8 },
    mouth: 0.68,
    drop: 0,
    cheek: 1.6,
    stance: { ty: 1.3, rot: -3.5, sx: 0.97, sy: 0.96 },
    moods: {
      idle: { gx: -1, gy: 0.8, mt: 1, mb: 1, stance: { tx: -0.8, tilt: -2.5 } },
      thinking: { gy: -0.8 },
      working: { gy: 1.1 },
      asking: { gx: -0.7 },
      waiting: { mt: 0.8, mb: 1.8, browA: 14 },
      blocked: { gx: -1, gy: 1.2 },
      done: {
        eyes: { w: 0.92, arc: -0.3, tilt: 7 },
        mb: 3.8,
        stance: { tilt: -4 },
      },
      stopped: { gx: -0.7 },
    },
    tempo: 0.88,
    amp: 0.62,
    blink: { every: 0.8, speed: 1.1, twice: 0.55 },
  },
  {
    id: "cool",
    gap: 0.25,
    eyes: { w: 1.16, up: 0.36, down: 0.74, tilt: -7 },
    mouth: 1,
    drop: 0,
    cheek: 0,
    stance: { rot: -1.5 },
    moods: {
      idle: { mt: 0.9, mb: 0.9, smirk: 0.55 },
      thinking: { gx: 1.4, gy: -0.7 },
      working: { eyes: { w: 1.12, up: 0.78, down: 0.84, tilt: -2 } },
      asking: {
        eyes: { w: 1.08, up: 0.6, down: 0.85, tilt: -5 },
        mw: 1.05,
        mt: -1.4,
        mb: 1.4,
      },
      waiting: {
        eyes: { w: 1.12, up: 0.42, down: 0.78, tilt: -4 },
        mt: 0.6,
        mb: 2.1,
        smirk: 0.5,
        brow0: 0,
      },
      blocked: {
        gx: -1.5,
        gy: 0.3,
        mt: -1.6,
        mb: -1.6,
        smirk: -0.4,
        browA: 16,
      },
      // A wink and half a smile are as far as it goes.
      done: {
        wink: true,
        eyes: { arc: -0.4 },
        mw: 2.3,
        ma: 0.65,
        mt: 1.4,
        mb: 2.6,
        smirk: 1.1,
      },
    },
    tempo: 0.8,
    amp: 0.55,
    blink: { every: 1.7, speed: 0.75, twice: 0 },
  },
  {
    id: "quirky",
    gap: 0.2,
    eyes: { w: 1.06, up: 1.04, down: 1.04 },
    odd: 0.92,
    mouth: 1.12,
    drop: 0.1,
    cheek: 1,
    stance: { rot: 3.5, tilt: 1.5 },
    moods: {
      // Its mind is elsewhere, and its mouth is a cat's.
      idle: {
        gx: 0.9,
        gy: -0.7,
        mw: 2.2,
        ma: 0.7,
        mt: 1.3,
        mb: 1.3,
        cat: 0.95,
      },
      thinking: { gx: -0.5, gy: -1.4, stance: { rot: 2.5, tilt: 1 } },
      working: { mw: 1.8, ma: 0.7, mt: 0.9, mb: 0.9, cat: 0.75 },
      waiting: { mw: 2.2, ma: 0.7, mt: 1.4, mb: 1.8, cat: 1 },
      blocked: { mt: -2, mb: -2, smirk: -0.4 },
      done: { smirk: 0.5, stance: { rot: -4, tilt: -2.5 } },
      // Dozes off one eye at a time.
      stopped: { wink: true },
    },
    tempo: 1.05,
    amp: 1.1,
    blink: { every: 0.85, speed: 1, twice: 0.15, solo: 0.55 },
  },
];

function cut(
  eye: Eye,
  { w = 1, up = 1, down = 1, arc = 0, tilt = 0 }: Cut,
  size: number,
): Eye {
  // A line keeps its weight; only its length and arch are its owner's.
  const open = openness(eye);
  const factor = (own: number) => 1 + (own * size - 1) * open;
  return {
    ...eye,
    w: eye.w * w * (1 + (size - 1) * 0.8),
    up: Math.max(0.42, eye.up * factor(up)),
    down: Math.max(0.6, eye.down * factor(down)),
    arc: eye.arc + (eye.arc < 0 ? -arc : arc),
    tilt: eye.tilt + tilt * (eye.arc > 1.5 ? 0.6 : 1),
  };
}

function within(
  x: number,
  y: number,
  most: number,
): readonly [x: number, y: number] {
  const by = Math.min(1, most / Math.max(0.001, Math.hypot(x, y)));
  return [x * by, y * by];
}

const limit = (value: number, most: number) =>
  Math.max(-most, Math.min(most, value));

/** All eyes are drawn a touch smaller on dough. */
const ON_DOUGH = 0.98;

/** The eyes of a mood as this character has them. */
function eyes(temper: Temper, mood: Mood): readonly [left: Eye, right: Eye] {
  const { eyes: own, wink = false } = temper.moods[mood] ?? {};
  const [left, right] = POSES[mood].eyes;
  // What suits its open eyes would only bend a line out of shape.
  const shape =
    own ??
    (openness(left) === 0
      ? {
          w: 1 + ((temper.eyes.w ?? 1) - 1) * 0.6,
          tilt: (temper.eyes.tilt ?? 0) * 0.5,
        }
      : temper.eyes);
  if (!wink) {
    return [
      cut(left, shape, ON_DOUGH),
      cut(right, shape, ON_DOUGH * (temper.odd ?? 1)),
    ];
  }
  const [awake, closed] =
    mood === "done"
      ? [POSES.idle.eyes[0], right]
      : [left, POSES.offline.eyes[1]];
  return [cut(awake, temper.eyes, ON_DOUGH), cut(closed, shape, ON_DOUGH)];
}

/** The expression of a mood as this character has it, on a pastry of this shape. */
export function poseOf(temper: Temper, mood: Mood, shape: Shape): Pose {
  const own = temper.moods[mood] ?? {};
  const rest: Rest = { ...POSES[mood].rest };
  for (const key in rest) {
    const part = key as keyof Rest;
    rest[part] = own[part] ?? rest[part];
  }
  rest.gap = (rest.gap + temper.gap) * shape.gap;
  rest.drop = (rest.drop + temper.drop) * shape.drop;
  rest.browY *= shape.drop;
  if (rest.ma === 1) {
    // A round mouth stays round.
    const by = Math.sqrt(temper.mouth);
    rest.mw *= by;
    rest.mt *= by;
    rest.mb *= by;
  } else {
    rest.mw *= temper.mouth;
  }
  for (const part of ["mw", "mt", "mb", "smirk", "cat"] as const) {
    rest[part] *= shape.mouth;
  }
  [rest.gx, rest.gy] = within(rest.gx, rest.gy, 1.6);
  rest.cheek = Math.min(1, rest.cheek * temper.cheek);
  const [left, right] = eyes(temper, mood);
  // The eye that turns away is a touch narrower.
  const { tx } = stanceOf(temper, mood, shape);
  return {
    left: { ...left, w: left.w * (1 + tx * 0.02) },
    right: { ...right, w: right.w * (1 - tx * 0.02) },
    rest,
  };
}

/** How it stands in a mood. */
export function stanceOf(
  { stance: always, moods }: Temper,
  mood: Mood,
  { roam }: Shape,
): Stance {
  const base = POSES[mood].stance;
  const own = moods[mood]?.stance;
  const sum = (part: "tx" | "ty" | "rot" | "tilt" | "dy") =>
    own?.[part] ?? base[part] + (always[part] ?? 0);
  // Eyes may look about; the face itself keeps to its place.
  const [tx, ty] = within(sum("tx"), sum("ty"), roam);
  return {
    tx,
    ty,
    rot: limit(sum("rot"), 7),
    tilt: limit(sum("tilt"), 4.5),
    dy: sum("dy"),
    sx: base.sx * (always.sx ?? 1),
    sy: base.sy * (always.sy ?? 1),
  };
}

/** What it does in a mood of its own accord, if not what everyone does. */
export const habitOf = ({ id }: Temper, mood: Mood): Moves | undefined =>
  HABITS[id]?.[mood];
