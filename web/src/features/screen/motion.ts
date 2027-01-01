/**
 * How the screen's window changes its size, and what goes along with it: all of
 * it over one time and curve, so that edges which touch stay together. Only
 * transforms and opacity move, and nothing is laid out on the way.
 */

const REDUCED_MOTION = "(prefers-reduced-motion: reduce)";

/** The curve is --ease-standard in tokens.css. */
export const ZOOM = {
  duration: 380,
  easing: "cubic-bezier(0.2, 0, 0, 1)",
} as const;

/** By then the window is all but there, so what it holds can come in. */
const LATE = 0.45;

/** Where the corners of a surface are told exactly; between them, nearly. */
const STEPS = [0, 0.1, 0.25, 0.5, 0.75, 1];

/** How long the shadow takes to be there again. */
const SHADOW_MS = 150;

/** Whether `element` can move, and the user wants anything to. */
export function moves(element: Element): boolean {
  return (
    typeof element.animate === "function" &&
    "matchMedia" in window &&
    !window.matchMedia(REDUCED_MOTION).matches
  );
}

/** The box of a surface as it shows, with the radius of its corners. */
export interface Surface {
  readonly left: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
  readonly radius: number;
}

/** The surface of `element` as it shows now, also on its way. */
export function surfaceOf(element: HTMLElement): Surface {
  const { left, top, width, height } = element.getBoundingClientRect();
  const { offsetWidth } = element;
  const corner = Number.parseFloat(
    getComputedStyle(element).borderTopLeftRadius,
  );
  return {
    left,
    top,
    width,
    height,
    radius:
      (Number.isFinite(corner) ? corner : 0) *
      (offsetWidth > 0 ? width / offsetWidth : 1),
  };
}

/** Whether two boxes are the same to the eye. */
export function samePlace(one: Surface, other: Surface): boolean {
  return (
    Math.abs(one.left - other.left) < 1 &&
    Math.abs(one.top - other.top) < 1 &&
    Math.abs(one.width - other.width) < 1 &&
    Math.abs(one.height - other.height) < 1
  );
}

/** Changes `element` until `undo` is run, for the time of a motion. */
export function setFor(
  undo: (() => void)[],
  element: HTMLElement,
  styles: Readonly<Record<string, string>>,
): void {
  for (const [name, value] of Object.entries(styles)) {
    const before = element.style.getPropertyValue(name);
    element.style.setProperty(name, value);
    undo.push(() => {
      element.style.setProperty(name, before);
    });
  }
}

/**
 * Gives `element`, drawn at the size of `to` and stretched to go there from
 * `from`, the corners of the one and then of the other.
 */
export function roundOff(
  element: Element,
  from: Surface,
  to: Surface,
): Animation {
  const across = from.width / to.width;
  const down = from.height / to.height;
  return element.animate(
    STEPS.map((step) => {
      const radius = from.radius + (to.radius - from.radius) * step;
      const x = radius / (across + (1 - across) * step);
      const y = radius / (down + (1 - down) * step);
      return {
        offset: step,
        borderRadius: `${String(x)}px / ${String(y)}px`,
      };
    }),
    ZOOM,
  );
}

/**
 * Shows `plate`, an empty `fixed` element that is hidden else, and has it go
 * from `from` to `to` in place of a surface that is there already. Drawn once
 * at the size of `to`, it is only stretched, with corners that stay round.
 */
export function carry(
  undo: (() => void)[],
  plate: HTMLElement,
  from: Surface,
  to: Surface,
): Animation {
  setFor(undo, plate, {
    display: "block",
    left: "0px",
    top: "0px",
    width: `${String(to.width)}px`,
    height: `${String(to.height)}px`,
    "border-radius": `${String(to.radius)}px`,
  });
  // It may be placed within a layer of its own rather than the viewport.
  const origin = plate.getBoundingClientRect();
  plate.style.setProperty("left", `${String(to.left - origin.left)}px`);
  plate.style.setProperty("top", `${String(to.top - origin.top)}px`);
  // Apart from the transform, which can run without the page's own thread.
  const corners = roundOff(plate, from, to);
  const motion = plate.animate(
    {
      transform: [
        `translate(${String(from.left - to.left)}px, ${String(from.top - to.top)}px) scale(${String(from.width / to.width)}, ${String(from.height / to.height)})`,
        "translate(0px, 0px) scale(1, 1)",
      ],
    },
    ZOOM,
  );
  undo.push(() => {
    corners.cancel();
    motion.cancel();
  });
  return motion;
}

/** Brings back the shadow of `element` that was left out on the way. */
export function castShadow(element: Element): Animation {
  return element.animate([{ boxShadow: "none", offset: 0 }], {
    duration: SHADOW_MS,
  });
}

/** Lets `element` come in once the window around it is all but there. */
export function comeLate(undo: (() => void)[], element: Element): void {
  const motion = element.animate(
    [
      { opacity: 0, offset: 0 },
      { opacity: 0, offset: LATE },
    ],
    { duration: ZOOM.duration },
  );
  undo.push(() => {
    motion.cancel();
  });
}

/** Undoes all of `undo`, the last first. */
export function undoAll(undo: (() => void)[]): void {
  while (undo.length > 0) {
    undo.pop()?.();
  }
}
