import {
  useEffectEvent,
  useLayoutEffect,
  useState,
  type RefObject,
} from "react";

/**
 * On the pane that moves over another, for the styles of what it uncovers:
 * empty under a finger (`useEdgeBack`), `in` while it arrives, `out` while it
 * leaves.
 */
export const MOVING = "data-edge-back";
export const REDUCED_MOTION = "(prefers-reduced-motion: reduce)";

/** The longest and the shortest slide, also after a finger lifts. */
export const SLIDE_MS = 300;
export const SLIDE_MIN_MS = 120;
const EASING = "cubic-bezier(0.32, 0.72, 0, 1)";
/** How far the pane beneath stands off, as a part of the width. */
const DRIFT = 0.25;

export function px(value: number): string {
  return `translate3d(${String(value)}px, 0px, 0px)`;
}

/** Where the pane beneath stands while the one over it is `offset` px off. */
export function beneathAt(offset: number, width: number): string {
  return px(Math.min(0, offset - width) * DRIFT);
}

/**
 * Whether the browser has already animated the step `event` reports, as Safari
 * and Chrome on Android do after a swipe. One that cannot tell may have.
 */
export function browserMoved(event: PopStateEvent): boolean {
  return !("hasUAVisualTransition" in event) || event.hasUAVisualTransition;
}

/** One step from a pane to the next. A new object is a new step. */
export interface PaneSlide {
  /** Back: the upper pane leaves, instead of arriving. */
  readonly leaves: boolean;
}

/** The step to show, or null where a change of panes is immediate. */
export function paneSlide(leaves: boolean): PaneSlide | null {
  return "animate" in Element.prototype &&
    // Out of sight an animation would not end until the page shows again.
    document.visibilityState === "visible" &&
    !window.matchMedia(REDUCED_MOTION).matches
    ? { leaves }
    : null;
}

/** How many hold a pane parked: a slide may, on top of where it rests. */
const parked = new WeakMap<HTMLElement, number>();

/**
 * Takes a pane out of use while another covers it or it lies off the screen.
 * It stays rendered as it is: hiding it, by any style or by `inert`, makes
 * WebKit style everything in it again at both ends of a slide. The caller
 * hides it from assistive technology with `aria-hidden`, which costs nothing.
 * Only a keyboard could still find it, so it is `inert` from the first key
 * that may. What spins or waves in it without end stands still (`data-parked`,
 * see tokens.css): WebKit gives it a layer, and then all that lies over it,
 * the open chat, and puts them together anew for each frame. Returns what puts
 * the pane back in use.
 */
export function parkPane(pane: HTMLElement): () => void {
  let locked = false;
  parked.set(pane, (parked.get(pane) ?? 0) + 1);
  pane.dataset["parked"] = "";
  const turnBack = ({ target, relatedTarget }: FocusEvent) => {
    if (relatedTarget instanceof HTMLElement && !pane.contains(relatedTarget)) {
      relatedTarget.focus({ preventScroll: true });
    } else if (target instanceof HTMLElement) target.blur();
  };
  const press = (event: MouseEvent) => {
    event.preventDefault();
    event.stopPropagation();
  };
  // Tab, and with a modifier find in page and Select all.
  const lock = ({ key, ctrlKey, metaKey }: KeyboardEvent) => {
    if (!locked && !pane.inert && (key === "Tab" || ctrlKey || metaKey)) {
      locked = true;
      pane.inert = true;
    }
  };
  // The page moves the focus itself first, right after it renders.
  const frame = requestAnimationFrame(() => {
    const focused = document.activeElement;
    if (focused instanceof HTMLElement && pane.contains(focused)) {
      focused.blur();
    }
  });
  pane.addEventListener("focusin", turnBack);
  pane.addEventListener("click", press, true);
  window.addEventListener("keydown", lock, true);
  return () => {
    cancelAnimationFrame(frame);
    pane.removeEventListener("focusin", turnBack);
    pane.removeEventListener("click", press, true);
    window.removeEventListener("keydown", lock, true);
    if (locked) pane.inert = false;
    const left = (parked.get(pane) ?? 1) - 1;
    parked.set(pane, left);
    if (left === 0) delete pane.dataset["parked"];
  };
}

/** Parks `pane` for as long as `parked`. */
export function useParked(
  pane: RefObject<HTMLElement | null>,
  parked: boolean,
): void {
  useLayoutEffect(() => {
    if (parked && pane.current !== null) return parkPane(pane.current);
    return undefined;
  }, [pane, parked]);
}

/** Parks the panes not in use during a slide, and keeps presses harmless. */
function guardFocus(
  surface: HTMLElement,
  unused: readonly HTMLElement[],
): () => void {
  const release = unused.map(parkPane);
  // The layer that takes the touches is part of the pane itself, which may
  // have the focus. A press there must not give it.
  const press = (event: MouseEvent) => {
    if (event.target === surface) event.preventDefault();
  };
  surface.addEventListener("mousedown", press);
  return () => {
    for (const undo of release) undo();
    surface.removeEventListener("mousedown", press);
  };
}

interface Running {
  readonly moves: readonly Animation[];
  readonly unguard: () => void;
  readonly end: () => void;
}

const running = new WeakMap<HTMLElement, Running>();

function release(surface: HTMLElement, { moves, unguard }: Running) {
  running.delete(surface);
  unguard();
  for (const move of moves) move.cancel();
}

/** Puts the panes to rest at once. What React rendered then decides. */
export function clearSlide(surface: HTMLElement): void {
  const current = running.get(surface);
  if (current === undefined) return;
  release(surface, current);
  surface.removeAttribute(MOVING);
}

/**
 * Hands a slide in progress to a finger: how many px off the pane is, or null
 * if it rests. The caller moves both panes from there in the same task.
 */
export function takeSlide(surface: HTMLElement): number | null {
  const current = running.get(surface);
  if (current === undefined) return null;
  const { left } = surface.getBoundingClientRect();
  release(surface, current);
  current.end();
  return left;
}

/**
 * Slides `surface` over the panes `beneath`, or off them, from wherever a
 * slide before it had come. Both hold their last position until `clearSlide`,
 * so that `end` can first render what follows.
 */
export function startSlide(
  surface: HTMLElement,
  beneath: readonly HTMLElement[],
  leaves: boolean,
  end: () => void,
): void {
  const before = running.get(surface);
  // Percentages need no layout, and hold when the screen turns meanwhile.
  let from = leaves ? 0 : 1;
  if (before !== undefined) {
    const { left, width } = surface.getBoundingClientRect();
    if (width > 0) from = Math.min(1, Math.max(0, left / width));
    release(surface, before);
  }
  const to = leaves ? 1 : 0;
  const timing: KeyframeAnimationOptions = {
    duration: Math.max(SLIDE_MIN_MS, SLIDE_MS * Math.sqrt(Math.abs(to - from))),
    easing: EASING,
    fill: "both",
  };
  const at = (part: number) => `translate3d(${String(part * 100)}%, 0px, 0px)`;
  surface.setAttribute(MOVING, leaves ? "out" : "in");
  const move = surface.animate({ transform: [at(from), at(to)] }, timing);
  const current: Running = {
    moves: [
      move,
      ...beneath.map((pane) =>
        pane.animate(
          { transform: [at((from - 1) * DRIFT), at((to - 1) * DRIFT)] },
          timing,
        ),
      ),
    ],
    unguard: guardFocus(surface, leaves ? [surface] : beneath),
    end,
  };
  running.set(surface, current);
  move.onfinish = () => {
    if (running.get(surface) === current) end();
  };
}

/**
 * Moves the page under a sheet that has its own slide from the style sheet:
 * aside as the sheet arrives, or back into place as it leaves.
 */
export function driftBeneath(page: HTMLElement, leaves: boolean): Animation {
  const off = `translate3d(${String(-DRIFT * 100)}%, 0px, 0px)`;
  return page.animate(
    { transform: leaves ? [off, px(0)] : [px(0), off] },
    { duration: SLIDE_MS, easing: EASING },
  );
}

/**
 * Shows `slide` on `surface`: its transforms, `data-edge-back` and a guard of
 * the focus. The caller keeps both panes visible, the one not in use hidden
 * from assistive technology, until `onEnd` says to render without the slide. A later slide goes on from where
 * the panes are; none ends it at once. `beneath` are the panes under it.
 */
export function usePaneSlide(
  surface: RefObject<HTMLElement | null>,
  beneath: () => readonly HTMLElement[],
  slide: PaneSlide | null,
  onEnd: () => void,
): void {
  const start = useEffectEvent((element: HTMLElement, leaves: boolean) => {
    startSlide(element, beneath(), leaves, () => {
      onEnd();
    });
  });
  useLayoutEffect(() => {
    const element = surface.current;
    if (element === null) return;
    if (slide === null) clearSlide(element);
    else start(element, slide.leaves);
  }, [surface, slide]);
  useLayoutEffect(() => {
    const element = surface.current;
    return () => {
      if (element !== null) clearSlide(element);
    };
  }, [surface]);
}

/**
 * The slide of a page that opens over another in its place. `leaving` says to
 * keep it mounted, though closed. Without `moves` a change is immediate, as is
 * a page open from the start.
 */
export function usePaneStep(
  open: boolean,
  moves: boolean,
): {
  readonly slide: PaneSlide | null;
  readonly leaving: boolean;
  readonly end: () => void;
} {
  const [last, setStep] = useState<{
    readonly open: boolean;
    readonly slide: PaneSlide | null;
  }>({ open, slide: null });
  // Known to the rest of this render already, for `useHeld`.
  let step = last;
  if (last.open !== open) {
    step = { open, slide: moves ? paneSlide(!open) : null };
    setStep(step);
  }
  return {
    slide: step.slide,
    leaving: step.slide?.leaves === true,
    end: () => {
      setStep((current) =>
        current.slide === null ? current : { ...current, slide: null },
      );
    },
  };
}

/**
 * The last `value` from before `hold`, for as long as that lasts. `hold` must
 * begin in the very render that changes the value.
 */
export function useHeld<T>(value: T, hold: boolean): T {
  const [kept, keep] = useState<{ readonly value: T }>({ value });
  if (!hold && !Object.is(kept.value, value)) keep({ value });
  return hold ? kept.value : value;
}
