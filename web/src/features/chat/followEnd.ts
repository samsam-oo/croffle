const REDUCED_MOTION = "(prefers-reduced-motion: reduce)";
/** How fast the rest of the way closes, per second: a line in about 100 ms. */
const RATE = 40;
/** Farther than this share of the view, moving there says less than being there. */
const FAR = 0.75;
/** Assumed length of a frame when no earlier frame gives one, in ms. */
const FRAME_MS = 1000 / 60;
/** Far below any offset drawn, in pixels: a chase is short of a view. */
const SPAN = 10_000;
/** Keys that scroll up; Space does so with Shift. */
const UP: Readonly<Record<string, true>> = {
  ArrowUp: true,
  PageUp: true,
  Home: true,
};

/** Where the scroller ends, as `scrollTop`. */
function endOf(scroller: HTMLElement): number {
  return scroller.scrollHeight - scroller.clientHeight;
}

/** The least that shows as a move. */
function devicePixel(): number {
  return 1 / Math.max(1, window.devicePixelRatio);
}

/**
 * Keeps a scroller at its end as content comes in below, moving there over a
 * few frames instead of jumping a whole line in one. Each frame aims at the
 * end as it is by then, so lines that come in on the way only lengthen it.
 *
 * Content shorter than the view scrolls nowhere: standing at the bottom, it
 * grows upward. The way there is then drawn, as an offset of the `list` alone,
 * and one position covers both: below 0 it is that offset, above it `scrollTop`,
 * so content that outgrows the view on the way goes on without a seam.
 *
 * It never fights over the scroller: whatever else moves it, or is about to,
 * ends the chase where it is. Until then the gap still to close is not the
 * reader's doing, which `holds` tells apart.
 */
export class EndFollower {
  /** What is being moved; null without a chase. */
  #scroller: HTMLElement | null = null;
  #moved: (() => void) | undefined;
  #frame = 0;
  #last: number | undefined;
  /** What is drawn lower while the position is below 0. */
  #list: HTMLElement | null = null;
  #offset = 0;
  /** Held still, at the millisecond that stands for the offset in pixels. */
  #drawing: Animation | null = null;
  /** The exact position: browsers snap `scrollTop`, which would add up. */
  #top = 0;
  /** The position as the browser took it. */
  #taken = 0;
  #turned = false;

  /** Whether it is on its way to the end. */
  get running(): boolean {
    return this.#scroller !== null;
  }

  /**
   * Whether the reader turned back from a chase, and has neither scrolled
   * down nor been taken to the end since: they are leaving it, however near
   * it still is.
   */
  get turned(): boolean {
    return this.#turned;
  }

  /**
   * Whether `scroller` is on its way and where this put it, or where content
   * that got shorter left it: its position is no one else's.
   */
  holds(scroller: HTMLElement): boolean {
    return (
      this.#scroller === scroller &&
      Math.abs(scroller.scrollTop - Math.min(this.#taken, endOf(scroller))) < 1
    );
  }

  /**
   * Goes to the end: at once, or when `smooth` over the next frames, calling
   * `moved` after each. It is there at once also when that is far away, when
   * the page is hidden, and with reduced motion. `shift` is how far down what
   * shows has moved in the content, `list` what of it may be drawn elsewhere.
   * Returns how far it was to the end.
   */
  follow(
    scroller: HTMLElement,
    smooth: boolean,
    moved?: () => void,
    list: HTMLElement | null = null,
    shift = 0,
  ): number {
    if (list !== null && list !== this.#list) {
      this.#draw(0);
      this.#list = list;
    }
    const from =
      (this.holds(scroller) ? this.#top : scroller.scrollTop - this.#offset) +
      shift;
    const left = endOf(scroller) - from;
    this.#turned = false;
    if (
      !smooth ||
      left < devicePixel() ||
      left > FAR * scroller.clientHeight ||
      document.hidden ||
      !("matchMedia" in window) ||
      window.matchMedia(REDUCED_MOTION).matches ||
      (from < 0 && typeof this.#list?.animate !== "function")
    ) {
      this.stop();
      this.#land(scroller);
      return left;
    }
    this.#place(scroller, from);
    this.#moved = moved;
    if (this.#scroller === scroller) {
      return left;
    }
    this.stop();
    cancelAnimationFrame(this.#frame);
    this.#scroller = scroller;
    this.#last = undefined;
    // A move of our own cancels the browser's soft scrolling before its
    // first step shows, so hear of the input, not only of what it moved.
    scroller.addEventListener("wheel", this.#input, { passive: true });
    scroller.addEventListener("keydown", this.#input);
    scroller.addEventListener("pointerdown", this.#input);
    this.#frame = requestAnimationFrame(this.#step);
    return left;
  }

  /** Scrolls no further. An offset still drawn runs out: it is no place to be. */
  stop(): void {
    const scroller = this.#scroller;
    if (scroller === null) {
      return;
    }
    this.#scroller = null;
    if (this.#offset === 0) {
      cancelAnimationFrame(this.#frame);
    }
    scroller.removeEventListener("wheel", this.#input);
    scroller.removeEventListener("keydown", this.#input);
    scroller.removeEventListener("pointerdown", this.#input);
  }

  /** Stays where it is, with nothing left of before, as in a new chat. */
  reset(): void {
    this.stop();
    this.#draw(0);
    cancelAnimationFrame(this.#frame);
    this.#turned = false;
  }

  /** The reader scrolled by `by` pixels, which ends a chase; 0 is no move. */
  giveWay(by: number): void {
    if (by === 0) {
      return;
    }
    this.#turned = by < 0 && (this.#turned || this.running);
    this.stop();
  }

  #land(scroller: HTMLElement): void {
    this.#draw(0);
    cancelAnimationFrame(this.#frame);
    scroller.scrollTop = scroller.scrollHeight;
  }

  #place(scroller: HTMLElement, top: number): void {
    this.#top = top;
    this.#draw(Math.max(0, -top));
    scroller.scrollTop = Math.max(0, top);
    this.#taken = scroller.scrollTop;
  }

  #draw(offset: number): void {
    this.#offset = offset;
    if (offset === 0) {
      this.#drawing?.cancel();
      this.#drawing = null;
      return;
    }
    if (this.#drawing === null && this.#list !== null) {
      // Added to whatever else moves the list, such as a send's own glide.
      this.#drawing = this.#list.animate(
        { transform: ["translateY(0)", `translateY(${String(SPAN)}px)`] },
        { duration: SPAN, composite: "add" },
      );
      this.#drawing.pause();
    }
    if (this.#drawing !== null) {
      this.#drawing.currentTime = offset;
    }
  }

  readonly #input = (event: Event) => {
    // At the top there is nowhere up to go.
    if (this.#scroller === null || this.#scroller.scrollTop <= 0) {
      return;
    }
    if (
      event instanceof WheelEvent
        ? event.deltaY < 0
        : event instanceof KeyboardEvent
          ? UP[event.key] === true || (event.key === " " && event.shiftKey)
          : // The scrollbar is the scroller's own; content has its elements.
            event.target === event.currentTarget
    ) {
      this.stop();
      this.#turned = true;
    }
  };

  readonly #step = (time: number) => {
    const elapsed = this.#last === undefined ? FRAME_MS : time - this.#last;
    this.#last = time;
    const scroller = this.#scroller;
    if (scroller !== null && !this.holds(scroller)) {
      this.giveWay(scroller.scrollTop - this.#taken);
    }
    const running = this.#scroller !== null && scroller !== null;
    const left = running ? endOf(scroller) - this.#top : this.#offset;
    if (left <= 0 && !running) {
      return;
    }
    const by = Math.max(
      devicePixel(),
      left * (1 - Math.exp((-RATE * elapsed) / 1000)),
    );
    if (!running) {
      this.#draw(Math.max(0, left - by));
    } else if (by >= left) {
      this.stop();
      this.#land(scroller);
    } else {
      this.#place(scroller, this.#top + by);
    }
    if (this.running || this.#offset > 0) {
      this.#frame = requestAnimationFrame(this.#step);
    }
    if (running) {
      this.#moved?.();
    }
  };
}
