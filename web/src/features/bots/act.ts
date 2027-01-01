import type { Figure, Placement } from "./figure";
import { movesOf } from "./habits";
import type { Mood } from "./mood";
import {
  after,
  breathe,
  placeBetween,
  placeIn,
  REST,
  under,
  type Loop,
  type Measure,
  type Place,
} from "./motion";
import {
  closed,
  eyeBetween,
  openness,
  restBetween,
  type Eye,
  type Pose,
} from "./poses";

/** Milliseconds from one mood to another, until the last swing is over. */
const CHANGE = 630;
/** How much sooner all but the stance is there. */
const SOONER = 1.5;
/** Milliseconds a mood waits before what it does on its own, to stand first. */
const LEAD = 160;

/**
 * How far eyes go with the face and on it, against the face: `glance` in
 * motion.ts, whose units are 64 to the figure on the face and 100 beneath.
 */
const GLANCE = 1 + 100 / 64 / 0.9;

/** What moves by itself, from the back to the front. */
export type Part =
  | "ground"
  | "stance"
  | "rig"
  | "squash"
  | "hat"
  | "head"
  | "drift"
  | "gaze"
  | "say";

/** One loop of a part, by the clock of its figure. */
export interface Track {
  readonly loop: Loop;
  readonly measure: Measure;
  readonly from: number;
  readonly time: number;
}

/** How high any but a large figure jumps, in percent of itself. */
const HIGHEST = 9;

const between = (value: number, least: number, most: number) =>
  Math.max(least, Math.min(most, value));

/** A squash that gets less wide, for a figure beside others. */
const narrowed = (loop: Loop): Loop => ({
  ...loop,
  keys: loop.keys.map(([at, { sx = 1, ...spot }, by]) => [
    at,
    { ...spot, sx: 1 + (sx - 1) * 0.8 },
    by,
  ]),
});

/** How long a loop still stays where it is at `at`. */
function pause({ loop, from, time }: Track, at: number): number {
  const lap = Math.max(0, at - from) % time;
  let first = Infinity;
  let last: Loop["keys"][number] | undefined;
  for (const key of loop.keys) {
    if (last && (key[1].x !== last[1].x || key[1].y !== last[1].y)) {
      const [begin, end] = [last[0] * time, key[0] * time];
      if (end > lap) return Math.max(0, begin - lap) + Math.max(0, from - at);
      first = Math.min(first, begin);
    }
    last = key;
  }
  return time - lap + first;
}

/** What a figure is to do. */
export interface Role {
  readonly figure: Figure;
  readonly mood: Mood;
  /** Whether it moves by itself, or holds the still picture of its mood. */
  readonly live: boolean;
  /** One of many: it does without what makes the page draw its face anew. */
  readonly crowd: boolean;
  /** From 0 to 1, its own: no two of them keep time. */
  readonly beat?: number;
}

/** From 0 to 1, starting and ending without a jerk. */
function settle(t: number): number {
  const left = 1 - Math.min(1, Math.max(0, t));
  return 1 - left ** 3 * (4 - 3 * left);
}

/** The same with a swing beyond, as of something soft with weight. */
function swing(t: number): number {
  if (t <= 0) return 0;
  if (t >= 1) return 1;
  return 1 - Math.exp(-6 * t) * (Math.cos(8 * t) + 0.75 * Math.sin(8 * t));
}

const placeOf = ({ x, y, turn, sx, sy }: Placement): Place => ({
  x: (x / 64) * 100,
  y: (y / 64) * 100,
  r: turn,
  sx,
  sy,
  o: 1,
});

/** Whether an open eye would bend out of shape on its way to an arch, or back. */
const bends = (from: Eye, to: Eye) =>
  Math.abs(from.arc - to.arc) > 1.5 &&
  Math.abs(openness(from) - openness(to)) > 0.2;

function eyeOn(from: Eye, to: Eye, t: number, blinks: boolean): Eye {
  if (!blinks) return eyeBetween(from, to, settle(t));
  // It closes, turns into the other while it is shut, and opens as that.
  const shut = settle(t / 0.4) - settle((t - 0.5) / 0.5);
  return closed(eyeBetween(from, to, settle((t - 0.25) / 0.3)), shut);
}

/**
 * A figure in one mood, taking over from what it did before. That goes on
 * underneath while it fades, so whenever a mood changes, also amid another
 * change, nothing jumps or stops: a figure in the air comes down.
 */
export class Act implements Role {
  readonly figure: Figure;
  readonly mood: Mood;
  readonly live: boolean;
  readonly crowd: boolean;
  readonly beat: number;
  readonly from: number;
  /** When only this act is left. */
  readonly until: number;
  readonly tracks: ReadonlyMap<Part, readonly Track[]>;
  #before: Act | undefined;
  /** When its loops begin, and whether what it does once is long over. */
  readonly #begin: number;
  readonly #settled: boolean;
  readonly #stance: Place;
  readonly #head: Place;
  readonly #pose: Pose;
  readonly #blinks: readonly [left: boolean, right: boolean];

  /** Without one `before` it is there at once. */
  constructor(role: Role, from: number, before?: Act) {
    this.figure = role.figure;
    this.mood = role.mood;
    this.live = role.live;
    this.crowd = role.crowd;
    this.beat = role.beat ?? 0;
    this.from = from;
    this.#before = before;
    const { temper } = role.figure;
    this.until = before ? from + CHANGE / temper.tempo ** 0.6 : from;
    // Back in a mood that has not faded yet, it goes on where that is.
    let same: Act | undefined;
    for (let act = before; act; act = act.#before) {
      if (from >= act.until) act.settle();
      if (act.live && act.mood === role.mood) same ??= act;
    }
    this.#begin = same ? same.#begin : from + LEAD;
    this.#settled = same ? same.#settled : before?.mood === role.mood;
    this.tracks = this.live ? this.#loops() : new Map();
    this.#stance = placeOf(role.figure.stance(role.mood));
    this.#head = placeOf(role.figure.head(role.mood));
    this.#pose = role.figure.pose(role.mood);
    const shown = before?.pose(from) ?? this.#pose;
    this.#blinks = [
      bends(shown.left, this.#pose.left),
      bends(shown.right, this.#pose.right),
    ];
  }

  /** Whether what was before still shows. */
  get changing(): boolean {
    return this.#before !== undefined;
  }

  /** Forgets what was before. */
  settle() {
    this.#before = undefined;
  }

  /** Where a part belongs in this mood. */
  base(part: Part): Place {
    return part === "stance"
      ? this.#stance
      : part === "head"
        ? this.#head
        : REST;
  }

  /** Whether a part is anywhere else than in its place at any time. */
  moves(part: Part): boolean {
    if (this.tracks.has(part)) return true;
    if (!this.#before) return false;
    const [to, from] = [this.base(part), this.#before.base(part)];
    return (
      this.#before.moves(part) ||
      Object.entries(to).some(
        ([key, value]) => from[key as keyof Place] !== value,
      )
    );
  }

  /** Where a part is at `at`. */
  place(part: Part, at: number): Place {
    let { x, y, r, sx, sy, o } = this.base(part);
    for (const { loop, measure, from, time } of this.tracks.get(part) ?? []) {
      const turns = (at - from) / time;
      if (turns <= 0 || (loop.once && turns >= 1)) continue;
      const now = placeIn(loop, turns % 1, measure);
      x += now.x;
      y += now.y;
      r += now.r;
      sx += now.sx - 1;
      sy += now.sy - 1;
      o += now.o - 1;
    }
    const own = { x, y, r, sx, sy, o };
    if (!this.#before) return own;
    const t = (at - this.from) / (this.until - this.from);
    const by = part === "stance" ? swing(t) : settle(t * SOONER);
    return by === 1 ? own : placeBetween(this.#before.place(part, at), own, by);
  }

  /** The milliseconds from `at` until its glance moves on: none while it does. */
  glance(at: number): number {
    const [track] = this.tracks.get("drift") ?? [];
    return track ? pause(track, at) : Infinity;
  }

  /** Its face at `at`, but for a blink of its own. */
  pose(at: number): Pose {
    const to = this.#pose;
    const t = ((at - this.from) / (this.until - this.from)) * SOONER;
    if (!this.#before || t >= 1) return to;
    const from = this.#before.pose(at);
    const [left, right] = this.#blinks;
    return {
      left: eyeOn(from.left, to.left, t, left),
      right: eyeOn(from.right, to.right, t, right),
      rest: restBetween(from.rest, to.rest, settle(t)),
    };
  }

  #loops(): ReadonlyMap<Part, readonly Track[]> {
    const { temper, roam } = this.figure;
    const { rig, squash, drift, gaze } = movesOf(this.mood, temper.id);
    const far = between(temper.amp, 0.8, 1.2);
    const fast = temper.tempo * (0.94 + this.beat * 0.12);
    const { detail } = this.figure.room;
    const large = detail === "high";
    // A small one turns less, or its eyes would jump from pixel to pixel.
    const turn = large ? 1 : 0.4;
    const tracks = new Map<Part, Track[]>();
    const add = (part: Part, loop: Loop | undefined, amp: number) => {
      const measure = { amp, turn };
      if (!loop || (loop.once && this.#settled)) return;
      const time = loop.time / fast;
      // What goes on and on begins somewhere within.
      const from = this.#begin - (loop.once ? 0 : this.beat * time);
      tracks.set(part, [{ loop, measure, from, time }]);
    };
    // A small one stays within its row, however high it means to jump. What
    // moves apart from the rest of it would do so by less than a pixel, and its
    // eyes go only with the face.
    const peak = Math.max(
      1,
      ...(rig?.keys ?? []).map(([, { y = 0 }]) => Math.abs(y)),
    );
    const jump = large ? far : Math.min(far * 0.7, HIGHEST / peak);
    const look = far * roam;
    add("rig", rig, jump);
    add(
      "squash",
      large ? squash : squash && narrowed(squash),
      Math.min(1, far) * (detail === "low" ? 0.85 : 1),
    );
    if (!this.crowd) add("drift", drift, large ? look : look * GLANCE);
    if (large) {
      add("ground", rig && under(rig), jump);
      add("hat", rig && after(rig), jump);
      add("gaze", gaze, look);
      // A glance takes the mouth along, or the face would come apart.
      add("say", gaze, look * 0.8);
    }
    if (this.mood === "done") {
      // After its one hop, a finished bot just breathes.
      const hop = this.#settled ? 0 : (rig?.time ?? 0) / fast + 200;
      const breath: Track = {
        loop: breathe(0.989, 1.022, 3800),
        measure: { amp: 1, turn },
        from: this.#begin + hop,
        time: 3800 / temper.tempo,
      };
      tracks.set("squash", [...(tracks.get("squash") ?? []), breath]);
    }
    return tracks;
  }
}
