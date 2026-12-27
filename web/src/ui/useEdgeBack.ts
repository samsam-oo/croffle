import { type RefObject, useEffect, useEffectEvent } from "react";

import { inIosApp } from "../ios";

const REDUCED_MOTION = "(prefers-reduced-motion: reduce)";
/** On the surface while a swipe moves it, for the styles of what it uncovers. */
const MOVING = "data-edge-back";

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

/** The longest and the shortest slide after the finger lifts. */
const SETTLE_MS = 300;
const SETTLE_MIN_MS = 120;

/** What makes its own use of a sideways finger. */
const KEEPS_TOUCH =
  "input,textarea,select,canvas,video,audio,iframe,[contenteditable],[role=slider]";
/** While one is open, a finger beside it only closes it. */
const POPUP = "[role=menu],[role=listbox],[aria-modal=true]";

function px(value: number): string {
  return `translateX(${String(value)}px)`;
}

/** Continue the finger's motion toward the destination, landing at rest. */
function settle(distance: number, width: number, speed: number) {
  // From rest, keep acceleration similar for short and long trips. A flick
  // can get there sooner, slowing from its release speed to zero.
  const fromRest = SETTLE_MS * Math.sqrt(distance / width);
  const duration = Math.max(
    SETTLE_MIN_MS,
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
function mayBegin(event: TouchEvent, surface: HTMLElement): boolean {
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
  for (
    let element: Element | null = target;
    element !== null;
    element = element === surface ? null : element.parentElement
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

/**
 * Follows swipes from the left edge on `surface` and calls `back` once one
 * has moved it away. Returns the function that stops, in the middle of a
 * swipe too: the surface is then in its place at once and `back` not called.
 */
function trackEdgeSwipes(
  surface: HTMLElement,
  back: () => void,
  onMoving?: (moving: boolean) => void,
): () => void {
  /** Lets go of the finger followed; the surface it moved returns. */
  let letGo: (() => void) | null = null;
  /** Holds the surface where the finger or the slide after it has it. */
  let motion: Animation | null = null;

  const clear = () => {
    const held = motion;
    motion = null;
    if (held !== null) {
      held.cancel();
      surface.removeAttribute(MOVING);
      onMoving?.(false);
    }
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
    let frame: number | null = null;

    const sample = (touch: Touch, time: number) => {
      offset = Math.min(
        width,
        Math.max(0, origin + touch.clientX - startX - SLOP_PX),
      );
      const elapsed = time - at;
      if (elapsed > 0) {
        // Mostly the latest move, smoothed a little.
        speed = 0.3 * speed + (0.7 * (touch.clientX - x)) / elapsed;
      }
      x = touch.clientX;
      at = time;
    };

    const draw = () => {
      frame = null;
      // The tracking animation spans one millisecond per pixel.
      if (motion !== null) motion.currentTime = offset;
    };

    const lift = (leaves: boolean, pace: number) => {
      listening.abort();
      letGo = null;
      if (frame !== null) cancelAnimationFrame(frame);
      const held = motion;
      if (held === null) return;

      let slide = held;
      const land = () => {
        if (motion !== slide) return;
        if (leaves && window.location.href === page) {
          // Commit a field and close the keyboard only once the surface is
          // held offscreen. Resizing it mid-slide can stall the animation.
          const focused = document.activeElement;
          if (focused instanceof HTMLElement && surface.contains(focused)) {
            focused.blur();
          }
          // Committing the field may itself have changed the page.
          if (motion !== slide) return;
          if (window.location.href === page) back();
        }
        clear();
      };
      const to = leaves ? width : 0;
      const still = to === offset || window.matchMedia(REDUCED_MOTION).matches;
      if (!still) {
        const toward = Math.max(0, leaves ? pace : -pace);
        slide = surface.animate(
          { transform: [px(offset), px(to)] },
          settle(Math.abs(to - offset), width, toward),
        );
        // Start now rather than holding the release position until the
        // browser starts the new animation at the next frame.
        slide.startTime = performance.now();
        slide.onfinish = land;
        motion = slide;
        held.cancel();
      }
      if (still) land();
    };
    const giveUp = () => {
      lift(false, 0);
    };

    const onMove = (event: TouchEvent) => {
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
      if (motion === null) {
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
        width = surface.offsetWidth;
        // A fast swipe can catch the pane still arriving. Take it where it
        // is, without letting the entrance resume when this gesture ends.
        if (typeof surface.getAnimations === "function") {
          const arrival = surface
            .getAnimations()
            .find(
              (animation) =>
                "animationName" in animation &&
                (animation.animationName === "pane-in" ||
                  animation.animationName === "pane-back"),
            );
          if (arrival !== undefined) {
            origin = surface.getBoundingClientRect().left;
            arrival.finish();
          }
        }
        motion = surface.animate(
          { transform: [px(0), px(width)] },
          { duration: width, fill: "both" },
        );
        motion.pause();
        surface.setAttribute(MOVING, "");
        onMoving?.(true);
      }
      event.preventDefault();
      // Keep every sample for velocity, but seek only once per display frame.
      sample(touch, event.timeStamp);
      frame ??= requestAnimationFrame(draw);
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
      lift(
        event.type === "touchend" && far && window.location.href === page,
        pace,
      );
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
    if (motion === null && finger !== undefined && mayBegin(event, surface)) {
      follow(event, finger);
    }
  };

  surface.addEventListener("touchstart", onStart, { passive: true });
  window.addEventListener("blur", cancel);
  // iOS decides as a finger lands whether the page may cancel the rest of its
  // touch, from the listeners there by then (WebKit bug 184250).
  surface.addEventListener("touchmove", keepCancelable, { passive: false });
  return () => {
    surface.removeEventListener("touchstart", onStart);
    surface.removeEventListener("touchmove", keepCancelable);
    window.removeEventListener("blur", cancel);
    cancel();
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
 * styles that show what lies behind it. A stable `onMoving` can mount that
 * content for just the swipe, including its slide home on cancellation.
 * Its movement is a Web Animation of
 * `transform`, so no inline style is written. With reduced motion it follows
 * the finger, but nothing slides once the finger lifts.
 */
export function useEdgeBack(
  surface: RefObject<HTMLElement | null>,
  enabled: boolean,
  onBack: () => void,
  onMoving?: (moving: boolean) => void,
): void {
  const back = useEffectEvent(() => {
    // The effect below ends a little after the render that disables it.
    if (enabled) onBack();
  });

  // Not a layout effect: the surface may be an ancestor's element, whose ref
  // is still empty then.
  useEffect(() => {
    const element = surface.current;
    if (!enabled || element === null || !inIosApp()) return;
    return trackEdgeSwipes(
      element,
      () => {
        back();
      },
      onMoving,
    );
  }, [surface, enabled, onMoving]);
}
