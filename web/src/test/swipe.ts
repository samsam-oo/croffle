import { act, createEvent, fireEvent } from "@testing-library/react";

/** The width of the phone swiped on, in CSS px. */
const WIDTH = 390;

function touch(
  kind: "touchStart" | "touchMove" | "touchEnd",
  target: HTMLElement,
  x?: number,
) {
  const event = createEvent[kind](target);
  // jsdom has no `Touch` to put in the event.
  Object.defineProperty(event, "touches", {
    value: x === undefined ? [] : [{ clientX: x, clientY: 300 }],
  });
  fireEvent(target, event);
}

/**
 * Drags `surface` from the left edge of a phone through each `x`, runs
 * `held` with the finger still down, lifts it, and lets the slide after it
 * end. jsdom lays nothing out and has no Web Animations, so the surface gets
 * a width and animations that end only here.
 */
export function swipeFromEdge(
  surface: HTMLElement,
  xs: readonly number[],
  held?: () => void,
) {
  const slides: { onfinish: (() => void) | null }[] = [];
  Object.defineProperties(surface, {
    offsetWidth: { configurable: true, value: WIDTH },
    animate: {
      configurable: true,
      value: () => {
        const slide = {
          currentTime: 0,
          onfinish: null,
          pause: () => undefined,
          cancel: () => undefined,
        };
        slides.push(slide);
        return slide;
      },
    },
  });
  touch("touchStart", surface, 5);
  for (const x of xs) {
    touch("touchMove", surface, x);
  }
  held?.();
  touch("touchEnd", surface);
  act(() => {
    slides.at(-1)?.onfinish?.();
  });
}

/** The moves of a swipe that goes back. */
export const ACROSS = [30, 200, 370] as const;

/** The moves of one that the finger takes back. */
export const RETURNED = [30, 200, 10] as const;
