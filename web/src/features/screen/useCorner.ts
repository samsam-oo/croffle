import {
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
  type RefObject,
  useLayoutEffect,
  useRef,
} from "react";
import { flushSync } from "react-dom";

type Row = "top" | "bottom";
type Side = "left" | "right";

/** A viewport corner, as `screen-float` in tokens.css reads `data-corner`. */
export type Corner = `${Row}-${Side}`;

/**
 * Where the box rests: any place, held by its distance from the corner that
 * was nearest when it was let go, so it keeps that distance while the box or
 * the viewport changes. `screen-float` keeps it inside the visible viewport.
 */
export interface Place {
  readonly corner: Corner;
  /** How far from the side edge, in whole CSS px. */
  readonly x: number;
  /**
   * How far from the upper or lower edge; null for where the box first rests
   * in that corner, which on a phone is below the chat header.
   */
  readonly y: number | null;
}

/** Where the box first rests. */
export const FIRST: Place = { corner: "top-right", x: 0, y: null };

const REDUCED_MOTION = "(prefers-reduced-motion: reduce)";

/** How far a press moves before it drags instead of clicking, in CSS px. */
const SLOP = 6;

/** A press on the box, dragging it once it moved past the slop. */
interface Drag {
  readonly pointerId: number;
  /** Pointer position where the press started. */
  readonly x: number;
  readonly y: number;
  /** How far the box showed from its place as it began; null before. */
  offset: { readonly left: number; readonly top: number } | null;
}

function shift(left: number, top: number): string {
  return `translate(${String(left)}px, ${String(top)}px)`;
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

/** Where a box at `place` goes for an arrow key: to the edge on that side. */
function beside({ corner, x, y }: Place, key: string): Place | null {
  const row = corner.startsWith("top") ? "top" : "bottom";
  const side = corner.endsWith("left") ? "left" : "right";
  switch (key) {
    case "ArrowLeft":
      return { corner: `${row}-left`, x: 0, y };
    case "ArrowRight":
      return { corner: `${row}-right`, x: 0, y };
    case "ArrowUp":
      return { corner: `top-${side}`, x, y: 0 };
    case "ArrowDown":
      return { corner: `bottom-${side}`, x, y: 0 };
    default:
      return null;
  }
}

/**
 * Lets the user put `box` anywhere in the viewport: dragged by any element
 * that takes `handle`, it stays where it is let go, or as near to that as it
 * is wholly visible; an arrow key moves it to the edge on that side. What
 * stays put on the way is `picture`, whatever the box shows around it.
 *
 * The `place` is the caller's, which `onPlace` tells of the next one. It
 * reaches the page as `data-corner` and two lengths, which `screen-float` in
 * tokens.css reads. A drag, and the way to a place other than where the box
 * shows, is a Web Animation of `transform`, on top of the place. Nothing moves
 * while `fixed`, which also ends a drag.
 */
export function useCorner(
  box: RefObject<HTMLElement | null>,
  picture: RefObject<HTMLElement | null>,
  place: Place,
  onPlace: (place: Place) => void,
  fixed: boolean,
) {
  const drag = useRef<Drag | null>(null);
  const motion = useRef<Animation | null>(null);
  /** Whether the last press dragged, so the click ending it is not one. */
  const dragged = useRef(false);

  useLayoutEffect(() => {
    drag.current = null;
    motion.current?.cancel();
  }, [fixed]);

  /**
   * Moves the box to `next`, gliding there from where it shows. With `stay`,
   * it stays where it shows instead, held from the corner `next` is.
   */
  const settle = (next: Place, stay = false) => {
    const element = box.current;
    const anchor = picture.current;
    if (element === null || anchor === null) {
      return;
    }
    const from = anchor.getBoundingClientRect();
    const show = (shown: Place) => {
      flushSync(() => {
        onPlace(shown);
      });
      const to = anchor.getBoundingClientRect();
      return { left: from.left - to.left, top: from.top - to.top };
    };
    motion.current?.cancel();
    let off = show(next);
    if (stay) {
      const { corner } = next;
      const x = corner.endsWith("left") ? off.left : -off.left;
      const y = corner.startsWith("top") ? off.top : -off.top;
      off = show({
        corner,
        x: Math.max(0, Math.round(x)),
        y: Math.max(0, Math.round(y)),
      });
    }
    if (
      Math.hypot(off.left, off.top) >= 1 &&
      typeof element.animate === "function" &&
      "matchMedia" in window &&
      !window.matchMedia(REDUCED_MOTION).matches
    ) {
      // The curve of --ease-standard in tokens.css.
      motion.current = element.animate(
        { transform: [shift(off.left, off.top), shift(0, 0)] },
        { duration: 200, easing: "cubic-bezier(0.2, 0, 0, 1)" },
      );
    }
  };

  /** Shows the box where the pointer has dragged it, once past the slop. */
  const follow = (current: Drag, event: PointerEvent<HTMLElement>) => {
    const element = box.current;
    const x = event.clientX - current.x;
    const y = event.clientY - current.y;
    if (
      element === null ||
      (current.offset === null && Math.hypot(x, y) < SLOP)
    ) {
      return;
    }
    if (current.offset === null) {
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
        { transform: [at, at] },
        { duration: 1, fill: "forwards" },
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
      settle(place);
    }
  };

  return {
    /** Moves the box into `corner`, on a phone below the chat header. */
    move: (corner: Corner) => {
      drag.current = null;
      settle({ corner, x: 0, y: null });
    },
    /** Whether `event` ends a drag; a click from the keyboard never does. */
    endsDrag: (event: MouseEvent) => event.detail !== 0 && dragged.current,
    onKeyDown: (event: KeyboardEvent<HTMLElement>) => {
      const next = beside(place, event.key);
      if (next === null || drag.current !== null) {
        return;
      }
      event.preventDefault();
      settle(next);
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
        // Captured by the element around it, a press on a button would click
        // that element instead.
        const { target, currentTarget } = event;
        const button = target instanceof Element && target.closest("button");
        (button instanceof HTMLElement
          ? button
          : currentTarget
        ).setPointerCapture(event.pointerId);
      },
      onPointerMove: (event: PointerEvent<HTMLElement>) => {
        const current = drag.current;
        if (current?.pointerId === event.pointerId) {
          follow(current, event);
        }
      },
      onPointerUp: (event: PointerEvent<HTMLElement>) => {
        const current = drag.current;
        if (current?.pointerId !== event.pointerId) {
          return;
        }
        drag.current = null;
        // A press that never dragged stays one.
        if (current.offset !== null && box.current !== null) {
          follow(current, event);
          settle({ corner: nearest(box.current), x: 0, y: 0 }, true);
        }
      },
      onPointerCancel: cancel,
      onLostPointerCapture: cancel,
    },
  };
}
