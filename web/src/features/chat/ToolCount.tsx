import { useLayoutEffect, useRef } from "react";

const REDUCED_MOTION = "(prefers-reduced-motion: reduce)";

/** The curve is that of --ease-standard in tokens.css. */
const SLIDE = { duration: 200, easing: "cubic-bezier(0.2, 0, 0, 1)" };

/** How far each number moves: enough that the two never overlap. */
const DISTANCE = "0.75em";

/** The share of a slide after which the next number starts one of its own. */
const SETTLED = 0.8;

/**
 * How many tool calls a group holds. The text is always the current number.
 * When it grows, the number slides up into place while the one before leaves
 * above it, drawn by `tool-count` in tokens.css and never part of the text.
 */
export function ToolCount({ count }: { readonly count: number }) {
  const box = useRef<HTMLSpanElement>(null);
  const number = useRef<HTMLSpanElement>(null);
  const previous = useRef(count);
  const slides = useRef<readonly Animation[]>([]);

  useLayoutEffect(() => {
    const before = previous.current;
    previous.current = count;
    if (count === before || box.current === null || number.current === null) {
      return;
    }
    const element = box.current;
    const progress =
      slides.current[0]?.effect?.getComputedTiming().progress ?? 1;
    if (count > before && progress < SETTLED) {
      // The slide under way brings this number in instead. Starting over each
      // time would keep a fast count from ever showing.
      return;
    }
    for (const slide of slides.current) {
      slide.cancel();
    }
    slides.current = [];
    element.removeAttribute("data-from");
    if (
      count < before ||
      typeof element.animate !== "function" ||
      !("matchMedia" in window) ||
      window.matchMedia(REDUCED_MOTION).matches
    ) {
      return;
    }
    element.setAttribute("data-from", String(before));
    const entering = number.current.animate(
      { opacity: [0, 1], translate: [`0 ${DISTANCE}`, "0 0"] },
      SLIDE,
    );
    const leaving = element.animate(
      { opacity: [1, 0], translate: ["0 0", `0 -${DISTANCE}`] },
      { ...SLIDE, pseudoElement: "::before" },
    );
    slides.current = [entering, leaving];
    entering.onfinish = () => {
      if (slides.current[0] === entering) {
        slides.current = [];
        element.removeAttribute("data-from");
      }
    };
  }, [count]);

  return (
    <span ref={box} className="tool-count">
      <span ref={number} className="inline-block">
        {count}
      </span>
    </span>
  );
}
