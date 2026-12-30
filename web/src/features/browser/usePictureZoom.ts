import {
  type PointerEvent,
  type RefObject,
  useEffect,
  useEffectEvent,
  useRef,
} from "react";

import { pictureScale } from "./input";

/** The largest size, by the fitted one. */
const MAX_SCALE = 6;
/** What two taps enlarge the picture to. */
const TAPPED_SCALE = 2.5;
/** How long and how far apart two taps may be, in ms and CSS pixels. */
const DOUBLE_TAP_MS = 300;
const DOUBLE_TAP_SLOP = 32;
/** How far a finger may wander and still tap, in CSS pixels. */
const SLOP = 8;

interface Point {
  readonly x: number;
  readonly y: number;
}

/** The size by the fitted one, and where the upper left corner is. */
interface View extends Point {
  readonly scale: number;
}

const FITTED: View = { scale: 1, x: 0, y: 0 };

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

/** `at`, kept so that `length` leaves no room in `room` that it could fill. */
function within(at: number, start: number, length: number, room: number) {
  return Math.min(-start, Math.max(room - start - length, at));
}

/**
 * Lets fingers enlarge the picture on `canvas` and move it, only here: the
 * page itself, which the bot shares, keeps its size. `layer` is the element
 * right around the canvas, as large as the room there is and transformed from
 * its upper left corner, so the canvas's own box tells where the picture is.
 *
 * Fitted, the picture lies in the middle. Enlarged, it always fills what
 * it can of the room, so none of its edges is out of reach. It moves without
 * a render, and is fitted again whenever `shown` changes.
 */
export function usePictureZoom(
  layer: RefObject<HTMLElement | null>,
  canvas: RefObject<HTMLCanvasElement | null>,
  shown: string,
) {
  const view = useRef(FITTED);
  const points = useRef(new Map<number, Point>());
  /** The fingers that are down did more than tap. */
  const moved = useRef(false);
  const tapped = useRef<(Point & { readonly time: number }) | null>(null);

  /** Shows the picture at `next`, or as near to it as it may be. */
  const show = ({ scale, x, y }: View) => {
    const element = layer.current;
    const picture = canvas.current;
    if (element === null || picture === null) {
      return;
    }
    if (scale === 1) {
      view.current = FITTED;
      element.style.removeProperty("transform");
      return;
    }
    const { offsetWidth: width, offsetHeight: height } = element;
    const size = pictureScale({ width, height }, picture) * scale;
    const across = picture.width * size;
    const down = picture.height * size;
    const next = {
      scale,
      x:
        across < width
          ? (width - width * scale) / 2
          : within(x, (width * scale - across) / 2, across, width),
      y:
        down < height
          ? (height - height * scale) / 2
          : within(y, (height * scale - down) / 2, down, height),
    };
    view.current = next;
    element.style.setProperty(
      "transform",
      `translate(${String(next.x)}px, ${String(next.y)}px) scale(${String(scale)})`,
    );
  };

  /** Zooms by `ratio` and brings what shows at `from` to `to`. */
  const change = (ratio: number, from: Point, to: Point) => {
    const room = layer.current?.parentElement?.getBoundingClientRect();
    if (room === undefined) {
      return;
    }
    const { scale, x, y } = view.current;
    const next = Math.min(MAX_SCALE, Math.max(1, scale * ratio));
    const grown = next / scale;
    show({
      scale: next,
      x: to.x - room.left - (from.x - room.left - x) * grown,
      y: to.y - room.top - (from.y - room.top - y) * grown,
    });
  };

  const fit = useEffectEvent(() => {
    show(FITTED);
  });
  const keep = useEffectEvent(() => {
    show(view.current);
  });

  useEffect(() => {
    fit();
  }, [shown]);

  useEffect(() => {
    const element = layer.current;
    if (element === null || typeof ResizeObserver === "undefined") {
      return;
    }
    const observer = new ResizeObserver(() => {
      keep();
    });
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [layer]);

  return {
    /** Takes in a finger; whether there are several, which are not a press. */
    down: (event: PointerEvent): boolean => {
      // The first of its kind: what is still here never ended.
      if (event.isPrimary) {
        points.current.clear();
        moved.current = false;
      }
      points.current.set(event.pointerId, {
        x: event.clientX,
        y: event.clientY,
      });
      moved.current ||= points.current.size > 1;
      return points.current.size > 1;
    },
    /** Moves the picture with the fingers; one alone only if it `pans`. */
    move: (event: PointerEvent, pans: boolean) => {
      const from = points.current.get(event.pointerId);
      const to = { x: event.clientX, y: event.clientY };
      if (
        from === undefined ||
        (!moved.current && Math.hypot(to.x - from.x, to.y - from.y) < SLOP)
      ) {
        return;
      }
      moved.current = true;
      const before = gather(points.current);
      points.current.set(event.pointerId, to);
      const after = gather(points.current);
      if (points.current.size > 1 || (pans && view.current.scale > 1)) {
        change(
          before.spread > 0 && after.spread > 0
            ? after.spread / before.spread
            : 1,
          before,
          after,
        );
      }
    },
    /** Lets a finger go; the second of two taps zooms there if it `taps`. */
    up: (event: PointerEvent, taps: boolean) => {
      if (!points.current.delete(event.pointerId) || moved.current || !taps) {
        tapped.current = null;
        return;
      }
      const at = { x: event.clientX, y: event.clientY };
      const last = tapped.current;
      if (
        last === null ||
        event.timeStamp - last.time > DOUBLE_TAP_MS ||
        Math.hypot(at.x - last.x, at.y - last.y) > DOUBLE_TAP_SLOP
      ) {
        tapped.current = { ...at, time: event.timeStamp };
        return;
      }
      tapped.current = null;
      if (view.current.scale > 1) {
        show(FITTED);
      } else {
        change(TAPPED_SCALE, at, at);
      }
    },
    /** The browser took a finger for something of its own. */
    cancel: (event: PointerEvent) => {
      points.current.delete(event.pointerId);
      tapped.current = null;
    },
  };
}
