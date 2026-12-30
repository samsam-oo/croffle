const REDUCED_MOTION = "(prefers-reduced-motion: reduce)";
/** On a pane that another covers; see `parkPane` in ui/paneSlide.ts. */
const PARKED = "data-parked";

/**
 * What a figure may do: `go`; `hold` where it is, under another pane or in a
 * page out of sight; `freeze` there, as one of many in a list that scrolls; be
 * `away`, scrolled out of view; `wait` for the first word on whether anybody
 * can see it; or `never` move, as the user or the browser has it.
 */
export type Cue = "go" | "hold" | "freeze" | "away" | "wait" | "never";

interface Watched {
  /** Unknown at first. */
  seen?: boolean;
  readonly changed: () => void;
}

/** All figures there are, which share what tells them when to move. */
const watched = new Map<Element, Watched>();

/** More in view, or in what scrolls, have to do with less. */
const CROWD = 6;

/** What scrolls with a crowd in it, and when it last did. */
const scrolled = new Map<Node, number>();
/** Milliseconds without a scroll until that is over. */
const REST = 120;
let rests = 0;

const scrolls = (host: Element) => {
  for (const node of scrolled.keys()) if (node.contains(host)) return true;
  return false;
};

/**
 * A list that scrolls needs the page's time for itself. A chat that follows a
 * reply scrolls all the time, but only a few in it move, and go on.
 */
function onScroll({ target }: Event) {
  if (!(target instanceof Node)) return;
  const known = scrolled.has(target);
  if (!known) {
    let count = 0;
    for (const [host, { seen }] of watched) {
      if (seen && target.contains(host)) count += 1;
    }
    if (count <= CROWD) return;
  }
  scrolled.set(target, performance.now());
  if (known) return;
  tell(target);
  if (scrolled.size === 1) rests = window.setTimeout(endScroll, REST);
}

function endScroll() {
  const now = performance.now();
  let next = Infinity;
  for (const [node, last] of scrolled) {
    if (now - last < REST) next = Math.min(next, last + REST - now);
    else {
      scrolled.delete(node);
      tell(node);
    }
  }
  if (scrolled.size > 0) rests = window.setTimeout(endScroll, next);
}

function tell(node: Node) {
  for (const [host, { changed }] of watched) if (node.contains(host)) changed();
}

interface Watchers {
  readonly calm: MediaQueryList;
  readonly view: IntersectionObserver;
  readonly parked: MutationObserver;
}
let watchers: Watchers | undefined;
let crowd = false;

const SCROLL = { capture: true, passive: true };

function all() {
  for (const { changed } of watched.values()) changed();
}

/** Tells all of them when they become a crowd, or no longer are. */
function recount() {
  const many = crowded();
  if (many === crowd) return;
  crowd = many;
  all();
}

function watchAll(): Watchers {
  const calm = window.matchMedia(REDUCED_MOTION);
  calm.addEventListener("change", all);
  document.addEventListener("visibilitychange", all);
  document.addEventListener("scroll", onScroll, SCROLL);
  const parked = new MutationObserver(all);
  parked.observe(document, { subtree: true, attributeFilter: [PARKED] });
  return {
    calm,
    parked,
    view: new IntersectionObserver((changes) => {
      for (const { target, isIntersecting } of changes) {
        const figure = watched.get(target);
        if (!figure || figure.seen === isIntersecting) continue;
        figure.seen = isIntersecting;
        figure.changed();
      }
      recount();
    }),
  };
}

/** Without these, as in tests, a figure holds still. */
const able = () =>
  "animate" in Element.prototype &&
  "matchMedia" in window &&
  typeof IntersectionObserver !== "undefined";

const isParked = (element: Element) => element.closest(`[${PARKED}]`) !== null;

export interface Watch {
  readonly cue: () => Cue;
  readonly stop: () => void;
}

/** Calls `changed` whenever what `host` may do can be another. */
export function watch(host: Element, changed: () => void): Watch | undefined {
  if (!able()) return undefined;
  const { calm, view } = (watchers ??= watchAll());
  const own: Watched = { changed };
  watched.set(host, own);
  view.observe(host);
  return {
    cue() {
      if (calm.matches) return "never";
      // Also what comes into view or leaves it meanwhile.
      if (scrolls(host)) return "freeze";
      if (own.seen === false) return "away";
      if (document.hidden || isParked(host)) return "hold";
      return own.seen ? "go" : "wait";
    },
    stop() {
      watched.delete(host);
      view.unobserve(host);
      // Not yet, as a page that closes takes them all away.
      queueMicrotask(recount);
      if (watched.size > 0 || !watchers) return;
      watchers.view.disconnect();
      watchers.parked.disconnect();
      calm.removeEventListener("change", all);
      document.removeEventListener("visibilitychange", all);
      document.removeEventListener("scroll", onScroll, SCROLL);
      clearTimeout(rests);
      scrolled.clear();
      watchers = undefined;
    },
  };
}

/** Whether so many figures are in view that each has to do with less. */
export function crowded(): boolean {
  let count = 0;
  for (const { seen } of watched.values()) if (seen) count += 1;
  return count > CROWD;
}

/** Milliseconds from one blink to the next of anyone in a crowd. */
const TURN = 600;
let turn = 0;

/**
 * How long one in a crowd waits for its turn to blink. Each blink makes the
 * page draw a few frames, which the moves alone do not.
 */
export function waitForTurn(): number {
  const now = performance.now();
  turn = Math.max(now, turn + TURN);
  return turn - now;
}

/**
 * How many still pictures may come alive for a change of mood within that many
 * milliseconds, about as long as one takes. When a hundred change at once, as
 * without the engine, the others just change.
 */
const MOST = 24;
const WHILE = 700;
let first = -Infinity;
let count = 0;

/** Whether the still picture in `element` may come alive to change its mood. */
export function mayStir(element: Element): boolean {
  if (
    !able() ||
    document.hidden ||
    window.matchMedia(REDUCED_MOTION).matches ||
    isParked(element)
  ) {
    return false;
  }
  const { top, right, bottom, left, width } = element.getBoundingClientRect();
  if (
    width === 0 ||
    bottom <= 0 ||
    right <= 0 ||
    top >= window.innerHeight ||
    left >= window.innerWidth
  ) {
    return false;
  }
  const now = performance.now();
  if (now - first > WHILE) [first, count] = [now, 0];
  return count++ < MOST;
}
