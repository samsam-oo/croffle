const MOBILE_MOTION =
  "(width < 64rem) and (prefers-reduced-motion: no-preference)";
// Match the bubble's send-in curve in tokens.css, settling just before it.
const GLIDE = { duration: 260, easing: "cubic-bezier(0.18, 0.78, 0.22, 1)" };
const moving = new WeakMap<HTMLElement, { by: number; slide: Animation }>();

/** After positioning the scrollport, draw the old rows where they were and glide up. */
export function glideThread(
  list: HTMLElement,
  first: HTMLElement,
  distance?: number,
): Animation | undefined {
  const previous = first.previousElementSibling;
  if (
    !previous ||
    distance === 0 ||
    document.hidden ||
    typeof list.animate !== "function" ||
    !("matchMedia" in window) ||
    !window.matchMedia(MOBILE_MOTION).matches
  ) {
    return undefined;
  }

  const box = list.getBoundingClientRect();
  if (!box.height) return undefined;
  // In a bottom-aligned thread the new rows and their gaps displaced the
  // old end. In a scrolling room only the actual scroll delta counts.
  const shift =
    distance ?? box.bottom - previous.getBoundingClientRect().bottom;
  if (shift <= 0) return undefined;

  // Limit the travel of a tall reply, but keep any unfinished travel intact.
  const last = moving.get(list);
  const progress = last?.slide.effect?.getComputedTiming().progress ?? 1;
  const by = Math.min(shift, 200) + (last?.by ?? 0) * (1 - progress);
  last?.slide.cancel();
  const slide = list.animate(
    { transform: [`translateY(${String(by)}px)`, "translateY(0)"] },
    GLIDE,
  );
  moving.set(list, { by, slide });
  const clear = () => {
    if (moving.get(list)?.slide === slide) moving.delete(list);
  };
  slide.onfinish = clear;
  slide.oncancel = clear;
  return slide;
}
