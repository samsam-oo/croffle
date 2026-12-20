import { useEffect, useState, useSyncExternalStore } from "react";

/** Longest a received piece waits before it shows in full, in ms. */
export const CATCHUP_MS = 400;
/** Slowest pace, in UTF-16 code units per ms, so a short piece never crawls. */
const MIN_RATE = 0.04;
/** Assumed length of a frame when no earlier frame gives one, in ms. */
const FRAME_MS = 1000 / 60;

const REDUCED_MOTION = "(prefers-reduced-motion: reduce)";

const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });

/** A received piece's end and when it must show by, once a frame stamped it. */
interface Due {
  readonly end: number;
  deadline: number | undefined;
}

/**
 * Paces how much of a growing text shows, so pieces that arrive in bursts
 * appear as a steady flow: each piece shows in full at most `CATCHUP_MS`
 * after the first frame that saw it, the pace follows the backlog, and a
 * cut never falls inside a grapheme (a Hangul syllable, an emoji sequence).
 * Times come from animation frames only. A store for `useSyncExternalStore`:
 * `snapshot` is the length shown, in UTF-16 code units.
 */
export class Pacer {
  #text: string;
  #shown: number;
  /** Where the pace has reached; `#shown` trails it to a grapheme end. */
  #position: number;
  /** Ends of the graphemes after `#shown`, as offsets into `#text`. */
  #ends: number[] = [];
  #next = 0;
  #due: Due[] = [];
  #last: number | undefined;
  #frame: number | undefined;
  readonly #listeners = new Set<() => void>();

  /** Starts with `text` shown, or with nothing shown when `fresh`. */
  constructor(text: string, fresh: boolean) {
    this.#text = fresh ? "" : text;
    this.#shown = this.#text.length;
    this.#position = this.#shown;
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  readonly snapshot = (): number => this.#shown;

  /**
   * Takes the text as it now is. Unpaced, all of it shows at once. Text that
   * does not continue the earlier text keeps the length shown, so nothing
   * already shown disappears.
   */
  update(text: string, paced: boolean): void {
    if (!paced) {
      this.stop();
      this.#text = text;
      this.#settle(text.length);
      return;
    }
    if (text !== this.#text) {
      if (!text.startsWith(this.#text)) {
        this.#shown = Math.min(this.#shown, text.length);
        this.#position = this.#shown;
        this.#due = [];
      }
      this.#text = text;
      if (this.#shown >= text.length) {
        this.#settle(text.length);
        return;
      }
      // Only what is still to show is split, so a long reply costs no more.
      this.#ends = [];
      this.#next = 0;
      for (const { index, segment } of graphemes.segment(
        text.slice(this.#shown),
      )) {
        this.#ends.push(this.#shown + index + segment.length);
      }
      this.#due.push({ end: text.length, deadline: undefined });
    }
    this.#schedule();
  }

  /**
   * Advances to frame `time` (ms); returns whether text is still to show.
   * Called by the animation frames; exposed for tests.
   */
  step(time: number): boolean {
    const elapsed = this.#last === undefined ? FRAME_MS : time - this.#last;
    this.#last = time;
    let rate = MIN_RATE;
    let floor = this.#position;
    for (const due of this.#due) {
      due.deadline ??= time + CATCHUP_MS;
      const left = due.deadline - time;
      if (left <= 0) {
        floor = Math.max(floor, due.end);
      } else {
        rate = Math.max(rate, (due.end - this.#position) / left);
      }
    }
    this.#position = Math.min(
      this.#text.length,
      Math.max(floor, this.#position + rate * elapsed),
    );
    let shown = this.#shown;
    while (
      this.#next < this.#ends.length &&
      (this.#ends[this.#next] ?? Infinity) <= this.#position
    ) {
      shown = this.#ends[this.#next] ?? shown;
      this.#next += 1;
    }
    this.#due = this.#due.filter((due) => due.end > shown);
    if (shown >= this.#text.length) {
      this.#settle(shown);
      return false;
    }
    this.#show(shown);
    return true;
  }

  /** Cancels the pending frame; the next `update` picks up where it was. */
  stop(): void {
    if (this.#frame !== undefined) {
      cancelAnimationFrame(this.#frame);
      this.#frame = undefined;
    }
  }

  readonly #tick = (time: number) => {
    this.#frame = undefined;
    if (this.step(time)) {
      this.#schedule();
    }
  };

  #schedule(): void {
    if (this.#frame === undefined && this.#shown < this.#text.length) {
      this.#frame = requestAnimationFrame(this.#tick);
    }
  }

  /** Caught up at `length`: no backlog, and the next piece starts a new pace. */
  #settle(length: number): void {
    this.#position = length;
    this.#ends = [];
    this.#next = 0;
    this.#due = [];
    this.#last = undefined;
    this.#show(length);
  }

  #show(length: number): void {
    if (length === this.#shown) {
      return;
    }
    this.#shown = length;
    for (const listener of this.#listeners) {
      listener();
    }
  }
}

function subscribeMotion(onChange: () => void): () => void {
  if (!("matchMedia" in window)) {
    return () => undefined;
  }
  const list = window.matchMedia(REDUCED_MOTION);
  list.addEventListener("change", onChange);
  return () => {
    list.removeEventListener("change", onChange);
  };
}

/**
 * Whether motion should be left out: when the reader asks for less, or when
 * there is no way to ask the browser, so no one gets motion they turned off.
 */
function motionReduced(): boolean {
  return !("matchMedia" in window) || window.matchMedia(REDUCED_MOTION).matches;
}

/**
 * How much of `text` to show, in UTF-16 code units: while `pace`, its growth
 * shows as a steady flow a little behind (see `Pacer`); otherwise, or with
 * reduced motion, all of it at once. It starts with all of the text shown,
 * so text that was there before, such as an earlier message or one shown
 * again after a switch, never plays again; `fresh` starts with none, for text
 * that has just begun to arrive.
 */
export function usePacedLength(
  text: string,
  pace: boolean,
  fresh: boolean,
): number {
  const reduced = useSyncExternalStore(
    subscribeMotion,
    motionReduced,
    () => true,
  );
  const paced = pace && !reduced;
  const [pacer] = useState(() => new Pacer(text, fresh && paced));
  const shown = useSyncExternalStore(pacer.subscribe, pacer.snapshot);
  useEffect(() => {
    pacer.update(text, paced);
    return () => {
      pacer.stop();
    };
  }, [pacer, text, paced]);
  return paced ? Math.min(shown, text.length) : text.length;
}
