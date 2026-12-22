import { type RefObject, useLayoutEffect, useRef } from "react";

const REDUCED_MOTION = "(prefers-reduced-motion: reduce)";

function px(value: number): string {
  return `${String(value)}px`;
}

/**
 * Glides the end of `line`, and with it whatever follows it in its row, to
 * its new place whenever `text`, what the line says, changes. The text itself
 * is new at once and laid out as it stays: a longer line is uncovered from
 * its old end on, a shorter one gives its room back. A change on the way goes
 * on from where the end shows. Nothing moves at first, with reduced motion,
 * or when `lead`, what the line starts counting from, changed as well. The
 * motion is a Web Animation, so no inline style is written.
 */
export function useLineGlide(
  line: RefObject<HTMLElement | null>,
  text: string,
  lead: string | undefined,
) {
  const last = useRef({ text, lead });
  /** The line's width as last laid out, before any change now rendering. */
  const width = useRef(0);
  const motion = useRef<Animation | null>(null);

  useLayoutEffect(() => {
    const element = line.current;
    if (element === null || typeof ResizeObserver === "undefined") {
      return;
    }
    const observer = new ResizeObserver(() => {
      width.current = element.getBoundingClientRect().width;
    });
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [line]);

  useLayoutEffect(() => {
    const before = last.current;
    last.current = { text, lead };
    const element = line.current;
    if (element === null || (before.text === text && before.lead === lead)) {
      return;
    }
    // Only a glide still under way gives the line a margin.
    const from =
      width.current + Number.parseFloat(getComputedStyle(element).marginRight);
    motion.current?.cancel();
    if (
      before.lead !== lead ||
      typeof element.animate !== "function" ||
      !("matchMedia" in window) ||
      window.matchMedia(REDUCED_MOTION).matches
    ) {
      return;
    }
    const to = element.getBoundingClientRect().width;
    width.current = to;
    // Without a width it is not on screen, or was not until now.
    if (from <= 0 || to <= 0 || Math.abs(to - from) < 1) {
      return;
    }
    // Held at its final width, so its text neither wraps nor is cut on the
    // way; rounded up, as a hair less than the text needs would do both.
    const held = Math.ceil(to);
    width.current = held;
    motion.current = element.animate(
      {
        width: [px(held), px(held)],
        flexShrink: [0, 0],
        marginRight: [px(from - held), px(to - held)],
        // Cut only at its end: above and below, the text may move freely.
        clipPath: [
          `inset(-100% ${px(held - from)} -100% 0px)`,
          `inset(-100% ${px(held - to)} -100% 0px)`,
        ],
      },
      // The curve of --ease-standard in tokens.css.
      { duration: 200, easing: "cubic-bezier(0.2, 0, 0, 1)" },
    );
  }, [line, text, lead]);
}
