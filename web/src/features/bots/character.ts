import { Act, type Part, type Role } from "./act";
import type { Detail } from "./body";
import { build, isLarge, pictures, type Built, type Pictures } from "./build";
import { faceParts, type FaceParts } from "./face";
import { drawFigure, FADED, placedAbout, type Figure } from "./figure";
import { sheetOf } from "./figureBitmap";
import type { Mood } from "./mood";
import { Life } from "./life";
import { frames, moveOf, scaleOf, transformOf, type Place } from "./motion";
import type { Pose } from "./poses";
import { crowded, waitForTurn, watch, type Watch } from "./stage";

/** Milliseconds between the keyframes of a change. */
const STEP = 1000 / 60;
/**
 * The same for any but a large figure, also between the pictures of its face.
 * Many can be on a page, so all of them draw theirs at the same moments.
 */
const PACE = 33;
/**
 * How much longer a change is drawn up than it lasts, for a page too busy to
 * start the loops in time.
 */
const SPARE = 200;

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

/** A number from 0 to 1 that is always the same for a text. */
function beatOf(text: string): number {
  let h = 2166136261;
  for (const char of text) {
    h = Math.imul(h ^ (char.codePointAt(0) ?? 0), 16777619);
  }
  return (h >>> 0) / 2 ** 32;
}

/** An animation and when it began, by the figure's clock. */
interface Playing {
  readonly animation: Animation;
  readonly from: number;
}

/** What is to play, and when it began. */
interface Plan {
  readonly keys: readonly Keyframe[];
  readonly from: number;
  readonly timing: KeyframeAnimationOptions;
}

/** A blink since `from`, `slow` times as long as most, of one eye or both. */
interface Blink {
  readonly from: number;
  readonly slow: number;
  readonly only: number | undefined;
  readonly again: boolean;
}

/** Milliseconds for which the eyes of a bitmap are shut. */
const SHUT = 130;

const ease = (t: number) => 1 - Math.pow(1 - t, 3);

/** How far the eyes are closed `at` milliseconds into a blink. */
function closing(at: number): number {
  if (at <= 0 || at >= 250) return 0;
  if (at < 75) return ease(at / 75);
  return at < 120 ? 1 : 1 - ease((at - 120) / 130);
}

/** What a part plays: the rig and its squash as one element, each its own. */
function styleOf(part: Part, place: Place): Keyframe {
  switch (part) {
    case "rig":
      return moveOf(place);
    case "squash":
      return scaleOf(place);
    case "ground":
      return { transform: transformOf(place), opacity: place.o };
    case "gaze":
    case "say":
      return { transform: transformOf(place, "px") };
    default:
      return { transform: transformOf(place) };
  }
}

const at = ({ offset }: Keyframe) => offset ?? 0;

/**
 * Without what stays the same, if anything is left: that must not play, as the
 * browser would work it out on the page's own thread, every frame.
 */
function changes(keys: readonly Keyframe[]): Keyframe[] | undefined {
  const [first = {}] = keys;
  const still = Object.keys(first).filter(
    (name) =>
      name !== "offset" &&
      name !== "easing" &&
      keys.every((key) => key[name] === first[name]),
  );
  const moves = keys.map((key) =>
    Object.fromEntries(
      Object.entries(key).filter(([name]) => !still.includes(name)),
    ),
  );
  return Object.keys(moves[0] ?? {}).some(
    (name) => name !== "offset" && name !== "easing",
  )
    ? moves
    : undefined;
}

/**
 * One bot's character as elements in `host`, which move while they are in
 * view. Styles are set by script, as the engine's policy allows no style
 * attribute in markup.
 *
 * What it does is an `Act`, worked out by numbers. While one act turns into
 * the next, each part plays keyframes of the mix and the face is drawn frame
 * by frame; from then on the browser alone plays the loops of that mood.
 */
export class Character {
  readonly #host: HTMLElement;
  readonly #id: string;
  readonly #first: Mood;
  readonly #watch: Watch | undefined;
  /** What it does besides its mood, and whether it smiles for it. */
  readonly life: Life;
  #smiling = false;
  #removed = false;
  /** What the figure was drawn for. */
  #key = "";
  #figure: Figure | undefined;
  #mood: Mood;
  #onRest: (() => void) | undefined;
  /** What it shows, which may not be all of the above yet. */
  #act: Act | undefined;
  #built: Built | undefined;
  /** The face it has drawn: of this pose, with the eyes this far closed. */
  #parts: FaceParts = {};
  #pose: Pose | undefined;
  #shut = 0;
  #front = "";
  /** The bitmaps it is to show while its face holds still, and once it does. */
  #wanted = "";
  #pictures: Pictures | undefined;
  #blink: Blink | undefined;
  #timer: number | undefined;
  /** Calls off the next picture of the face. */
  #skip: (() => void) | undefined;
  #lifted = false;
  #frozen = false;
  #playing: readonly Playing[] = [];
  /** Its clock stands at `#held`, or began when the page's was at `#zero`. */
  #held: number | undefined = 0;
  #zero = 0;

  /** `first` is the mood it shows before the one it is told. */
  constructor(host: HTMLElement, id: string, first: Mood) {
    this.#host = host;
    this.#id = id;
    this.#first = first;
    this.#mood = first;
    this.life = new Life((on) => {
      this.#smiling = on;
      const act = this.#act;
      if (act) this.#put(this.#poseOf(act, this.#now), 0);
    });
    this.#watch = watch(host, this.#update);
  }

  /**
   * Shows the figure of `words` (see figureWords) in a mood, from whatever it
   * shows now. With `onRest` it comes to rest as the still picture of that
   * mood, and then calls it.
   */
  show(words: string, detail: Detail, mood: Mood, onRest?: () => void) {
    this.#mood = mood;
    this.#onRest = onRest;
    const key = `${detail} ${words}`;
    if (key !== this.#key) {
      const before = this.#figure;
      const figure = drawFigure(this.#id, words, detail);
      if (!figure) return;
      // The temperament is the last word, and all that is not drawn.
      const same =
        before !== undefined &&
        key.slice(0, -figure.temper.id.length) ===
          this.#key.slice(0, -before.temper.id.length);
      this.#key = key;
      this.#figure = figure;
      this.#act ??= this.#still(figure, this.#first);
      if (!same) this.#draw(figure, this.#act);
    }
    this.#update();
  }

  remove() {
    this.#removed = true;
    this.#wanted = "";
    this.life.stop();
    this.#watch?.stop();
    this.#stop();
    this.#host.replaceChildren();
  }

  /** The milliseconds it has spent in view. */
  get #now(): number {
    return this.#held ?? performance.now() - this.#zero;
  }

  #still(figure: Figure, mood: Mood): Act {
    return new Act({ figure, mood, live: false, crowd: false }, this.#now);
  }

  /** Its face now: what its act says, or a smile of its own. */
  #poseOf(act: Act, now: number): Pose {
    return this.#smiling ? act.figure.pose("done") : act.pose(now);
  }

  /** Does what is wanted of it as far as anyone can see it. */
  readonly #update = () => {
    const [act, figure, mood] = [this.#act, this.#figure, this.#mood];
    const cue = this.#watch?.cue() ?? "never";
    if (this.#removed || !act || !figure || cue === "wait") return;
    this.life.update(
      cue === "go" && this.#onRest === undefined,
      mood,
      figure.temper.id,
    );
    if (cue === "freeze") {
      this.#lift(false);
      this.#freeze(act);
      return;
    }
    this.#thaw(act);
    this.#lift(cue === "go" || cue === "hold");
    const live = this.#onRest === undefined;
    const crowd = !isLarge(figure) && crowded();
    const same = act.figure === figure && act.mood === mood;
    const rests = same && !act.live && !act.changing;
    if (cue === "go") {
      this.#resume(act);
      if (!same || act.live !== live || (live && act.crowd !== crowd)) {
        this.#change({ figure, mood, live, crowd }, act);
      }
      if (live) this.#waitToBlink();
      this.#run();
    } else if (rests || (cue === "hold" && same && (live || !act.live))) {
      this.#pause();
    } else {
      // Nobody sees how it gets there, or nobody wants to.
      this.#stop();
      if (!same) this.#unfold();
      const next = this.#still(figure, mood);
      this.#act = next;
      this.#stand(next, 0);
      this.#put(next.pose(this.#now), 0);
      this.#turnFace(next, this.#now);
    }
    this.#report();
    this.#fold();
  };

  /** Says so once it rests as the still picture it was asked for. */
  #report() {
    const act = this.#act;
    if (!act || act.live || act.changing || this.#blink) return;
    if (act.figure === this.#figure && act.mood === this.#mood) {
      this.#onRest?.();
    }
  }

  #pause() {
    if (this.#held !== undefined) return;
    const now = this.#now;
    this.#held = now;
    this.#wake();
    clearTimeout(this.#timer);
    this.#timer = undefined;
    this.#wink(false);
    for (const { animation, from } of this.#playing) {
      animation.pause();
      animation.currentTime = now - from;
    }
  }

  #resume(act: Act) {
    if (this.#held === undefined) return;
    this.#zero = performance.now() - this.#held;
    this.#held = undefined;
    if (this.#playing.length === 0) this.#start(act);
    for (const { animation, from } of this.#playing) {
      animation.play();
      animation.startTime = this.#zero + from;
    }
  }

  /**
   * Stands where it is, without animations or layers. What is wanted of it
   * meanwhile waits until it goes on.
   */
  #freeze(act: Act) {
    if (this.#frozen) return;
    this.#frozen = true;
    this.#pause();
    const now = this.#now;
    for (const [part, element] of this.#built?.moving ?? []) {
      if (!act.moves(part) || !(element instanceof HTMLElement)) continue;
      Object.assign(element.style, styleOf(part, act.place(part, now)));
    }
    this.#play([]);
    // Not with its eyes shut.
    this.#blink = undefined;
    this.#put(act.pose(now), 0);
  }

  #thaw(act: Act) {
    if (!this.#frozen) return;
    this.#frozen = false;
    for (const element of this.#built?.moving.values() ?? []) {
      if (!(element instanceof HTMLElement)) continue;
      const { style } = element;
      style.transform = style.translate = style.rotate = style.scale = "";
      style.opacity = "";
    }
    this.#stand(act, 0);
  }

  /** Ends all that moves. */
  #stop() {
    this.#pause();
    this.#play([]);
    this.#blink = undefined;
  }

  /** Plays these instead of what played before, without a frame between. */
  #play(next: readonly Playing[]) {
    const before = this.#playing;
    for (const { animation, from } of next) {
      // To the clock, so that it shows what `Act` says of this moment.
      animation.startTime = this.#zero + from;
    }
    this.#playing = next;
    for (const { animation } of before) animation.cancel();
  }

  /** Layers of their own for the compositor: what moves is not painted again. */
  #lift(on: boolean) {
    this.#lifted = on;
    const layers = this.#pictures
      ? [this.#pictures.layer]
      : (this.#built?.layers ?? []);
    for (const { style } of layers) {
      style.willChange = on ? "transform" : "";
    }
  }

  #draw(figure: Figure, act: Act) {
    const now = this.#now;
    [this.#pose, this.#shut] = [act.pose(now), 0];
    this.#parts = faceParts(figure.room, this.#pose);
    this.#built = build(this.#id, figure, this.#parts);
    this.life.bind(this.#built, figure.room.detail);
    [this.#pictures, this.#wanted] = [undefined, ""];
    this.#front = "";
    this.#turnFace(act, now);
    this.#lift(this.#lifted);
    this.#stand(act, 0);
    this.#host.replaceChildren(...this.#built.all);
  }

  /**
   * Shows a figure whose face holds still as bitmaps, if it is one of many or
   * out of view. Only the way it is drawn differs.
   */
  #fold() {
    const act = this.#act;
    if (!act || !this.#watch || !this.#folds(act)) return;
    const key = `${this.#key} ${act.mood}`;
    if (key === this.#wanted) return;
    this.#wanted = key;
    const [detail = "", ...words] = this.#key.split(" ");
    sheetOf(words.join(" "), detail as Detail, act.mood)
      .then(pictures)
      .then((made) => {
        const [now, built] = [this.#act, this.#built];
        if (key !== this.#wanted || !now || !built || !this.#folds(now)) return;
        this.#pictures = made;
        this.#lift(this.#lifted);
        built.layers[0]?.replaceWith(made.layer);
        built.all[0].replaceWith(made.ground);
      })
      // It can stay as elements where there are no bitmaps.
      .catch(() => undefined);
  }

  #folds(act: Act): boolean {
    return (
      !isLarge(act.figure) &&
      !act.changing &&
      !this.#blink &&
      !this.#onRest &&
      (act.crowd || !act.live)
    );
  }

  /** Back to elements, which its face needs to change. */
  #unfold() {
    this.#wanted = "";
    const [made, built] = [this.#pictures, this.#built];
    if (!made || !built) return;
    this.#pictures = undefined;
    this.#lift(this.#lifted);
    if (built.layers[0]) made.layer.replaceWith(built.layers[0]);
    made.ground.replaceWith(built.all[0]);
  }

  /** Shuts or opens the eyes of the bitmaps. */
  #wink(shut: boolean) {
    if (!this.#pictures) return;
    this.#pictures.open.style.visibility = shut ? "hidden" : "";
    this.#pictures.shut.style.visibility = shut ? "" : "hidden";
  }

  /** In a flat figure the face goes about the body as an attribute has it. */
  #turnFace(act: Act, now: number) {
    const [part, figure] = [this.#built?.parts.get("front"), this.#figure];
    if (!part || !figure) return;
    const [head, drift] = [act.place("head", now), act.place("drift", now)];
    const front = placedAbout(
      {
        x: ((head.x + drift.x) / 100) * 64,
        y: ((head.y + drift.y) / 100) * 64,
        turn: head.r,
        sx: 1,
        sy: 1,
      },
      figure.middle,
    );
    if (front === this.#front) return;
    this.#front = front;
    part.setAttribute("transform", front);
  }

  /** Where the whole pastry and its face are in this mood once nothing plays. */
  #stand(act: Act, time: number) {
    if (!this.#built) return;
    const { stance, head } = this.#built;
    stance.style.transform = transformOf(act.base("stance"));
    if (head) head.style.transform = transformOf(act.base("head"));
    const { style } = this.#host;
    const { saturate, contrast, opacity } = FADED;
    const faded = act.mood === "offline";
    const by = `${String(Math.round(time))}ms`;
    style.transition = time > 0 ? `filter ${by}, opacity ${by}` : "none";
    style.filter = faded
      ? `saturate(${String(saturate)}) contrast(${String(contrast)})`
      : "";
    style.opacity = faded ? String(opacity) : "";
  }

  /** Calls off the next picture, which may be a long wait away. */
  #wake() {
    this.#skip?.();
    this.#skip = undefined;
  }

  /** Turns from `before`, wherever it is by now, to another act. */
  #change(role: Role, before: Act) {
    this.#wake();
    // Bitmaps of the same face stay, as when it only comes into view.
    if (role.mood !== before.mood || !role.crowd) this.#unfold();
    const beat = beatOf(this.#id + this.#key);
    const act = new Act({ ...role, beat }, this.#now, before);
    this.#act = act;
    this.#start(act);
    // Over a little before, as a still picture may take its place then.
    this.#stand(act, (act.until - act.from) * 0.8);
  }

  /** Plays an act from where the clock is, first how it takes over. */
  #start(act: Act) {
    if (act.changing) this.#turn(act);
    else this.#loop(act);
  }

  #turn(act: Act) {
    const { from, until } = act;
    const step = isLarge(act.figure) ? STEP : PACE;
    const steps = Math.ceil((until - from + SPARE) / step);
    this.#playAll(function* (part) {
      if (!act.moves(part)) return;
      const keys = Array.from({ length: steps + 1 }, (_, index) => ({
        offset: index / steps,
        ...styleOf(part, act.place(part, from + index * step)),
      }));
      yield { keys, from, timing: { duration: steps * step, fill: "both" } };
    });
  }

  /** The loops of its act alone, exactly where the change left them. */
  #loop(act: Act) {
    this.#playAll(function* (part) {
      for (const { loop, measure, from, time } of act.tracks.get(part) ?? []) {
        yield {
          keys: frames(loop, measure, (place) => styleOf(part, place)),
          from,
          timing: { duration: time, iterations: loop.once ? 1 : Infinity },
        };
      }
    });
  }

  #playAll(plan: (part: Part) => Iterable<Plan>) {
    const plans = new Map<string, Plan & { readonly element: Element }>();
    for (const [part, element] of this.#built?.moving ?? []) {
      for (const { keys, from, timing } of plan(part)) {
        const moves = changes(keys);
        if (!moves) continue;
        // What one element does in the same time is one animation, half the
        // work of two.
        const own = element === this.#built?.moving.get("rig") ? "rig" : part;
        const key = [own, from, timing.duration, timing.iterations].join();
        const before = plans.get(key)?.keys ?? [];
        const all = [...before, ...moves].sort((a, b) => at(a) - at(b));
        plans.set(key, { element, keys: all, from, timing });
      }
    }
    this.#play(
      Array.from(plans.values(), ({ element, keys, from, timing }) => ({
        animation: element.animate([...keys], timing),
        from,
      })),
    );
  }

  /** Changes what differs of the face, by attributes and never elements. */
  #put(pose: Pose, blink: number, only?: number) {
    if (!this.#figure || (pose === this.#pose && blink === this.#shut)) return;
    [this.#pose, this.#shut] = [pose, blink];
    const before = this.#parts;
    this.#parts = faceParts(this.#figure.room, pose, blink, only);
    for (const [name, attributes] of Object.entries(this.#parts)) {
      const part = this.#built?.parts.get(name);
      if (!part) continue;
      for (const [key, value] of Object.entries(attributes)) {
        if (before[name]?.[key] !== value) part.setAttribute(key, value);
      }
    }
  }

  /** Draws the face again and again while a change or a blink lasts. */
  #run() {
    const act = this.#act;
    if (this.#skip || !act || this.#held !== undefined) return;
    const busy = act.changing || this.#blink !== undefined;
    if (isLarge(act.figure)) {
      if (!busy) return;
      const frame = requestAnimationFrame(this.#tick);
      this.#skip = () => {
        cancelAnimationFrame(frame);
      };
      return;
    }
    let wait = busy ? 0 : act.glance(this.#now);
    if (this.#pictures) wait = act.changing ? act.until - this.#now : Infinity;
    if (wait === Infinity) return;
    const pace = PACE * (act.changing && !act.crowd ? 1 : 2);
    const timer = setTimeout(
      () => {
        this.#tick(performance.now());
      },
      wait + pace - ((performance.now() + wait) % pace),
    );
    this.#skip = () => {
      clearTimeout(timer);
    };
  }

  readonly #tick = (time: number) => {
    this.#skip = undefined;
    const act = this.#act;
    if (!act) return;
    const now = time - this.#zero;
    if (act.changing && now >= act.until) {
      act.settle();
      this.#loop(act);
    }
    const blink = this.#blink;
    const at = blink ? (now - blink.from) / blink.slow : 0;
    if (!this.#pictures) {
      this.#put(this.#poseOf(act, now), closing(at), blink?.only);
      this.#turnFace(act, now);
    }
    if (blink && at >= 250) {
      this.#blink = undefined;
      if (blink.again) {
        this.#timer = window.setTimeout(() => {
          this.#blinkOnce(false, blink.only);
        }, 90);
      } else if (act.live) this.#waitToBlink();
    }
    this.#run();
    this.#report();
    this.#fold();
  };

  #waitToBlink() {
    const range = BLINKS[this.#mood];
    if (this.#timer !== undefined || this.#blink || !range || !this.#figure) {
      return;
    }
    const { every, twice, solo = 0 } = this.#figure.temper.blink;
    // Squared, so most waits are short and some are long.
    const wait = range[0] + (range[1] - range[0]) * Math.random() ** 2;
    const only =
      Math.random() < solo ? Math.floor(Math.random() * 2) : undefined;
    this.#timer = window.setTimeout(() => {
      if (!this.#act?.crowd) {
        this.#blinkOnce(Math.random() < twice, only);
        return;
      }
      this.#timer = window.setTimeout(this.#blinkInCrowd, waitForTurn());
    }, every * wait);
  }

  /** Only between two bitmaps, or not at all. */
  readonly #blinkInCrowd = () => {
    this.#wink(true);
    this.#timer = window.setTimeout(() => {
      this.#timer = undefined;
      this.#wink(false);
      this.#waitToBlink();
    }, SHUT);
  };

  #blinkOnce(again: boolean, only: number | undefined) {
    this.#timer = undefined;
    const [act, figure] = [this.#act, this.#figure];
    // Its mood may have closed them meanwhile.
    if (!act?.live || !figure || !BLINKS[act.mood]) return;
    const { mood } = act;
    const slow = mood === "stopped" ? 3.4 : mood === "blocked" ? 1.7 : 1;
    this.#wake();
    this.#blink = {
      from: this.#now,
      slow: slow / figure.temper.blink.speed,
      only,
      again,
    };
    this.#run();
  }
}
