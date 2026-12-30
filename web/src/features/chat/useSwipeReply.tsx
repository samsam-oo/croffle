import { Reply } from "lucide-react";
import {
  useCallback,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";

import { selectionFeedback } from "../../haptics";
import { cn } from "../../ui";

/** Movement up to this far is still a tap, or a press for the menu. */
const SLOP_PX = 10;
/** Pulled this far, letting go answers the message. */
const ARMED_PX = 56;
/** From there on the message follows more slowly. */
const DRAG = 0.2;
/** A finger resting this long is a press: it opens the menu or selects. */
const HOLD_MS = 400;
/** Zoomed in beyond this, one finger pans the page. */
const ZOOMED = 1.01;
/** The gap between a message and the sign beside it, and that sign's size. */
const GAP_PX = 12;
const SIGN_PX = 32;
const BACK_MS = 180;

/** What makes its own use of a sideways finger. */
const KEEPS_TOUCH =
  "input,textarea,select,canvas,video,audio,iframe,[contenteditable],[role=slider]";

/** Keeps the touch cancelable; see below. */
function keepCancelable() {
  // Only its being there matters.
}

/** Whether something from `target` up to `body` scrolls sideways itself. */
function scrollsAcross(target: Element, body: Element): boolean {
  for (
    let element: Element | null = target;
    element !== null && element !== body;
    element = element.parentElement
  ) {
    // Wide code or a table; a px more is only rounding.
    if (element.scrollWidth > element.clientWidth + 1) {
      const { overflowX } = getComputedStyle(element);
      if (overflowX === "auto" || overflowX === "scroll") {
        return true;
      }
    }
  }
  return false;
}

/**
 * Lets a finger pull a message to the left to answer it: all of the list item
 * that `body` is in. Pulled far enough, a sign beside the message fills and
 * the device gives a light tap; letting go then calls `onReply`, and the
 * message slides back either way. Moving to the right is left to going back,
 * up and down to the log's scroll, sideways in wide code or a table to that,
 * and a resting finger to the menu and to selecting text. Without `onReply`
 * nothing moves. Render the sign returned in the list item, not in `body`.
 */
export function useSwipeReply(
  body: RefObject<HTMLElement | null>,
  onReply: (() => void) | undefined,
): ReactNode {
  const [pull, setPull] = useState<"none" | "short" | "armed">("none");
  /** Where the sign goes, measured as the pull begins. */
  const place = useRef({ left: 0, top: 0 });
  const reply = useEffectEvent(() => {
    onReply?.();
  });
  const enabled = onReply !== undefined;

  const placed = useCallback((element: HTMLSpanElement | null) => {
    if (element !== null) {
      element.style.left = `${String(place.current.left)}px`;
      element.style.top = `${String(place.current.top)}px`;
    }
  }, []);

  useLayoutEffect(() => {
    const surface = body.current?.closest("li") ?? null;
    if (!enabled || surface === null) {
      return;
    }
    let letGo: (() => void) | null = null;

    const follow = (began: TouchEvent, finger: Touch, moved: HTMLElement) => {
      // A touch stays with the element it began on, even one a new render
      // took off the page, so only that element is sure to see it end.
      const target = began.target as HTMLElement;
      const { clientX: startX, clientY: startY } = finger;
      const listening = new AbortController();
      const { signal } = listening;
      let tracking = false;
      let armed = false;
      let offset = 0;

      const lift = (answers: boolean) => {
        listening.abort();
        letGo = null;
        if (!tracking) return;
        const from = offset;
        moved.style.transform = "";
        setPull("none");
        if (
          from !== 0 &&
          typeof moved.animate === "function" &&
          !window.matchMedia("(prefers-reduced-motion: reduce)").matches
        ) {
          moved.animate(
            { transform: [`translateX(${String(from)}px)`, "none"] },
            { duration: BACK_MS, easing: "ease-out" },
          );
        }
        // Right in the touch's end: only there may a field take the focus
        // and open the on-screen keyboard.
        if (answers) reply();
      };
      const giveUp = () => {
        lift(false);
      };

      const onMove = (event: TouchEvent) => {
        const touch = event.touches[0];
        if (
          touch === undefined ||
          event.touches.length > 1 ||
          event.defaultPrevented ||
          // The browser already scrolls.
          !event.cancelable
        ) {
          giveUp();
          return;
        }
        const across = startX - touch.clientX;
        if (!tracking) {
          const along = Math.abs(touch.clientY - startY);
          if (Math.hypot(across, along) <= SLOP_PX) return;
          if (
            across <= along ||
            event.timeStamp - began.timeStamp >= HOLD_MS ||
            document.getSelection()?.type === "Range"
          ) {
            giveUp();
            return;
          }
          tracking = true;
          const box = moved.getBoundingClientRect();
          const bubble =
            target.closest("[data-slot=bubble]") ??
            moved.querySelector("[data-slot=bubble]") ??
            moved;
          const { right, top, height } = bubble.getBoundingClientRect();
          place.current = {
            left: right - box.left + GAP_PX,
            top: top - box.top + (height - SIGN_PX) / 2,
          };
          setPull("short");
        }
        event.preventDefault();
        const pulled = Math.max(0, across - SLOP_PX);
        offset = -(
          Math.min(pulled, ARMED_PX) +
          Math.max(0, pulled - ARMED_PX) * DRAG
        );
        moved.style.transform = `translateX(${String(offset)}px)`;
        if (armed !== pulled >= ARMED_PX) {
          armed = !armed;
          setPull(armed ? "armed" : "short");
          if (armed) selectionFeedback();
        }
      };
      const onEnd = (event: TouchEvent) => {
        if (tracking && event.cancelable) {
          // No click on what the finger began on.
          event.preventDefault();
        }
        lift(armed && event.type === "touchend");
      };

      letGo = giveUp;
      target.addEventListener("touchmove", onMove, { passive: false, signal });
      target.addEventListener("touchend", onEnd, { passive: false, signal });
      target.addEventListener("touchcancel", giveUp, { signal });
    };

    const onStart = (event: TouchEvent) => {
      // A second finger ends the pull.
      if (letGo !== null) {
        letGo();
        return;
      }
      const finger = event.touches[0];
      const { target } = event;
      if (
        finger === undefined ||
        event.touches.length > 1 ||
        !(target instanceof Element) ||
        target.closest(KEEPS_TOUCH) !== null ||
        (window.visualViewport?.scale ?? 1) > ZOOMED ||
        scrollsAcross(target, surface)
      ) {
        return;
      }
      follow(event, finger, surface);
    };
    surface.addEventListener("touchstart", onStart, { passive: true });
    // Browsers decide as a finger lands whether the page may cancel the rest
    // of its touch, from the listeners there by then.
    surface.addEventListener("touchmove", keepCancelable, { passive: false });
    return () => {
      surface.removeEventListener("touchstart", onStart);
      surface.removeEventListener("touchmove", keepCancelable);
      letGo?.();
    };
  }, [body, enabled]);

  return pull === "none" ? null : (
    <span
      ref={placed}
      aria-hidden="true"
      data-slot="swipe-reply"
      className={cn(
        `
          absolute flex h-8 w-8 items-center justify-center rounded-full
          transition duration-150 ease-standard
        `,
        pull === "armed"
          ? "bg-primary text-primary-foreground"
          : "scale-75 bg-muted text-muted-foreground",
      )}
    >
      <Reply className="size-4" />
    </span>
  );
}
