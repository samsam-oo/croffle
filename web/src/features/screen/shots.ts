/**
 * Screenshots of the live view at the ends of a bot's steps, shown in the
 * chat once the user asks for them there. They are made on this device from
 * the pixels the open viewer already shows, live only in page memory, and
 * never reach the network, any storage, or the AI.
 */
import { useState } from "react";

import { type Step, sameTarget } from "./lifecycle";

/** Most screenshots kept; the oldest gives way to a new one. */
export const MAX_SHOTS = 12;
/** Longest side of a screenshot, in pixels. */
const MAX_SIDE = 1280;

/** The grid of brightness samples two pictures are compared by. */
const COLUMNS = 32;
const ROWS = 18;
/** Difference in brightness, of 255, from which a sample changed. */
const CHANGED = 16;
/** Share of changed samples from which a picture is another one. */
const DISTINCT = 0.05;
/** Brightness, of 255, up to which every sample means no picture yet. */
const BLACK = 8;

/** What the live view showed when `Step` ended. */
export interface Shot extends Step {
  /** What the view was called: the node, for a browser after its bot. */
  readonly title: string;
  /** When it was taken, in `Date.now()` time. */
  readonly time: number;
  /** A JPEG `data:` URL; the app's policy allows no `blob:` picture. */
  readonly url: string;
  /** Its brightness samples, to tell the next one apart. */
  readonly look: Uint8Array;
}

/** The brightness samples of `picture`, or null where it cannot be read. */
function lookOf(picture: HTMLCanvasElement): Uint8Array | null {
  const grid = document.createElement("canvas");
  grid.width = COLUMNS;
  grid.height = ROWS;
  const context = grid.getContext("2d", { willReadFrequently: true });
  if (context === null) {
    return null;
  }
  context.imageSmoothingQuality = "high";
  context.drawImage(picture, 0, 0, COLUMNS, ROWS);
  const { data } = context.getImageData(0, 0, COLUMNS, ROWS);
  const look = new Uint8Array(COLUMNS * ROWS);
  for (let index = 0; index < look.length; index += 1) {
    const at = index * 4;
    look[index] =
      ((data[at] ?? 0) * 54 +
        (data[at + 1] ?? 0) * 183 +
        (data[at + 2] ?? 0) * 19) >>
      8;
  }
  return look;
}

function distinct(one: Uint8Array, other: Uint8Array): boolean {
  let changed = 0;
  one.forEach((value, index) => {
    if (Math.abs(value - (other[index] ?? 0)) >= CHANGED) {
      changed += 1;
    }
  });
  return changed >= one.length * DISTINCT;
}

/** A copy of `source` that is not black and looks like none of `seen`. */
function take(
  source: HTMLCanvasElement,
  seen: readonly Shot[],
): Pick<Shot, "url" | "look"> | null {
  if (source.width === 0 || source.height === 0) {
    return null;
  }
  const scale = Math.min(1, MAX_SIDE / Math.max(source.width, source.height));
  const picture = document.createElement("canvas");
  picture.width = Math.max(1, Math.round(source.width * scale));
  picture.height = Math.max(1, Math.round(source.height * scale));
  const context = picture.getContext("2d");
  if (context === null) {
    return null;
  }
  context.imageSmoothingQuality = "high";
  context.drawImage(source, 0, 0, picture.width, picture.height);
  const look = lookOf(picture);
  if (
    look === null ||
    look.every((value) => value < BLACK) ||
    !seen.every((shot) => distinct(look, shot.look))
  ) {
    return null;
  }
  return { url: picture.toDataURL("image/jpeg", 0.8), look };
}

interface Snapshot {
  /** The user asked for screenshots; off until then. */
  readonly on: boolean;
  /** Steps up to this cursor get no screenshot any more. */
  readonly after: bigint;
  /** Oldest first. */
  readonly shots: readonly Shot[];
}

const OFF: Snapshot = { on: false, after: 0n, shots: [] };

/** The step screenshots of one chat, and whether the user wants any. */
export class StepShots {
  readonly #listeners = new Set<() => void>();
  #snapshot = OFF;

  readonly get = (): Snapshot => this.#snapshot;

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  /** Turns them on for the steps that end after `cursor`. */
  start(cursor: bigint) {
    this.#update({ on: true, after: cursor, shots: [] });
  }

  /** Turns them off and drops every one taken. */
  clear() {
    if (this.#snapshot !== OFF) {
      this.#update(OFF);
    }
  }

  /**
   * Ends the wait for a picture of `step`: keeps a copy of `picture` if it
   * shows something new in its turn. Null, or a page out of sight, leaves
   * the step without one for good.
   */
  settle(step: Step, title: string, picture: HTMLCanvasElement | null) {
    const { on, after, shots } = this.#snapshot;
    if (!on || step.cursor <= after) {
      return;
    }
    const taken =
      picture === null || document.visibilityState === "hidden"
        ? null
        : take(
            picture,
            shots.filter(
              ({ turn, target }) =>
                turn === step.turn && sameTarget(target, step.target),
            ),
          );
    this.#update({
      on,
      after: step.cursor,
      shots:
        taken === null
          ? shots
          : [
              ...shots.slice(1 - MAX_SHOTS),
              { ...step, ...taken, title, time: Date.now() },
            ],
    });
  }

  #update(next: Snapshot) {
    this.#snapshot = next;
    for (const listener of this.#listeners) {
      listener();
    }
  }
}

/** The step screenshots of `scope`; another scope starts over, turned off. */
export function useStepShots(scope: string): StepShots {
  const [held, setHeld] = useState(() => ({ scope, shots: new StepShots() }));
  if (held.scope !== scope) {
    setHeld({ scope, shots: new StepShots() });
  }
  return held.shots;
}
