/** Whether what scrolls by itself is to be there at once. */
export function reducedMotion(): boolean {
  return (
    !("matchMedia" in window) ||
    window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}

/** Stiffness of the spring, per second: a line is there in about 300 ms. */
const RATE = 16;
/** Share of full speed the thread sets off with after a send, not from rest. */
const PUSH = 0.5;
/** Farther than this share of the view, moving there says less than being there. */
const FAR = 0.75;
/** The spring's time in units of 1 / RATE after which nothing is left to see. */
const SETTLED = 9;
/** Keyframes that draw the spring; WebKit only hands plain ones to the GPU. */
const STEPS = 36;
/** Assumed length of a frame, in ms. */
const FRAME_MS = 1000 / 60;
/** How long after an input the scroller may still move by it, in ms. */
const INPUT_MS = 1000;
/** Keys that scroll up; Space does so with Shift. */
const UP: Readonly<Record<string, true>> = {
  ArrowUp: true,
  PageUp: true,
  Home: true,
};

/** Distance from the bottom, in pixels, that still counts as following the conversation. */
const FOLLOW_SLACK = 48;

/** How far a log scrolls. */
export function endOf(element: HTMLElement): number {
  return element.scrollHeight - element.clientHeight;
}

/** Pixels between the bottom of the view and the end of the log. */
export function bottomGap(element: HTMLElement): number {
  return endOf(element) - element.scrollTop;
}

/** On a short log, the slack must not pull a reader at the top back down. */
export function nearEnd(
  element: HTMLElement,
  gap = bottomGap(element),
): boolean {
  return gap <= FOLLOW_SLACK && (gap < 1 || gap <= element.scrollTop);
}

/**
 * Movement still to be reported by a scroll event, excluding a layout clamp
 * and a bounce past the end.
 */
export function pendingScroll(element: HTMLElement, lastTop: number): number {
  const end = endOf(element);
  const top = Math.min(element.scrollTop, end);
  const moved = top - Math.min(lastTop, end);
  // The end is in whole pixels, the position need not be: nobody who is at
  // the end went up.
  return moved < 0 && end - top < 1 ? 0 : moved;
}

/** How far from its place something is, in pixels, and how fast, per second. */
interface Motion {
  readonly by: number;
  readonly speed: number;
}

const REST: Motion = { by: 0, speed: 0 };

/** A critically damped spring that set off with `from`, `seconds` later. */
function spring(from: Motion, seconds: number): Motion {
  const left = Math.exp(-RATE * seconds);
  const pull = from.speed + RATE * from.by;
  return {
    by: (from.by + pull * seconds) * left,
    speed: (from.speed - RATE * pull * seconds) * left,
  };
}

/** Whether a box or field inside `scroller` keeps an input that goes up. */
function keptInside(event: Event, scroller: HTMLElement): boolean {
  for (
    let at = event.target;
    at instanceof Element && at !== scroller;
    at = at.parentElement
  ) {
    if (
      at.scrollTop > 0 ||
      (event instanceof KeyboardEvent &&
        at.matches("input, select, textarea")) ||
      (at.scrollHeight > at.clientHeight &&
        /contain|none/u.test(getComputedStyle(at).overscrollBehaviorY))
    ) {
      return true;
    }
  }
  return false;
}

/** The time animations go by: of the frame shown, unless that is long ago. */
function clock(): number {
  const frame = Number(document.timeline.currentTime ?? 0);
  return Math.max(frame, performance.now() - FRAME_MS);
}

/**
 * Keeps a scroller at its end as content comes in below, without a jump. The
 * scroller is at its new end at once, and the rows of `list` in view are drawn
 * where they were and glide to their places, clipped by a box around them.
 * Nothing scrolls along the way: a scroll position has whole pixels in WebKit,
 * each step waits for the page, and it would fight over the scroller with the
 * reader. The glide is a Web Animation of `transform` alone, which the browser
 * goes on with while the page renders. More content on the way only lengthens
 * it, at the speed it has. The rows out of view stay out of it, since the
 * browser would prepare all that moves anew for each word that shows.
 */
export class EndFollower {
  #glide: {
    readonly list: HTMLElement;
    /** One for each row in view, all alike. */
    readonly rows: readonly Animation[];
    readonly from: Motion;
  } | null = null;
  #scroller: HTMLElement | null = null;
  /** Where this put the scroller, until the reader moves it. */
  #top = 0;
  /** Whether a reader who scrolls up is leaving, however near the end is. */
  #writing = false;
  #turned = false;
  /** When the reader last made to scroll up. */
  #asked = -Infinity;

  /**
   * Whether the reader turned back while content came in, and has neither
   * scrolled down nor been taken to the end since.
   */
  get turned(): boolean {
    return this.#turned;
  }

  /** Whether it may be the reader who just took the scroller up. */
  get leaving(): boolean {
    return this.#turned || performance.now() - this.#asked < INPUT_MS;
  }

  /** Whether what shows is still on its way to where it is laid out. */
  get running(): boolean {
    return this.#glide !== null;
  }

  /** Tells whether content keeps coming in, as while a reply is written. */
  setWriting(writing: boolean): void {
    this.#writing = writing;
  }

  /**
   * Goes to the end: at once, or when `smooth` by gliding. It is there at once
   * also when that is far away, when the page is hidden, and with reduced
   * motion. `shift` is how far down what shows has moved in the content.
   * `pushed`, the reader's own doing, sets off faster than from rest.
   */
  follow(
    scroller: HTMLElement,
    list: HTMLElement | null,
    smooth: boolean,
    { shift = 0, pushed = false } = {},
  ): void {
    this.#listen(scroller);
    this.#turned = false;
    const now = this.#motion();
    const end = endOf(scroller);
    const top = scroller.scrollTop;
    // Content that got shorter, as a mark turning into bold does, took the
    // scroller back with it, but not what shows. It may have grown since.
    const from = Math.max(top, this.#top);
    const by = end - from + now.by - shift;
    if (Math.abs(end - top) >= 0.5) {
      scroller.scrollTop = end;
    }
    this.#top = scroller.scrollTop;
    if (
      list === null ||
      !smooth ||
      Math.abs(by) * Math.max(1, window.devicePixelRatio) < 1 ||
      Math.abs(by) > FAR * scroller.clientHeight ||
      document.hidden ||
      typeof list.animate !== "function" ||
      reducedMotion()
    ) {
      this.#land();
      return;
    }
    // Nothing came in: it goes on as it is.
    if (this.#glide?.list === list && Math.abs(by - now.by) < 0.5) {
      return;
    }
    // Never so fast that it would go past its place.
    const full = -RATE * by;
    const speed = pushed ? Math.min(now.speed, PUSH * full) : now.speed;
    this.#draw(scroller, list, {
      by,
      speed: by > 0 ? Math.max(full, speed) : Math.min(full, speed),
    });
  }

  /** The reader scrolled by `by` pixels; 0 is no move. */
  giveWay(by: number): void {
    if (by !== 0) {
      this.#top = 0;
      this.#turned = by < 0 && (this.#turned || this.#writing || this.running);
    }
  }

  /**
   * What the reader may have turned back from is over: from now on only where
   * they are counts, unless they are still on their way.
   */
  forget(): void {
    if (!this.running && performance.now() - this.#asked >= INPUT_MS) {
      this.#turned = false;
    }
  }

  /** Lets go of the scroller and of all before, as for another chat. */
  reset(): void {
    this.#land();
    this.#listen(null);
    this.#top = 0;
    this.#turned = false;
    this.#asked = -Infinity;
  }

  #motion(): Motion {
    if (this.#glide === null) {
      return REST;
    }
    const { from, rows } = this.#glide;
    // Until the first frame shows it, it stands still.
    const started = rows[0]?.startTime ?? null;
    return started === null
      ? from
      : spring(from, Math.max(0, clock() - Number(started)) / 1000);
  }

  #draw(scroller: HTMLElement, list: HTMLElement, from: Motion): void {
    // All that shows on the way, from the last row up. One still drawn lower
    // than it is laid out only makes for a row more.
    const top = scroller.getBoundingClientRect().top - Math.max(0, from.by);
    const shown: Element[] = [];
    for (
      let row = list.lastElementChild;
      row !== null && row.getBoundingClientRect().bottom > top;
      row = row.previousElementSibling
    ) {
      shown.push(row);
    }
    const moving = this.#glide !== null;
    this.#land();
    const seconds = SETTLED / RATE;
    const transform = Array.from({ length: STEPS + 1 }, (_, step) => {
      const { by } = spring(from, (seconds * step) / STEPS);
      return `translateY(${step === STEPS ? "0" : by.toFixed(2)}px)`;
    });
    const rows = shown.map((row) =>
      row.animate(
        { transform },
        { duration: seconds * 1000, fill: "backwards" },
      ),
    );
    const [last] = rows;
    if (last === undefined) {
      return;
    }
    // From rest, the first frame that shows it starts it, however late that
    // comes. One that goes on must not wait for that.
    if (moving) {
      const now = clock();
      for (const row of rows) {
        row.startTime = now;
      }
    }
    const glide = { list, rows, from };
    this.#glide = glide;
    last.onfinish = () => {
      if (this.#glide === glide) {
        this.#glide = null;
      }
    };
  }

  /** What shows is where it is laid out. */
  #land(): void {
    for (const row of this.#glide?.rows ?? []) {
      row.cancel();
    }
    this.#glide = null;
  }

  #listen(scroller: HTMLElement | null): void {
    if (this.#scroller === scroller) {
      return;
    }
    for (const type of ["wheel", "keydown", "pointerdown", "touchmove"]) {
      this.#scroller?.removeEventListener(type, this.#input);
      scroller?.addEventListener(type, this.#input, { passive: true });
    }
    this.#scroller = scroller;
  }

  /**
   * Hears of the reader's input before it moves anything: more content could
   * come in between and take the scroller to its end. What still glides stays
   * where it is, as a scroll position from then on. A finger moves what it
   * touches by itself, so there the rest of the glide just runs out.
   */
  readonly #input = (event: Event) => {
    const scroller = this.#scroller;
    if (scroller === null) {
      return;
    }
    if (event.type === "touchmove") {
      this.#asked = performance.now();
      return;
    }
    // Down at the end moves nothing, but the reader is back.
    if (event instanceof WheelEvent && event.deltaY > 0) {
      if (bottomGap(scroller) < 1) {
        this.#turned = false;
      }
      return;
    }
    // At the top there is nowhere up to go, and less than a pixel, a zoom, or
    // what a box inside takes for itself, moves nothing here.
    if (
      scroller.scrollTop <= 0 ||
      !(event instanceof WheelEvent
        ? event.deltaY <= -1 && !event.ctrlKey
        : event instanceof KeyboardEvent
          ? UP[event.key] === true || (event.key === " " && event.shiftKey)
          : // A press on the scrollbar, beside the content.
            event instanceof MouseEvent &&
            event.target === scroller &&
            event.offsetX >= scroller.clientWidth) ||
      keptInside(event, scroller)
    ) {
      return;
    }
    this.#asked = performance.now();
    if (!(this.#writing || this.running)) {
      return;
    }
    this.#turned = true;
    const { by } = this.#motion();
    if (by > 0 && by <= scroller.scrollTop) {
      this.#land();
      this.#top = 0;
      scroller.scrollTop -= by;
    }
  };
}
