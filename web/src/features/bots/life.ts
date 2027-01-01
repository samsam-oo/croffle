import type { Built } from "./build";
import type { Detail } from "./body";
import {
  bent,
  GESTURES,
  halved,
  keysOf,
  reachOf,
  REST,
  type Bend,
  type Gesture,
  type Reach,
} from "./gestures";
import type { Mood } from "./mood";
import { crowded } from "./stage";

/** How long a gesture takes, in milliseconds. */
const GESTURE = 1550;
/** How long one waits for the next, at least and as much again at most. */
const PAUSE = { large: 3000, small: 6000 };
/** Milliseconds between two looks at where the pointer is. */
const LOOK = 45;
/** How long it smiles after it was pressed. */
const SMILE = 850;

/** Moods calm enough for a gesture besides what they do themselves. */
const CALM: Readonly<Partial<Record<Mood, number>>> = {
  idle: 1,
  // These have enough to do, and take longer to get to it.
  thinking: 1.6,
  waiting: 1.6,
};

const PACE: Readonly<Record<string, number>> = {
  relaxed: 1.08,
  cool: 1.08,
  lively: 0.92,
};

/** In a crowd one after another: until when it is somebody's turn. */
let taken = 0;

/** How far each part follows the pointer, in pixels. */
const FOLLOW = [
  ["head", 2.1],
  ["gaze", 1.2],
  ["say", 0.6],
] as const;

type Moved = HTMLElement | SVGElement;
const isMoved = (element: Element | undefined): element is Moved =>
  element instanceof HTMLElement || element instanceof SVGElement;

/**
 * What a figure does besides its mood: a gesture now and then, and an answer to
 * the pointer. Both move one wrapper around the whole pastry, by the
 * compositor alone; only their starts and ends take the page's time. Nothing
 * of it runs while the figure is not `active`.
 */
export class Life {
  /** Shows the smile of a finished bot, or its own face again. */
  readonly #smile: (on: boolean) => void;
  #built: Built | undefined;
  #detail: Detail = "high";
  #reach: Reach = reachOf("high");
  #active = false;
  #mood: Mood = "offline";
  #temper = "";
  #wait: number | undefined;
  #smiles: number | undefined;
  #animation: Animation | undefined;
  #last: Gesture | undefined;
  /** What it is bent to while the pointer is on it. */
  #bend: Bend = REST;
  #hovered = false;
  #pressed = false;
  #looked = 0;

  constructor(smile: (on: boolean) => void) {
    this.#smile = smile;
  }

  /** Takes another drawing of the figure. */
  bind(built: Built, detail: Detail) {
    this.stop();
    this.#built = built;
    this.#detail = detail;
    this.#reach = reachOf(detail);
  }

  update(active: boolean, mood: Mood, temper: string) {
    if (mood !== this.#mood || temper !== this.#temper) {
      // A gesture under way comes to its own end; cut off, it would jump.
      this.#unwait();
      this.#frown();
      this.#mood = mood;
      this.#temper = temper;
    }
    if (!active || mood === "offline") {
      this.stop();
      return;
    }
    this.#active = true;
    this.#schedule();
  }

  stop() {
    if (!this.#active) return;
    this.#active = this.#pressed = this.#hovered = false;
    this.#unwait();
    this.#frown();
    this.#animation?.cancel();
    this.#animation = undefined;
    this.#bend = REST;
    if (this.#built) this.#built.puppet.style.transform = "";
    this.#follow(undefined);
  }

  /** The pointer is on it, from -1 to 1 across and down. */
  hover(x: number, y: number) {
    const now = performance.now();
    if (!this.#active || (this.#hovered && now - this.#looked < LOOK)) return;
    this.#looked = now;
    this.#hovered = true;
    this.#unwait();
    if (!this.#pressed) this.#to([x * 2, y * 0.6 - 1, x * 4, 1.03, 1.03], 240);
    this.#follow([x, y]);
  }

  leave() {
    if (!this.#active || (!this.#hovered && !this.#pressed)) return;
    this.#hovered = this.#pressed = false;
    this.#to(REST, 420);
    this.#follow([0, 0]);
  }

  press() {
    if (!this.#active) return;
    this.#unwait();
    this.#frown();
    this.#pressed = true;
    this.#to([0, 1, 0, 1.13, 0.8], 120);
  }

  /** Lets go of it, which makes it jump and smile. */
  release() {
    if (!this.#pressed) return;
    this.#pressed = false;
    this.#to(
      REST,
      760,
      [0.32, [0, -14, -4, 0.91, 1.14]],
      [0.62, [0, 0, 0, 1.12, 0.84]],
      [0.8, [0, -1, 0, 0.96, 1.05]],
    );
    this.#smile(true);
    this.#smiles = window.setTimeout(() => {
      this.#frown();
    }, SMILE);
  }

  #unwait() {
    clearTimeout(this.#wait);
    this.#wait = undefined;
  }

  #frown() {
    if (this.#smiles === undefined) return;
    clearTimeout(this.#smiles);
    this.#smiles = undefined;
    this.#smile(false);
  }

  #schedule() {
    const slow = CALM[this.#mood];
    if (
      slow === undefined ||
      !this.#active ||
      this.#wait !== undefined ||
      this.#animation ||
      this.#pressed ||
      this.#hovered
    ) {
      return;
    }
    const least = this.#detail === "high" ? PAUSE.large : PAUSE.small;
    const every =
      least * (1 + Math.random()) * slow * (PACE[this.#temper] ?? 1);
    this.#wait = window.setTimeout(
      () => {
        this.#wait = undefined;
        this.#gesture();
      },
      this.#last ? every - GESTURE : every,
    );
  }

  #gesture() {
    const puppet = this.#built?.puppet;
    if (!puppet) return;
    const now = performance.now();
    if (crowded()) {
      if (now < taken) {
        // Somebody else's turn.
        this.#schedule();
        return;
      }
      taken = now + GESTURE + 100;
    }
    const choices = (GESTURES[this.#temper] ?? []).filter(
      (kind) => kind !== this.#last,
    );
    const kind = choices[Math.floor(Math.random() * choices.length)];
    if (kind === undefined) return;
    this.#last = kind;
    const reach = this.#mood === "idle" ? this.#reach : halved(this.#reach);
    this.#play(puppet.animate(keysOf(kind, reach), { duration: GESTURE }));
  }

  /** Bends to another shape and stays there, by way of `between`. */
  #to(
    bend: Bend,
    duration: number,
    ...between: readonly (readonly [offset: number, bend: Bend])[]
  ) {
    const puppet = this.#built?.puppet;
    if (!puppet) return;
    const bentTo = (to: Bend) => ({ transform: bent(this.#reach, to) });
    // From wherever it is, also amid a gesture.
    const { transform } = getComputedStyle(puppet);
    this.#bend = bend;
    puppet.style.transform = bentTo(bend).transform;
    this.#play(
      puppet.animate(
        [
          { transform },
          ...between.map(([offset, to]) => ({ offset, ...bentTo(to) })),
          bentTo(bend),
        ],
        { duration, easing: "cubic-bezier(.2,.8,.3,1)" },
      ),
    );
  }

  #play(animation: Animation) {
    this.#animation?.cancel();
    this.#animation = animation;
    animation.onfinish = () => {
      if (this.#animation !== animation) return;
      this.#animation = undefined;
      // At rest, it is no layer of its own.
      if (this.#bend === REST && this.#built) {
        this.#built.puppet.style.transform = "";
      }
      this.#schedule();
    };
  }

  /** Has the face look where the pointer is, or go back at once. */
  #follow(at: readonly [x: number, y: number] | undefined) {
    const move = (element: Element | undefined, by: number) => {
      if (!isMoved(element)) return;
      const { style } = element;
      style.transition = at ? "translate 220ms ease-out" : "";
      style.translate = at
        ? `${String(at[0] * by)}px ${String(at[1] * by)}px`
        : "";
    };
    if (this.#detail === "high") {
      for (const [part, by] of FOLLOW) move(this.#built?.moving.get(part), by);
      return;
    }
    // Its face is part of the drawing, which is painted again for it.
    // Of a crowd, none is.
    if (!at || !crowded()) move(this.#built?.parts.get("front"), 1);
  }
}
