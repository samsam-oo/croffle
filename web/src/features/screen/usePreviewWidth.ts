import {
  type KeyboardEvent,
  type PointerEvent,
  type RefObject,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

import type { Corner } from "./useCorner";

/** How far an arrow key moves the edge, in CSS px. */
const STEP = 16;

/** The small box as it shows, and the widths it can take, in whole CSS px. */
interface Size {
  readonly width: number;
  readonly min: number;
  readonly max: number;
}

/** The inner edge being dragged. */
interface Drag {
  readonly pointerId: number;
  /** Pointer x where the drag started. */
  readonly x: number;
  /** The size when it started; the drag stays within its limits. */
  readonly size: Size;
  /** 1 where moving right widens the box, -1 where moving left does. */
  readonly outward: 1 | -1;
  /** The width dragged to; null until the pointer moves the edge. */
  width: number | null;
}

/**
 * Reads the width of `element` and the limits `screen-float` in tokens.css
 * sets for this viewport; null where no style sets them.
 */
function measure(element: HTMLElement): Size | null {
  const { minWidth, maxWidth } = getComputedStyle(element);
  const min = Math.round(Number.parseFloat(minWidth));
  const max = Math.round(Number.parseFloat(maxWidth));
  return min <= max
    ? { width: Math.round(element.getBoundingClientRect().width), min, max }
    : null;
}

function within({ min, max }: Size, width: number): number {
  return Math.max(min, Math.min(max, Math.round(width)));
}

/**
 * Lets the user resize the small `box` by its inner edge, the one facing away
 * from the side of its `corner`: dragged by the element that takes `handle`,
 * or moved with its arrow keys (Home and End for the smallest and largest
 * width). A double click goes back to the default.
 *
 * tokens.css keeps the width within the viewport, so `chosen` stays what the
 * user chose and returns once there is room for it. A drag renders only the
 * caller; `onChoose` hears of its end, and of nothing if it is cancelled.
 * Nothing is resized while `fixed`, which also ends a drag.
 */
export function usePreviewWidth(
  box: RefObject<HTMLElement | null>,
  corner: Corner,
  chosen: number | null,
  onChoose: (width: number | null) => void,
  fixed: boolean,
) {
  const [size, setSize] = useState<Size | null>(null);
  const [dragged, setDragged] = useState<number | null>(null);
  const drag = useRef<Drag | null>(null);

  if (fixed && dragged !== null) {
    setDragged(null);
  }

  // Only the viewport and the choice change the size at rest. viewport.ts,
  // listening since the start, has updated the visible height by then.
  useLayoutEffect(() => {
    const element = box.current;
    if (fixed || element === null) {
      drag.current = null;
      return;
    }
    const update = () => {
      const next = measure(element);
      setSize((last) =>
        last?.width === next?.width &&
        last?.min === next?.min &&
        last?.max === next?.max
          ? last
          : next,
      );
    };
    update();
    // Undefined, despite its type, in browsers without the API.
    const viewport: EventTarget = window.visualViewport ?? window;
    viewport.addEventListener("resize", update);
    return () => {
      viewport.removeEventListener("resize", update);
    };
  }, [box, chosen, fixed]);

  const outward = corner.endsWith("right") ? -1 : 1;
  const shown = dragged ?? chosen;

  const cancel = (event: PointerEvent<HTMLElement>) => {
    if (drag.current?.pointerId === event.pointerId) {
      drag.current = null;
      setDragged(null);
    }
  };

  return {
    /** What `--screen-preview-width` takes; undefined for the default. */
    width: shown === null ? undefined : `${String(shown)}px`,
    handle: {
      "aria-valuenow": dragged ?? size?.width,
      "aria-valuemin": size?.min,
      "aria-valuemax": size?.max,
      onPointerDown: (event: PointerEvent<HTMLElement>) => {
        if (!event.isPrimary || event.button !== 0 || box.current === null) {
          return;
        }
        const from = measure(box.current);
        if (from === null) {
          return;
        }
        // No text selection while dragging. The focus comes here so Escape
        // cancels, but a touch leaves it, and an open keyboard, alone.
        event.preventDefault();
        if (event.pointerType !== "touch") {
          event.currentTarget.focus({ preventScroll: true });
        }
        event.currentTarget.setPointerCapture(event.pointerId);
        drag.current = {
          pointerId: event.pointerId,
          x: event.clientX,
          size: from,
          outward,
          width: null,
        };
      },
      onPointerMove: (event: PointerEvent<HTMLElement>) => {
        const current = drag.current;
        if (current?.pointerId !== event.pointerId) {
          return;
        }
        const moved = (event.clientX - current.x) * current.outward;
        const next = within(current.size, current.size.width + moved);
        if (next !== (current.width ?? current.size.width)) {
          current.width = next;
          setDragged(next);
        }
      },
      onPointerUp: (event: PointerEvent<HTMLElement>) => {
        const current = drag.current;
        if (current?.pointerId !== event.pointerId) {
          return;
        }
        drag.current = null;
        setDragged(null);
        // A press, or a drag back to where it started, chooses nothing.
        if (current.width !== null && current.width !== current.size.width) {
          onChoose(current.width);
        }
      },
      onPointerCancel: cancel,
      onLostPointerCapture: cancel,
      onKeyDown: (event: KeyboardEvent<HTMLElement>) => {
        const current = drag.current;
        if (current !== null) {
          if (event.key === "Escape") {
            event.preventDefault();
            drag.current = null;
            setDragged(null);
            event.currentTarget.releasePointerCapture(current.pointerId);
          }
          return;
        }
        const from = box.current === null ? null : measure(box.current);
        if (from === null) {
          return;
        }
        let next: number;
        switch (event.key) {
          case "ArrowLeft":
            next = from.width - STEP * outward;
            break;
          case "ArrowRight":
            next = from.width + STEP * outward;
            break;
          case "Home":
            next = from.min;
            break;
          case "End":
            next = from.max;
            break;
          default:
            return;
        }
        event.preventDefault();
        next = within(from, next);
        if (next !== from.width) {
          onChoose(next);
        }
      },
      onDoubleClick: () => {
        onChoose(null);
      },
    },
  };
}
