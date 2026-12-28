import { act } from "@testing-library/react";

/** One animated element, and where it starts and ends. */
export interface Slide {
  readonly element: Element;
  readonly from: string;
  readonly to: string;
  readonly duration: number;
}

interface Playing extends Slide {
  onfinish: (() => void) | null;
}

/**
 * Stands in for Web Animations, which jsdom lacks, so that panes slide: each
 * plays until `finish`, or until it is canceled.
 */
export function stubSlides() {
  const before = Object.getOwnPropertyDescriptor(Element.prototype, "animate");
  const playing = new Set<Playing>();
  Object.defineProperty(Element.prototype, "animate", {
    configurable: true,
    value(
      this: Element,
      { transform }: { transform: readonly [string, string] },
      { duration }: { duration: number },
    ) {
      const slide = {
        element: this,
        from: transform[0],
        to: transform[1],
        duration,
        onfinish: null,
        cancel: () => playing.delete(slide),
      };
      playing.add(slide);
      return slide;
    },
  });
  return {
    /** Those not at rest: also one that has ended and holds its place. */
    playing: (): readonly Slide[] => [...playing],
    of: (element: Element): Slide | undefined =>
      [...playing].find((slide) => slide.element === element),
    /** Ends all of them, as the browser does. */
    finish() {
      act(() => {
        for (const slide of [...playing]) slide.onfinish?.();
      });
    },
    restore() {
      if (before) Object.defineProperty(Element.prototype, "animate", before);
      else Reflect.deleteProperty(Element.prototype, "animate");
    },
  };
}
