import { useCallback, useRef, useState } from "react";
import type { MouseEvent, PointerEvent } from "react";

/** The largest size, by the fitted one. */
const MAX_SCALE = 8;
/** What one press of a zoom button multiplies the size by. */
const STEP = 1.5;
/** How far a press moves before it drags instead of clicking, in CSS px. */
const SLOP = 6;

/** How fast a wheel zooms, by px scrolled. */
const WHEEL_RATE = 0.002;
/** The same for a trackpad pinch, which arrives as a wheel of few px. */
const PINCH_RATE = 0.01;
/** The most px of it to take at once: a mouse wheel with Ctrl sends many. */
const PINCH_PX = 25;
/** Height of a line, for a wheel that counts in lines. */
const LINE_PX = 16;

interface Point {
  readonly x: number;
  readonly y: number;
}

/** How the image shows: its size by the fitted one, and its middle's offset. */
interface View extends Point {
  readonly scale: number;
}

const FITTED: View = { scale: 1, x: 0, y: 0 };

/** The pointers that are down, and whether they did more than tap. */
interface Press {
  readonly points: Map<number, Point>;
  moved: boolean;
}

/** WebKit's own event for a trackpad pinch, which it sends no wheel for. */
interface GestureEvent extends Event {
  /** By the size at the start of the pinch. */
  readonly scale: number;
  readonly clientX: number;
  readonly clientY: number;
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

/** The middle of `points`, and how far they lie from it on average. */
function gather(points: ReadonlyMap<number, Point>) {
  let x = 0;
  let y = 0;
  for (const point of points.values()) {
    x += point.x / points.size;
    y += point.y / points.size;
  }
  let spread = 0;
  for (const point of points.values()) {
    spread += Math.hypot(point.x - x, point.y - y) / points.size;
  }
  return { x, y, spread };
}

/**
 * Lets the user zoom the image `src` by wheel, trackpad or two fingers, and
 * drag it while enlarged. `stage` goes on the element around the image, which
 * must have it in its middle and leave touches alone (`touch-action: none`);
 * `image` is the ref of the image, which must not be transformed otherwise.
 *
 * Enlarged, the image always covers the place it has when fitted, so any
 * point of it can stay under the pointer and none of its edges is out of
 * reach. It starts fitted whenever `src` or the element changes.
 *
 * The click that ends a drag or a pinch reaches the stage with its default
 * prevented. The image moves without a render.
 */
export function useImageZoom(src: string | undefined) {
  const surface = useRef<HTMLDivElement>(null);
  const picture = useRef<HTMLImageElement>(null);
  const view = useRef(FITTED);
  const press = useRef<Press>({ points: new Map(), moved: false });
  const [canZoomIn, setCanZoomIn] = useState(true);
  const [canZoomOut, setCanZoomOut] = useState(false);

  /** Shows the image at `next`, or as near to it as it may be. */
  const show = useCallback(({ scale, x, y }: View) => {
    const element = picture.current;
    if (element === null) {
      return;
    }
    const maxX = (element.offsetWidth * (scale - 1)) / 2;
    const maxY = (element.offsetHeight * (scale - 1)) / 2;
    const next = { scale, x: clamp(x, -maxX, maxX), y: clamp(y, -maxY, maxY) };
    view.current = next;
    if (scale === 1) {
      element.style.removeProperty("transform");
    } else {
      element.style.setProperty(
        "transform",
        `translate(${String(next.x)}px, ${String(next.y)}px) scale(${String(scale)})`,
      );
    }
    setCanZoomIn(scale < MAX_SCALE);
    setCanZoomOut(scale > 1);
  }, []);

  /**
   * Zooms by `ratio` and brings what shows at `from` to `to`, both in the
   * viewport; without them, the middle of the stage stays where it is.
   */
  const change = useCallback(
    (ratio: number, from?: Point, to = from) => {
      const box = surface.current?.getBoundingClientRect();
      if (box === undefined) {
        return;
      }
      const middle = {
        x: box.left + box.width / 2,
        y: box.top + box.height / 2,
      };
      const start = from ?? middle;
      const end = to ?? middle;
      const { scale, x, y } = view.current;
      // Rounded, so that zooming in and out again ends at exactly 1.
      const next = clamp(Math.round(scale * ratio * 1e4) / 1e4, 1, MAX_SCALE);
      const grown = next / scale;
      show({
        scale: next,
        x: end.x - middle.x - (start.x - middle.x - x) * grown,
        y: end.y - middle.y - (start.y - middle.y - y) * grown,
      });
    },
    [show],
  );

  // A new `src` makes a new ref, which React then attaches again.
  const image = useCallback(
    (element: HTMLImageElement | null) => {
      picture.current = src === undefined ? null : element;
      show(FITTED);
    },
    [src, show],
  );

  // React's own wheel and touchmove listeners are passive.
  const attach = useCallback(
    (element: HTMLDivElement) => {
      surface.current = element;
      let pinched = 1;

      const onWheel = (event: WheelEvent) => {
        event.preventDefault();
        const { ctrlKey, deltaMode, deltaY } = event;
        let px = deltaY;
        if (deltaMode === WheelEvent.DOM_DELTA_LINE) {
          px *= LINE_PX;
        } else if (deltaMode === WheelEvent.DOM_DELTA_PAGE) {
          px *= element.clientHeight;
        }
        const power = ctrlKey
          ? clamp(px, -PINCH_PX, PINCH_PX) * PINCH_RATE
          : px * WHEEL_RATE;
        change(Math.exp(-power), { x: event.clientX, y: event.clientY });
      };
      const onGesture = (event: Event) => {
        event.preventDefault();
        const { scale, clientX, clientY } = event as GestureEvent;
        // On iOS it comes with two fingers, which zoom as pointers.
        if (event.type === "gesturechange" && press.current.points.size === 0) {
          change(scale / pinched, { x: clientX, y: clientY });
        }
        pinched = scale;
      };
      // Chromium takes a flung swipe as a fling even where `touch-action` is
      // none, and the next tap then only stops it, without a click.
      const keepNextTap = (event: TouchEvent) => {
        if (press.current.moved && event.cancelable) {
          event.preventDefault();
        }
      };
      const onResize = () => {
        show(view.current);
      };

      element.addEventListener("wheel", onWheel, { passive: false });
      element.addEventListener("gesturestart", onGesture);
      element.addEventListener("gesturechange", onGesture);
      element.addEventListener("touchmove", keepNextTap, { passive: false });
      window.addEventListener("resize", onResize);
      return () => {
        surface.current = null;
        element.removeEventListener("wheel", onWheel);
        element.removeEventListener("gesturestart", onGesture);
        element.removeEventListener("gesturechange", onGesture);
        element.removeEventListener("touchmove", keepNextTap);
        window.removeEventListener("resize", onResize);
      };
    },
    [change, show],
  );

  const zoomIn = useCallback(() => {
    change(STEP);
  }, [change]);
  const zoomOut = useCallback(() => {
    change(1 / STEP);
  }, [change]);
  const reset = useCallback(() => {
    show(FITTED);
  }, [show]);

  return {
    stage: {
      ref: attach,
      onPointerDown: (event: PointerEvent<HTMLDivElement>) => {
        if (event.button !== 0) {
          return;
        }
        const { points } = press.current;
        // The first of its kind: what is still here never ended.
        if (event.isPrimary) {
          points.clear();
        }
        // A second finger makes it a pinch, even one that rests.
        press.current.moved = points.size > 0;
        points.set(event.pointerId, { x: event.clientX, y: event.clientY });
        event.currentTarget.setPointerCapture(event.pointerId);
      },
      onPointerMove: (event: PointerEvent<HTMLDivElement>) => {
        const { points, moved } = press.current;
        const from = points.get(event.pointerId);
        if (from === undefined) {
          return;
        }
        const to = { x: event.clientX, y: event.clientY };
        if (!moved && Math.hypot(to.x - from.x, to.y - from.y) < SLOP) {
          return;
        }
        press.current.moved = true;
        const before = gather(points);
        points.set(event.pointerId, to);
        const after = gather(points);
        change(
          before.spread > 0 && after.spread > 0
            ? after.spread / before.spread
            : 1,
          before,
          after,
        );
      },
      onPointerUp: (event: PointerEvent<HTMLDivElement>) => {
        press.current.points.delete(event.pointerId);
      },
      onPointerCancel: (event: PointerEvent<HTMLDivElement>) => {
        press.current.points.delete(event.pointerId);
        press.current.moved = true;
      },
      // The menu may keep the end of the press to itself.
      onContextMenu: () => {
        press.current.points.clear();
        press.current.moved = true;
      },
      onClickCapture: (event: MouseEvent<HTMLDivElement>) => {
        // Without a count it comes from the keyboard or from a script.
        if (press.current.moved && event.detail !== 0) {
          event.preventDefault();
        }
        press.current.moved = false;
      },
    },
    image,
    zoomIn,
    zoomOut,
    reset,
    canZoomIn: src !== undefined && canZoomIn,
    canZoomOut: src !== undefined && canZoomOut,
  };
}
