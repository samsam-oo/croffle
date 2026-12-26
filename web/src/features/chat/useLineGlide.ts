import { type RefObject, useLayoutEffect, useRef } from "react";

const REDUCED_MOTION = "(prefers-reduced-motion: reduce)";

/** The curve of --ease-standard in tokens.css. */
const GLIDE = { duration: 200, easing: "cubic-bezier(0.2, 0, 0, 1)" };

/**
 * Glides the end of `line`, and the chevron immediately after it, to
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
  const last = useRef({ text, lead, width: 0 });
  const motion = useRef<{
    by: number;
    slide: Animation;
    reveal: Animation | null;
  } | null>(null);

  useLayoutEffect(() => {
    const element = line.current;
    const chevron = element?.nextElementSibling;
    if (
      !element ||
      !chevron ||
      typeof ResizeObserver === "undefined" ||
      typeof element.animate !== "function" ||
      !("matchMedia" in window)
    ) {
      return;
    }
    // Use layout the browser has already done. Observe afresh on a change
    // so even a new count of the same width is recorded before a pane resize.
    const observer = new ResizeObserver(([entry]) => {
      if (!entry) return;
      const before = last.current;
      const width = entry.contentRect.width;
      last.current = { text, lead, width };
      if (before.lead === lead && before.width === width) return;

      const moving = motion.current;
      const progress = moving?.slide.effect?.getComputedTiming().progress ?? 1;
      const from = before.width + (moving?.by ?? 0) * (1 - progress);
      moving?.slide.cancel();
      moving?.reveal?.cancel();
      motion.current = null;
      const by = from - width;
      if (
        before.lead !== lead ||
        before.text === text ||
        before.width === 0 ||
        width === 0 ||
        Math.abs(by) < 1 ||
        window.matchMedia(REDUCED_MOTION).matches
      ) {
        return;
      }
      // Move only the drawing, not the layout, even on a wrapping line.
      const slide = chevron.animate(
        { translate: [`${String(by)}px`, "0px"] },
        GLIDE,
      );
      const reveal =
        by < 0
          ? element.animate(
              {
                clipPath: [
                  `inset(-100% ${String(-by)}px -100% 0px)`,
                  "inset(-100% 0px -100% 0px)",
                ],
              },
              GLIDE,
            )
          : null;
      motion.current = { by, slide, reveal };
    });
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [line, text, lead]);
}
