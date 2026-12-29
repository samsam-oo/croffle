import type { Detail } from "./body";
import { face, faceParts, type FaceParts } from "./face";
import { drawFigure, FADED, type Figure, type Placement } from "./figure";
import type { Mood } from "./mood";
import { after, breathe, frames, MOVES, under, type Loop } from "./motion";
import { poseBetween, type Pose } from "./poses";
import { habitOf } from "./temperaments";

const REDUCED_MOTION = "(prefers-reduced-motion: reduce)";

/** Milliseconds from one mood to another, and back to rest before a move. */
const MORPH = 420;
const SETTLE = 240;

/** Milliseconds between blinks, at least and at most. Closed eyes have none. */
const BLINKS: Readonly<
  Partial<Record<Mood, readonly [least: number, most: number]>>
> = {
  idle: [1900, 6400],
  thinking: [2600, 6000],
  working: [3200, 7600],
  asking: [2200, 5600],
  waiting: [1700, 4800],
  blocked: [3200, 7000],
  stopped: [6000, 11000],
};

/** An element at rest, as its computed style may say it. */
const AT_REST = "matrix(1, 0, 0, 1, 0, 0)";

interface Elements {
  readonly stance: HTMLElement;
  readonly head: HTMLElement;
  /** What moves on its own. */
  readonly ground: HTMLElement;
  readonly rig: HTMLElement;
  readonly squash: HTMLElement;
  readonly hat: HTMLElement;
  readonly drift: HTMLElement;
  readonly gaze: Element;
  readonly say: Element;
  /** The parts of the face by their `data-part`. */
  readonly parts: ReadonlyMap<string, Element>;
}

const ease = (t: number) => 1 - Math.pow(1 - t, 3);

const percent = (units: number) => `${((units / 64) * 100).toFixed(3)}%`;

/** A span as large as the figure, around what moves with it. */
function span(...inside: readonly Node[]): HTMLElement {
  const made = document.createElement("span");
  made.className = "absolute inset-0 block";
  made.append(...inside);
  return made;
}

/** One layer. Parsed as a document of its own, so nothing in it could run. */
function layer(inside: string): Element {
  const { documentElement: svg } = new DOMParser().parseFromString(
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">${inside}</svg>`,
    "image/svg+xml",
  );
  // A layer of its own for the compositor: what moves is not painted again.
  svg.setAttribute(
    "class",
    "absolute inset-0 block h-full w-full overflow-visible motion-safe:will-change-transform",
  );
  return svg;
}

/**
 * One bot's character as elements in `host`, which move while they are in
 * view. Styles are set by script, as the engine's policy allows no style
 * attribute in markup.
 */
export class Character {
  readonly #host: HTMLElement;
  readonly #id: string;
  readonly #calm: MediaQueryList | undefined;
  readonly #view: IntersectionObserver | undefined;
  readonly #size: ResizeObserver | undefined;
  #seen = false;
  /** How far it moves for its size, and whether it turns while it does. */
  #reach = 1;
  /** What the figure was drawn for. */
  #key = "";
  #mood: Mood = "idle";
  #figure: Figure | undefined;
  #elements: Elements | undefined;
  #pose: Pose | undefined;
  #parts: FaceParts = {};
  #blink = 0;
  #timer = 0;
  #frame = 0;
  #loops: Animation[] = [];

  constructor(host: HTMLElement, id: string) {
    this.#host = host;
    this.#id = id;
    // Without these, as in tests, it holds still.
    if (
      typeof host.animate !== "function" ||
      typeof IntersectionObserver === "undefined" ||
      typeof ResizeObserver === "undefined" ||
      !("matchMedia" in window)
    ) {
      return;
    }
    this.#calm = window.matchMedia(REDUCED_MOTION);
    this.#calm.addEventListener("change", this.#update);
    document.addEventListener("visibilitychange", this.#update);
    this.#view = new IntersectionObserver((changes) => {
      this.#seen = changes.at(-1)?.isIntersecting ?? false;
      this.#update();
    });
    this.#view.observe(host);
    this.#size = new ResizeObserver((changes) => {
      const width = changes.at(-1)?.contentRect.width ?? 0;
      // Large jumps are for a large figure; a small one just bobs.
      const reach = width >= 72 ? 1 : width >= 30 ? 0.6 : 0.3;
      if (reach === this.#reach) return;
      this.#reach = reach;
      if (this.#loops.length > 0) this.#move(true);
    });
    this.#size.observe(host);
  }

  /**
   * Shows the figure of `words` (see figureWords) in a mood. Another mood or
   * temperament blends in; any other change draws it anew.
   */
  show(words: string, detail: Detail, mood: Mood) {
    const key = `${detail} ${words}`;
    if (key === this.#key && mood === this.#mood) return;
    const before = this.#figure;
    const figure =
      key === this.#key ? before : drawFigure(this.#id, words, detail);
    if (!figure) return;
    // The temperament is the last word, and all that is not drawn.
    const same =
      before !== undefined &&
      key.slice(0, -figure.temper.id.length) ===
        this.#key.slice(0, -before.temper.id.length);
    this.#key = key;
    this.#figure = figure;
    this.#mood = mood;
    if (same) this.#blend(figure);
    else this.#draw(figure, detail);
    this.#stand(figure);
    this.#move();
  }

  remove() {
    this.#calm?.removeEventListener("change", this.#update);
    document.removeEventListener("visibilitychange", this.#update);
    this.#view?.disconnect();
    this.#size?.disconnect();
    this.#rest();
    cancelAnimationFrame(this.#frame);
    this.#host.replaceChildren();
  }

  get #running() {
    return this.#seen && !document.hidden && this.#calm?.matches === false;
  }

  /** Runs, or rests as it is, by whether anyone can see it. */
  readonly #update = () => {
    clearTimeout(this.#timer);
    if (this.#calm?.matches !== false) {
      this.#rest();
    } else if (!this.#running) {
      for (const loop of this.#loops) {
        if (loop.playState === "running") loop.pause();
      }
    } else if (this.#loops.length === 0) {
      this.#move();
    } else {
      for (const loop of this.#loops) {
        if (loop.playState === "paused") loop.play();
      }
      this.#waitToBlink();
    }
  };

  #draw(figure: Figure, detail: Detail) {
    const { frame, seat, room, glaze, covered, feet, middle } = figure;
    this.#pose = figure.pose(this.#mood);
    this.#blink = 0;
    this.#parts = faceParts(room, this.#pose);
    const framed = (inside: string) =>
      layer(`<g transform="${frame}">${inside}</g>`);
    const features = framed(
      `${figure.lenses}<g transform="${seat}">${face(this.#id, glaze, detail, covered, this.#parts)}</g>`,
    );
    const ground = span(framed(figure.ground));
    // Eyewear is apart from the face, as its shadow is not to be painted
    // again whenever an eye moves.
    const drift = span(
      features,
      ...(figure.eyewear ? [framed(figure.eyewear)] : []),
    );
    const head = span(drift);
    const hat = span(...(figure.hat ? [framed(figure.hat)] : []));
    const squash = span(framed(figure.body), head, hat);
    const rig = span(squash);
    const stance = span(rig);
    for (const each of [ground, stance, rig, squash, hat]) {
      each.style.transformOrigin = feet.map(percent).join(" ");
    }
    for (const each of [head, drift]) {
      each.style.transformOrigin = middle.map(percent).join(" ");
    }
    const parts = new Map(
      Array.from(features.querySelectorAll("[data-part]"), (part) => [
        part.getAttribute("data-part") ?? "",
        part,
      ]),
    );
    const [gaze, say] = [parts.get("gaze"), parts.get("say")];
    if (!gaze || !say) return;
    this.#rest();
    cancelAnimationFrame(this.#frame);
    this.#elements = {
      stance,
      head,
      ground,
      rig,
      squash,
      hat,
      drift,
      gaze,
      say,
      parts,
    };
    this.#host.replaceChildren(ground, stance);
  }

  /** Puts the whole pastry and its face where they are in this mood. */
  #stand(figure: Figure) {
    if (!this.#elements) return;
    const { stance, head } = this.#elements;
    const time = `${String(Math.round(this.#morph(figure)))}ms`;
    const place = (element: HTMLElement, to: Placement, curve: string) => {
      element.style.transition = `transform ${time} ${curve}`;
      element.style.transform = `translate(${percent(to.x)}, ${percent(to.y)}) rotate(${String(to.turn)}deg) scale(${String(to.sx)}, ${String(to.sy)})`;
    };
    place(stance, figure.stance(this.#mood), "cubic-bezier(.3, 1.5, .5, 1)");
    place(head, figure.head(this.#mood), "cubic-bezier(.2, 0, 0, 1)");
    const { style } = this.#host;
    const { saturate, contrast, opacity } = FADED;
    const faded = this.#mood === "offline";
    style.transition = "filter 400ms, opacity 400ms";
    style.filter = faded
      ? `saturate(${String(saturate)}) contrast(${String(contrast)})`
      : "";
    style.opacity = faded ? String(opacity) : "";
  }

  #morph({ temper }: Figure): number {
    return MORPH / temper.tempo ** 0.6;
  }

  /** Changes what differs of the face, by attributes and never elements. */
  #put(pose: Pose, blink: number, only?: number) {
    if (!this.#figure) return;
    this.#pose = pose;
    this.#blink = blink;
    const before = this.#parts;
    this.#parts = faceParts(this.#figure.room, pose, blink, only);
    for (const [name, attributes] of Object.entries(this.#parts)) {
      const part = this.#elements?.parts.get(name);
      if (!part) continue;
      for (const [key, value] of Object.entries(attributes)) {
        if (before[name]?.[key] !== value) part.setAttribute(key, value);
      }
    }
  }

  /** Calls `step` with the milliseconds since the first frame until it is over. */
  #animate(step: (time: number) => boolean) {
    cancelAnimationFrame(this.#frame);
    let start: number | undefined;
    const tick = (now: number) => {
      start ??= now;
      if (step(now - start)) this.#frame = requestAnimationFrame(tick);
    };
    this.#frame = requestAnimationFrame(tick);
  }

  /** The face blends into the mood's from whatever it shows now. */
  #blend(figure: Figure) {
    cancelAnimationFrame(this.#frame);
    const [from, to, blink] = [
      this.#pose,
      figure.pose(this.#mood),
      this.#blink,
    ];
    if (!from || !this.#running) {
      this.#put(to, 0);
      return;
    }
    const time = this.#morph(figure);
    this.#animate((now) => {
      const by = ease(Math.min(1, now / time));
      this.#put(poseBetween(from, to, by), blink * (1 - by));
      return now < time;
    });
  }

  #waitToBlink() {
    clearTimeout(this.#timer);
    const range = BLINKS[this.#mood];
    if (!range || !this.#figure || !this.#running) return;
    const { every, twice, solo = 0 } = this.#figure.temper.blink;
    // Squared, so most waits are short and some are long.
    const wait = range[0] + (range[1] - range[0]) * Math.random() ** 2;
    const only =
      Math.random() < solo ? Math.floor(Math.random() * 2) : undefined;
    this.#timer = window.setTimeout(() => {
      this.#blinkOnce(Math.random() < twice, only);
    }, every * wait);
  }

  #blinkOnce(again: boolean, only?: number) {
    const [pose, figure] = [this.#pose, this.#figure];
    if (!pose || !figure) return;
    const slow =
      this.#mood === "stopped" ? 3.4 : this.#mood === "blocked" ? 1.7 : 1;
    const by = slow / figure.temper.blink.speed;
    const [shut, open, end] = [75 * by, 120 * by, 250 * by];
    this.#animate((now) => {
      if (now < end) {
        const closed =
          now < shut
            ? ease(now / shut)
            : now < open
              ? 1
              : 1 - ease((now - open) / (end - open));
        this.#put(pose, closed, only);
        return true;
      }
      this.#put(pose, 0);
      if (again) {
        this.#timer = window.setTimeout(() => {
          this.#blinkOnce(false, only);
        }, 90);
      } else {
        this.#waitToBlink();
      }
      return false;
    });
  }

  /** Stops all that moves on its own. */
  #rest() {
    clearTimeout(this.#timer);
    for (const loop of this.#loops) loop.cancel();
    this.#loops = [];
  }

  /**
   * Brings every part to rest from wherever it is, then starts what it does
   * in this mood; if it is `settled` already, without what it does once.
   */
  #move(settled = false) {
    const [figure, elements] = [this.#figure, this.#elements];
    if (!figure || !elements || !this.#running) {
      this.#rest();
      return;
    }
    const { temper, roam } = figure;
    const habit = habitOf(temper, this.#mood);
    const { rig, squash, drift, gaze } = habit ?? MOVES[this.#mood];
    // Its own moves are already drawn to its measure.
    const [far, fast] = habit ? [1, 1] : [temper.amp, temper.tempo];
    const jump = far * this.#reach;
    const look = far * roam;
    const plans: readonly (readonly [
      element: Element,
      loop: Loop | undefined,
      amp: number,
      unit: "%" | "px",
    ])[] = [
      [elements.ground, rig && under(rig), jump, "%"],
      [elements.rig, rig, jump, "%"],
      [elements.squash, squash, jump, "%"],
      [elements.hat, rig && after(rig), jump, "%"],
      [elements.drift, drift, look, "%"],
      [elements.gaze, gaze, look, "px"],
      // A glance takes the mouth along, or the face would come apart.
      [elements.say, gaze, look * 0.8, "px"],
    ];
    const now = plans.map(([element]) => {
      const { transform, opacity } = getComputedStyle(element);
      return { transform, opacity };
    });
    this.#rest();
    const turn = this.#reach < 0.6 ? 0 : 1;
    plans.forEach(([element, loop, amp, unit], index) => {
      const { transform = "none", opacity = "1" } = now[index] ?? {};
      const away = transform !== "none" && transform !== AT_REST;
      if (away) {
        this.#loops.push(
          element.animate(
            [
              { transform, opacity },
              { transform: "none", opacity: 1 },
            ],
            { duration: SETTLE, easing: "ease-out" },
          ),
        );
      }
      if (!loop || (settled && loop.once)) return;
      this.#loops.push(
        element.animate(frames(loop, amp, unit, turn), {
          duration: loop.time / fast,
          delay: away || loop.once ? SETTLE : 0,
          iterations: loop.once ? 1 : Infinity,
        }),
      );
    });
    if (this.#mood === "done") {
      // After its one hop, a finished bot just breathes.
      const { keys, time } = breathe(0.989, 1.022, 3800);
      const hop = settled ? 0 : (rig?.time ?? 0) / fast + 200;
      this.#loops.push(
        elements.squash.animate(frames({ keys, time }, 1, "%", 1), {
          duration: time / temper.tempo,
          delay: SETTLE + hop,
          iterations: Infinity,
        }),
      );
    }
    this.#waitToBlink();
  }
}
