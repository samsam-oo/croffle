import { useEffect, useState, useSyncExternalStore } from "react";

/**
 * How far ahead the text at hand is spread, in ms: this many times the usual
 * wait for a piece, within bounds, or `END_MS` once no more will come.
 */
const SPREAD = 1.5;
const MIN_SPREAD_MS = 250;
const MAX_SPREAD_MS = 900;
const END_MS = 200;
/** A longer wait is a pause of the bot, not how its pieces come, in ms. */
const PAUSE_MS = 1000;
/** The wait assumed before two pieces told it, in ms. */
const USUAL_MS = 150;
/** How much of a longer or shorter wait counts for the usual one. */
const LONGER = 0.5;
const SHORTER = 0.05;
/** How long the pace takes to follow a change, in ms, so it never surges. */
const EASE_MS = 120;
/** Slowest pace aimed at, in UTF-16 code units per ms. */
const MIN_RATE = 0.02;
/** Assumed length of a frame when no earlier frame gives one, in ms. */
const FRAME_MS = 1000 / 60;

const REDUCED_MOTION = "(prefers-reduced-motion: reduce)";

/**
 * What Markdown writes but never shows: where a link goes, the line that opens
 * a fence, and the one under a table's head. Such a run takes no time.
 */
const UNSHOWN =
  /\]\([^()\s]*\)|^[ \t]*(?:`{3,}|~{3,})[^\n]*\n|^(?=[^\n]*\|)(?=[^\n]*-)[-:| \t]+\n/gmu;

const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });

/**
 * Paces how much of a growing text shows, so pieces that arrive in bursts
 * appear as a steady flow. The text at hand is spread over a little more than
 * the usual wait for the next piece, so it lasts until that comes: the pace is
 * what is left by that time, eased, and neither stops between pieces nor
 * surges with one. A cut never falls inside a grapheme (a Hangul syllable, an
 * emoji sequence). Times come from animation frames only. A store for
 * `useSyncExternalStore`: `snapshot` is the length shown, in UTF-16 code units.
 */
export class Pacer {
  #text: string;
  #shown: number;
  /** Where the pace has reached; `#shown` trails it to a grapheme end. */
  #position: number;
  /** Ends of the graphemes after `#shown`, as offsets into `#text`. */
  #ends: number[] = [];
  #next = 0;
  /** The ends of the `UNSHOWN` runs after `#shown`, by their starts. */
  #unshown: ReadonlyMap<number, number> = new Map();
  /** The pace, in UTF-16 code units per ms. */
  #rate = 0;
  /** The usual wait for a piece, and when a frame first saw the last one. */
  #wait = USUAL_MS;
  #came: number | undefined;
  /** A piece came that no frame saw yet. */
  #fresh = false;
  /** No more will come. */
  #whole = false;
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
   * Takes the text as it now is, `whole` once it is complete. Unpaced, all of
   * it shows at once. Text that does not continue the earlier text keeps the
   * length shown, so nothing already shown disappears.
   */
  update(text: string, paced: boolean, whole = false): void {
    this.#whole = whole;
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
      const unshown = new RegExp(UNSHOWN);
      unshown.lastIndex = this.#shown;
      this.#unshown = new Map(
        Array.from(text.matchAll(unshown), ({ 0: run, index }) => [
          index,
          index + run.length,
        ]),
      );
      this.#fresh = true;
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
    let starting = false;
    if (this.#fresh) {
      this.#fresh = false;
      const waited = this.#came === undefined ? Infinity : time - this.#came;
      this.#came = time;
      if (waited <= PAUSE_MS) {
        this.#wait +=
          (waited - this.#wait) * (waited > this.#wait ? LONGER : SHORTER);
      } else {
        starting = true;
      }
    }
    // A run that starts right here may have come only now.
    const here = this.#unshown.get(this.#shown) ?? 0;
    this.#position = Math.max(this.#position, here);
    let left = this.#text.length - this.#position;
    for (const [start, end] of this.#unshown) {
      if (start > this.#position) left -= end - start;
    }
    const spread = this.#whole
      ? END_MS
      : Math.min(MAX_SPREAD_MS, Math.max(MIN_SPREAD_MS, SPREAD * this.#wait));
    const pace = Math.max(MIN_RATE, left / spread);
    this.#rate = starting
      ? pace
      : this.#rate + (pace - this.#rate) * (1 - Math.exp(-elapsed / EASE_MS));
    this.#position += Math.min(left, this.#rate * elapsed);
    let shown = this.#shown;
    for (
      let end = this.#ends[this.#next];
      end !== undefined && end <= this.#position;
      end = this.#ends[this.#next]
    ) {
      shown = end;
      this.#next += 1;
      const past = this.#unshown.get(end);
      if (past !== undefined) {
        this.#position += past - end;
      }
    }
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

  /** Caught up at `length`: nothing moves until the next piece. */
  #settle(length: number): void {
    this.#position = length;
    this.#ends = [];
    this.#next = 0;
    this.#unshown = new Map();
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
 * that has just begun to arrive. Once it is `whole`, the rest flows in soon.
 */
export function usePacedLength(
  text: string,
  pace: boolean,
  fresh: boolean,
  whole: boolean,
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
    pacer.update(text, paced, whole);
    return () => {
      pacer.stop();
    };
  }, [pacer, text, paced, whole]);
  return paced ? Math.min(shown, text.length) : text.length;
}
