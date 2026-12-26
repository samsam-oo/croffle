import { type RefObject, useRef } from "react";
import { flushSync } from "react-dom";

const REDUCED_MOTION = "(prefers-reduced-motion: reduce)";

/** The shape of the small view, taken for a picture without one of its own. */
const ASPECT = 16 / 9;

/** The curve is --ease-standard in tokens.css. */
const TIMING = { duration: 300, easing: "cubic-bezier(0.2, 0, 0, 1)" };

/** Fills what the new box leaves free of the old one, inside the clip. */
const FILL = "0 0 0 100vmax var(--color-monitor)";

/** A zoom on its way, by what it started from. */
interface Zoom {
  readonly box: Animation;
  readonly content: Animation | null;
  /** How much wider and taller the new box is than the old one showed. */
  readonly width: number;
  readonly height: number;
  /** Size of the content as it started, by its size in the new box. */
  readonly scale: number;
  /** Lets the elements around the content clip it again. */
  readonly restore: () => void;
}

/** Width by height of the picture in `canvas`, once it has a size. */
function shapeOf(canvas: HTMLCanvasElement | null): number {
  return canvas !== null && canvas.width > 0 && canvas.height > 0
    ? canvas.width / canvas.height
    : ASPECT;
}

/**
 * The box of `element` by its middle, its corners, and the width of a picture
 * of the shape `aspect` fitted into it.
 */
function measure(element: HTMLElement, aspect: number) {
  const { left, top, width, height } = element.getBoundingClientRect();
  return {
    x: left + width / 2,
    y: top + height / 2,
    width,
    height,
    radius: getComputedStyle(element).borderTopLeftRadius,
    fitted: Math.min(width, height * aspect),
  };
}

/** As `measure`, but with the sizes that `zoom`, if on its way, shows now. */
function measureShown(element: HTMLElement, aspect: number, zoom: Zoom | null) {
  const rest = measure(element, aspect);
  const progress = zoom?.box.effect?.getComputedTiming().progress ?? null;
  if (zoom === null || progress === null) {
    return rest;
  }
  const left = 1 - progress;
  return {
    ...rest,
    width: rest.width - zoom.width * left,
    height: rest.height - zoom.height * left,
    fitted: rest.fitted * (1 + (zoom.scale - 1) * left),
  };
}

/**
 * Lets `content` show beyond the elements between it and `box`, which would
 * clip it to the new size. Returns what undoes that.
 */
function unclip(content: HTMLElement, box: HTMLElement): () => void {
  const undo: (() => void)[] = [];
  let around = content.parentElement;
  while (around !== null && around !== box) {
    const { style } = around;
    const { overflow } = style;
    style.overflow = "visible";
    undo.push(() => {
      style.overflow = overflow;
    });
    around = around.parentElement;
  }
  return () => {
    for (const step of undo) {
      step();
    }
  };
}

/**
 * Zooms `picture`, one element that stays mounted in both sizes, between the
 * small and the large view. The returned function makes the `change` of size
 * and zooms from where the picture showed just before, also in the middle of
 * another zoom or glide. Only a change made through it moves anything.
 *
 * The new layout applies at once; the way there is made of Web Animations.
 * `picture` itself is only moved, and clipped to a box that goes from the old
 * one to the new one; the canvas in it, if any, is what is scaled. noVNC
 * measures the elements around its canvas as they show, so scaling those
 * would leave its picture, and the pointer on it, at the size of that moment.
 * The two boxes may differ in shape: what is fitted into them goes on from
 * its exact place. The window around the picture is left to useCorner. With
 * reduced motion the size just changes.
 */
export function useScreenZoom(
  picture: RefObject<HTMLElement | null>,
): (change: () => void) => void {
  const motion = useRef<Zoom | null>(null);

  return (change) => {
    const element = picture.current;
    if (
      element === null ||
      typeof element.animate !== "function" ||
      !("matchMedia" in window) ||
      window.matchMedia(REDUCED_MOTION).matches
    ) {
      change();
      return;
    }
    // Read before React touches the page: the cleanup of a layout effect
    // here would already see the new size.
    const canvas = element.querySelector("canvas");
    const aspect = shapeOf(canvas);
    const last = motion.current;
    const from = measureShown(element, aspect, last);
    flushSync(change);
    if (last !== null) {
      last.box.cancel();
      last.content?.cancel();
      last.restore();
      motion.current = null;
    }
    const to = measure(element, aspect);
    // Above an open keyboard the large view may leave the picture no height.
    if (from.fitted <= 0 || to.fitted <= 0) {
      return;
    }
    const width = to.width - from.width;
    const height = to.height - from.height;
    const scale = from.fitted / to.fitted;
    // Negative where the old box is the larger one.
    const inset = `${String(height / 2)}px ${String(width / 2)}px`;
    const box = element.animate(
      {
        translate: [
          `${String(from.x - to.x)}px ${String(from.y - to.y)}px`,
          "0px 0px",
        ],
        clipPath: [
          `inset(${inset} round ${from.radius})`,
          `inset(0px 0px round ${to.radius})`,
        ],
        boxShadow: [FILL, FILL],
      },
      TIMING,
    );
    const zoom: Zoom = {
      box,
      content: canvas?.animate({ scale: [String(scale), "1"] }, TIMING) ?? null,
      width,
      height,
      scale,
      restore:
        canvas !== null && scale > 1
          ? unclip(canvas, element)
          : () => undefined,
    };
    motion.current = zoom;
    box.onfinish = () => {
      // The finish of a zoom that another one replaced comes too late.
      if (motion.current === zoom) {
        zoom.restore();
        motion.current = null;
      }
    };
  };
}
