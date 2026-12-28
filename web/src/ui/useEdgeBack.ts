import {
  type RefObject,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
} from "react";

import { inIosApp } from "../ios";
import {
  beneathAt,
  MOVING,
  px,
  REDUCED_MOTION,
  SLIDE_MIN_MS,
  SLIDE_MS,
  takeSlide,
} from "./paneSlide";

/** How far in from the screen's left edge, in CSS px, a swipe may begin. */
const EDGE_PX = 28;
/** Movement up to this far is still a tap. */
const SLOP_PX = 10;
/** A finger resting this long is a press: it selects, opens, or picks up. */
const HOLD_MS = 400;
/** Zoomed in beyond this, one finger pans the page. */
const ZOOMED = 1.01;

/** A finger lifted at this speed, in px per ms, decides by its direction. */
const FLICK_SPEED = 0.3;
/** A flick that moved the surface less than this far goes nowhere. */
const FLICK_PX = 24;
/** Without a move for this long, the finger lifts from rest. */
const REST_MS = 80;

/** What makes its own use of a sideways finger. */
const KEEPS_TOUCH =
  "input,textarea,select,canvas,video,audio,iframe,[contenteditable],[role=slider]";
/** While one is open, a finger beside it only closes it. */
const POPUP = "[role=menu],[role=listbox],[aria-modal=true]";

/** Continue the finger's motion toward the destination, landing at rest. */
function settle(distance: number, width: number, speed: number) {
  // From rest, keep acceleration similar for short and long trips. A flick
  // can get there sooner, slowing from its release speed to zero.
  const fromRest = SLIDE_MS * Math.sqrt(distance / width);
  const duration = Math.max(
    SLIDE_MIN_MS,
    speed > 0 ? Math.min(fromRest, (2 * distance) / speed) : fromRest,
  );
  // The initial slope of a cubic is y1 / x1. Keep the control point inside
  // the curve's range so even a fast flick near the edge won't overshoot.
  const y = Math.min(1, (speed * duration) / (3 * distance));
  return {
    duration,
    easing: `cubic-bezier(0.333333, ${String(y)}, 0.666667, 1)`,
    fill: "both",
  } as const;
}

/** Keeps the touch cancelable; see `trackEdgeSwipes`. */
function keepCancelable() {
  // Only its being there matters.
}

/** Whether the touch that begins with `event` may become a swipe back. */
function mayBegin(
  event: TouchEvent,
  surface: HTMLElement,
  host: HTMLElement,
): boolean {
  const touch = event.touches[0];
  const { target } = event;
  if (
    touch === undefined ||
    event.touches.length > 1 ||
    touch.clientX > EDGE_PX ||
    event.defaultPrevented ||
    !(target instanceof Element) ||
    target.closest(KEEPS_TOUCH) !== null ||
    document.querySelector(POPUP) !== null ||
    (window.visualViewport?.scale ?? 1) > ZOOMED
  ) {
    return false;
  }
  // A pane still arriving or sliding home can leave the edge uncovered.
  // Accept that strip too, but not a sibling beside or below the pane.
  const inside = surface.contains(target);
  if (!inside) {
    const { left, top, bottom } = surface.getBoundingClientRect();
    // Hit testing can pick the host through the gap, then the compositor
    // can carry the pane past that point before touchstart is delivered.
    if (
      (target !== host && touch.clientX >= left) ||
      touch.clientY < top ||
      touch.clientY >= bottom
    ) {
      return false;
    }
  }
  const boundary = inside ? surface : host;
  for (
    let element: Element | null = target;
    element !== null;
    element = element === boundary ? null : element.parentElement
  ) {
    const { overflowX, touchAction } = getComputedStyle(element);
    if (
      // A drag handle, or the picture of a screen under control.
      touchAction === "none" ||
      // Wide code or a table; a px more is only rounding.
      ((overflowX === "auto" || overflowX === "scroll") &&
        element.scrollWidth > element.clientWidth + 1)
    ) {
      return false;
    }
  }
  return true;
}

/** Whether text is selected, so that the finger may be on a handle of it. */
function selecting(): boolean {
  const focused = document.activeElement;
  return (
    document.getSelection()?.type === "Range" ||
    ((focused instanceof HTMLTextAreaElement ||
      focused instanceof HTMLInputElement) &&
      focused.selectionStart !== focused.selectionEnd)
  );
}

interface EdgeSwipes {
  cancel(): void;
  stop(): void;
}

/**
 * Follows swipes from the left edge on `surface` and calls `back` once one
 * has moved it away. Cancelling also stops a slide already in progress. The
 * panes `beneath` drift along from the side.
 */
function trackEdgeSwipes(
  surface: HTMLElement,
  beneath: () => readonly HTMLElement[],
  back: () => void,
): EdgeSwipes {
  // The exposed strip hits the nearest box, not a display:contents portal
  // wrapper (the Settings panel can have more than one).
  let host = surface.parentElement ?? surface;
  while (
    host.parentElement !== null &&
    getComputedStyle(host).display === "contents"
  ) {
    host = host.parentElement;
  }
  let letGo: (() => void) | null = null;
  let base: { transform: string; transitionProperty: string } | null = null;
  let under: readonly HTMLElement[] = [];
  let settling: {
    slide: Animation;
    drifts: readonly Animation[];
    leaves: boolean;
  } | null = null;

  const stopSlide = () => {
    const current = settling;
    settling = null;
    if (current === null) return;
    current.slide.cancel();
    for (const drift of current.drifts) drift.cancel();
  };

  const clear = () => {
    if (base === null) return;
    stopSlide();
    surface.style.transform = base.transform;
    surface.style.transitionProperty = base.transitionProperty;
    base = null;
    for (const pane of under) pane.style.transform = "";
    under = [];
    surface.removeAttribute(MOVING);
  };

  const cancel = () => {
    clear();
    letGo?.();
  };

  const follow = (began: TouchEvent, finger: Touch) => {
    // A touch stays with the element it began on, even one a new render took
    // off the page, so only that element is sure to see it move and end.
    const target = began.target as HTMLElement;
    const { clientX: startX, clientY: startY } = finger;
    /** The page to go back from. */
    const page = window.location.href;
    const listening = new AbortController();
    const { signal } = listening;
    let width = 0;
    let origin = 0;
    let offset = 0;
    let x = startX;
    let at = began.timeStamp;
    let speed = 0;
    let tracking = false;

    const sample = (touch: Touch, time: number) => {
      offset = Math.min(
        width,
        Math.max(
          Math.min(0, origin),
          origin + touch.clientX - startX - SLOP_PX,
        ),
      );
      const elapsed = time - at;
      if (elapsed > 0) {
        // Mostly the latest move, smoothed a little.
        speed = 0.3 * speed + (0.7 * (touch.clientX - x)) / elapsed;
      }
      x = touch.clientX;
      at = time;
    };

    const lift = (leaves: boolean, pace: number) => {
      listening.abort();
      letGo = null;
      const held = base;
      if (!tracking || held === null) return;
      if (window.location.href !== page) {
        clear();
        return;
      }

      const land = () => {
        if (leaves && window.location.href === page) {
          // Commit a field and close the keyboard only once the surface is
          // held offscreen. Resizing it mid-slide can stall the animation.
          const focused = document.activeElement;
          if (focused instanceof HTMLElement && surface.contains(focused)) {
            focused.blur();
          }
          // Committing the field may itself have changed the page.
          if (base !== held) return;
          if (window.location.href === page) back();
        }
        if (base === held) clear();
      };
      const to = leaves ? width : 0;
      if (to === offset || window.matchMedia(REDUCED_MOTION).matches) {
        if (leaves) {
          surface.style.transform = px(to);
          for (const pane of under) pane.style.transform = "";
        }
        land();
        return;
      }

      const toward = Math.max(0, to > offset ? pace : -pace);
      const timing = settle(Math.abs(to - offset), width, toward);
      const slide = surface.animate(
        { transform: [px(offset), px(to)] },
        timing,
      );
      const drifts = under.map((pane) =>
        pane.animate(
          { transform: [beneathAt(offset, width), beneathAt(to, width)] },
          timing,
        ),
      );
      // Don't spend a frame waiting at the finger's release position.
      const now = performance.now();
      slide.startTime = now;
      for (const drift of drifts) drift.startTime = now;
      settling = { slide, drifts, leaves };
      slide.onfinish = () => {
        if (settling?.slide === slide) land();
      };
      slide.oncancel = () => {
        if (settling?.slide === slide) clear();
      };
    };
    const giveUp = () => {
      lift(false, 0);
    };

    const onMove = (event: TouchEvent) => {
      if (window.location.href !== page) {
        cancel();
        return;
      }
      const touch = event.touches[0];
      if (
        touch === undefined ||
        event.touches.length > 1 ||
        // Something else takes the finger, or the browser already scrolls.
        event.defaultPrevented ||
        !event.cancelable
      ) {
        giveUp();
        return;
      }
      if (!tracking) {
        const across = touch.clientX - startX;
        const along = Math.abs(touch.clientY - startY);
        if (Math.hypot(across, along) <= SLOP_PX) return;
        if (
          across <= along ||
          event.timeStamp - began.timeStamp >= HOLD_MS ||
          selecting()
        ) {
          giveUp();
          return;
        }
        // Read geometry only on takeover, before changing any styles. A
        // returning slide runs until this finger actually claims the drag.
        width = surface.offsetWidth;
        const sliding = takeSlide(surface);
        // A sheet has its entrance from the style sheet.
        const arrival =
          typeof surface.getAnimations === "function"
            ? surface
                .getAnimations()
                .find(
                  (animation) =>
                    "animationName" in animation &&
                    animation.animationName === "pane-in",
                )
            : undefined;
        if (sliding !== null) {
          origin = sliding;
        } else if (settling !== null || arrival !== undefined) {
          origin = surface.getBoundingClientRect().left;
          stopSlide();
          arrival?.finish();
        }
        tracking = true;
        if (base === null) {
          const { transform, transitionProperty } = surface.style;
          base = { transform, transitionProperty };
          surface.style.transitionProperty = "none";
          surface.setAttribute(MOVING, "");
          under = beneath();
          if (arrival !== undefined) {
            // What moves aside for the sheet would outweigh the finger.
            for (const pane of under) {
              for (const animation of pane.getAnimations()) animation.finish();
            }
          }
        }
      }
      event.preventDefault();
      // Touch moves may already be frame-coalesced. Give this sample to
      // the compositor immediately rather than queueing one more frame.
      sample(touch, event.timeStamp);
      surface.style.transform = px(offset);
      for (const pane of under) {
        pane.style.transform = beneathAt(offset, width);
      }
    };
    const onEnd = (event: TouchEvent) => {
      const rested = event.timeStamp - at > REST_MS;
      // The last stretch may arrive only with the lift. A repeated point
      // isn't a new move and shouldn't slow a flick down.
      for (const last of event.changedTouches) {
        if (last.identifier === finger.identifier && last.clientX !== x) {
          sample(last, event.timeStamp);
        }
      }
      const pace = rested ? 0 : speed;
      // Only the finger's travel counts, never the pane's entrance.
      const travel = x - startX - SLOP_PX;
      const far =
        Math.abs(pace) > FLICK_SPEED
          ? pace > 0 && travel > FLICK_PX
          : travel > width / 2;
      lift(event.type === "touchend" && far, pace);
    };

    letGo = giveUp;
    target.addEventListener("touchmove", onMove, { passive: false, signal });
    target.addEventListener("touchend", onEnd, { signal });
    target.addEventListener("touchcancel", onEnd, { signal });
  };

  const onStart = (event: TouchEvent) => {
    // A second finger ends the swipe.
    if (letGo !== null) {
      letGo();
      return;
    }
    const finger = event.touches[0];
    if (
      !settling?.leaves &&
      finger !== undefined &&
      mayBegin(event, surface, host)
    ) {
      follow(event, finger);
    }
  };

  host.addEventListener("touchstart", onStart, { passive: true });
  window.addEventListener("blur", cancel);
  window.addEventListener("popstate", cancel);
  // iOS decides as a finger lands whether the page may cancel the rest of its
  // touch, from the listeners there by then (WebKit bug 184250).
  host.addEventListener("touchmove", keepCancelable, { passive: false });
  return {
    cancel,
    stop() {
      host.removeEventListener("touchstart", onStart);
      host.removeEventListener("touchmove", keepCancelable);
      window.removeEventListener("blur", cancel);
      window.removeEventListener("popstate", cancel);
      cancel();
    },
  };
}

/**
 * In the iOS app, lets a finger pull `surface` away to the right from the
 * screen's left edge, as in the system's own apps, and calls `onBack` once
 * it has slid off. Let go early, or pushed back, it returns. The surface must
 * be mounted while `enabled`, reach that edge, and lie in no other enabled
 * surface.
 *
 * `onBack` must have rendered the change when it returns (`flushSync`): the
 * surface is held off the screen only until then. It is called at most once
 * per swipe, and not at all if `enabled` ends, the surface unmounts, or the
 * address changes on the way.
 *
 * While it is away from its place the surface has `data-edge-back`, for the
 * styles that show what lies behind it, including on the slide home.
 * It follows the finger directly; only the slide after release uses a Web
 * Animation, and with reduced motion there is no slide. The panes `beneath`
 * come in from the side with it, as they do when a button leads back.
 */
export function useEdgeBack(
  surface: RefObject<HTMLElement | null>,
  enabled: boolean,
  onBack: () => void,
  beneath?: () => readonly HTMLElement[],
): void {
  const back = useEffectEvent(() => {
    // The effect below ends a little after the render that disables it.
    if (enabled) onBack();
  });

  const uncovered = useEffectEvent(() => beneath?.() ?? []);

  // The next page can reuse the surface, even after the component tracking
  // it unmounts. Restore the element before the next page paints.
  const swipes = useRef<EdgeSwipes | null>(null);
  const page = window.location.href;
  useLayoutEffect(() => {
    swipes.current?.cancel();
  }, [page]);

  const listen = useEffectEvent((element: HTMLElement) => {
    if (swipes.current !== null || !inIosApp()) return;
    swipes.current = trackEdgeSwipes(
      element,
      () => uncovered(),
      () => {
        back();
      },
    );
  });

  // The very first frame of an entrance must already accept a swipe.
  useLayoutEffect(() => {
    if (!enabled) return;
    if (surface.current !== null) listen(surface.current);
    return () => {
      swipes.current?.stop();
      swipes.current = null;
    };
  }, [surface, enabled]);

  // A portaled sheet may supply an ancestor's ref, not attached until
  // after this child's layout effects. Only then is there work left.
  useEffect(() => {
    if (enabled && surface.current !== null) listen(surface.current);
  }, [surface, enabled]);
}
