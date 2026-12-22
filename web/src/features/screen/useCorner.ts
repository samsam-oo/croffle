import {
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
  type RefObject,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { flushSync } from "react-dom";

type Row = "top" | "bottom";
type Side = "left" | "right";

/** A viewport corner, as `screen-float` in tokens.css reads `data-corner`. */
export type Corner = `${Row}-${Side}`;

const REDUCED_MOTION = "(prefers-reduced-motion: reduce)";

/** How far a press moves before it drags instead of clicking, in CSS px. */
const SLOP = 6;

/** A press on the box, dragging it once it moved past the slop. */
interface Drag {
  readonly pointerId: number;
  /** Pointer position where the press started. */
  readonly x: number;
  readonly y: number;
  /** The box's distance from its corner as the drag began; null before. */
  offset: { readonly left: number; readonly top: number } | null;
}

function shift(left: number, top: number): string {
  return `${String(left)}px ${String(top)}px`;
}

/**
 * The corner of the visible viewport (above an open keyboard) nearest to the
 * middle of `element` where it shows now.
 */
function nearest(element: HTMLElement): Corner {
  // `visualViewport` is undefined, despite its type, without the API.
  const { offsetLeft, offsetTop, width, height } = window.visualViewport ?? {
    offsetLeft: 0,
    offsetTop: 0,
    width: window.innerWidth,
    height: window.innerHeight,
  };
  const rect = element.getBoundingClientRect();
  const row =
    rect.top + rect.bottom < 2 * offsetTop + height ? "top" : "bottom";
  const side =
    rect.left + rect.right < 2 * offsetLeft + width ? "left" : "right";
  return `${row}-${side}`;
}

function beside(corner: Corner, key: string): Corner | null {
  const right = corner.endsWith("right");
  const bottom = corner.startsWith("bottom");
  switch (key) {
    case "ArrowLeft":
      return bottom ? "bottom-left" : "top-left";
    case "ArrowRight":
      return bottom ? "bottom-right" : "top-right";
    case "ArrowUp":
      return right ? "top-right" : "top-left";
    case "ArrowDown":
      return right ? "bottom-right" : "bottom-left";
    default:
      return null;
  }
}

/**
 * Keeps `box` in a corner of the viewport: dragged by any element that
 * takes `handle`, it glides to the nearest corner when let go; an arrow key
 * moves it to the corner on that side. The corner itself is a CSS class
 * (`screen-float`); the way there is a Web Animation, so no inline style is
 * written. Nothing moves while `fixed`, which also ends a drag.
 */
export function useCorner(
  box: RefObject<HTMLElement | null>,
  first: Corner,
  fixed: boolean,
) {
  const [corner, setCorner] = useState(first);
  const drag = useRef<Drag | null>(null);
  const motion = useRef<Animation | null>(null);
  /** Whether the last press dragged, so the click ending it is not one. */
  const dragged = useRef(false);

  useLayoutEffect(() => {
    if (fixed) {
      drag.current = null;
      motion.current?.cancel();
    }
  }, [fixed]);

  /** Lets go of the box where it shows and glides it to `next`. */
  const settle = (next: Corner) => {
    const element = box.current;
    if (element === null) {
      return;
    }
    const from = element.getBoundingClientRect();
    motion.current?.cancel();
    flushSync(() => {
      setCorner(next);
    });
    const to = element.getBoundingClientRect();
    if (
      typeof element.animate === "function" &&
      "matchMedia" in window &&
      !window.matchMedia(REDUCED_MOTION).matches
    ) {
      // The curve of --ease-standard in tokens.css.
      motion.current = element.animate(
        {
          translate: [
            shift(from.left - to.left, from.top - to.top),
            shift(0, 0),
          ],
        },
        { duration: 200, easing: "cubic-bezier(0.2, 0, 0, 1)" },
      );
    }
  };

  const cancel = (event: PointerEvent<HTMLElement>) => {
    const current = drag.current;
    if (current?.pointerId !== event.pointerId) {
      return;
    }
    drag.current = null;
    if (current.offset !== null) {
      settle(corner);
    }
  };

  return {
    corner,
    /** Whether `event` ends a drag; a click from the keyboard never does. */
    endsDrag: (event: MouseEvent) => event.detail !== 0 && dragged.current,
    onKeyDown: (event: KeyboardEvent<HTMLElement>) => {
      const next = beside(corner, event.key);
      if (next === null || drag.current !== null) {
        return;
      }
      event.preventDefault();
      if (next !== corner) {
        settle(next);
      }
    },
    handle: {
      onPointerDown: (event: PointerEvent<HTMLElement>) => {
        if (!event.isPrimary || event.button !== 0) {
          return;
        }
        dragged.current = false;
        drag.current = {
          pointerId: event.pointerId,
          x: event.clientX,
          y: event.clientY,
          offset: null,
        };
        event.currentTarget.setPointerCapture(event.pointerId);
      },
      onPointerMove: (event: PointerEvent<HTMLElement>) => {
        const current = drag.current;
        const element = box.current;
        if (current?.pointerId !== event.pointerId || element === null) {
          return;
        }
        const x = event.clientX - current.x;
        const y = event.clientY - current.y;
        if (current.offset === null) {
          if (Math.hypot(x, y) < SLOP) {
            return;
          }
          // Picked up while still gliding, it goes on from where it shows.
          const shown = element.getBoundingClientRect();
          motion.current?.cancel();
          const rest = element.getBoundingClientRect();
          current.offset = {
            left: shown.left - rest.left,
            top: shown.top - rest.top,
          };
          dragged.current = true;
        }
        if (typeof element.animate === "function") {
          const at = shift(current.offset.left + x, current.offset.top + y);
          motion.current?.cancel();
          motion.current = element.animate(
            { translate: [at, at] },
            { duration: 1, fill: "forwards" },
          );
        }
      },
      onPointerUp: (event: PointerEvent<HTMLElement>) => {
        const current = drag.current;
        if (current?.pointerId !== event.pointerId) {
          return;
        }
        drag.current = null;
        if (current.offset !== null && box.current !== null) {
          settle(nearest(box.current));
        }
      },
      onPointerCancel: cancel,
      onLostPointerCapture: cancel,
    },
  };
}
