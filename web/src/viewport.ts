/**
 * The visible viewport as CSS lengths for tokens.css.
 *
 * iOS Safari lays its keyboard over the page: the layout viewport and 100dvh
 * keep their height (`interactive-widget` is not supported there), and
 * Safari pans the visible area down to a focused field. The Visual Viewport
 * API reports what is actually on screen: its height, and its offset from
 * the top of the layout viewport. tokens.css sizes and places the shell and
 * dialog scrims with them, and derives the keyboard's cover from them.
 *
 * Each change of these lengths styles every element that inherits them, so
 * they are declared only while the visible area is not the whole layout
 * viewport. Otherwise, as where the page resizes for the keyboard, 100dvh in
 * tokens.css says the same, and only what uses it is styled again.
 *
 * While pinch-zoomed the visual viewport is a magnified window onto the
 * page, not a smaller screen, so the last unzoomed lengths stay and the user
 * pans over the page as usual. Nothing is declared until a first unzoomed
 * reading, nor without the API; tokens.css then falls back to the dynamic
 * viewport.
 */

import { inIosApp } from "./ios";

/** The visual viewport readings used, as `VisualViewport` reports them. */
export interface VisibleViewport extends EventTarget {
  readonly height: number;
  readonly offsetTop: number;
  readonly scale: number;
}

/** The visible part of the layout viewport, in CSS px. */
export interface VisibleArea {
  /** Height of the visible area. */
  readonly height: number;
  /** Distance of its top edge below the layout viewport's top edge. */
  readonly top: number;
}

/** Scales this close to 1 count as unzoomed (rounding in the reading). */
const UNZOOMED = 0.01;

/** Rounds to hundredths of a px: never exponent notation, no jitter. */
function px(value: number) {
  return Math.round(value * 100) / 100;
}

/**
 * The visible area at `viewport`, or `null` while pinch-zoomed or without a
 * height to show (as while the page is hidden). An overscroll bounce can
 * report a negative offset; the area then starts at the top.
 */
export function visibleArea(viewport: VisibleViewport): VisibleArea | null {
  if (Math.abs(viewport.scale - 1) > UNZOOMED) return null;
  const height = px(viewport.height);
  if (!(height > 0)) return null;
  return { height, top: Math.max(0, px(viewport.offsetTop)) };
}

/**
 * Hands `write` the visible area, or `null` for the whole layout viewport,
 * whenever the viewport resizes (keyboard, browser bars, rotation) or pans,
 * and now unless it is whole. Only when that changes, and never while
 * pinch-zoomed. Viewport events already arrive once per rendered frame, so
 * the area is written in the same frame. `resize` also sees resizes that
 * don't change it. Returns the function that stops listening.
 */
export function trackVisibleArea(
  viewport: VisibleViewport,
  write: (area: VisibleArea | null) => void,
  resize?: (height: number) => void,
) {
  let written: VisibleArea | null = null;
  const update = (event?: Event) => {
    const area = visibleArea(viewport);
    if (area === null) return;
    if (event?.type !== "scroll") resize?.(area.height);
    // `innerHeight`, the layout viewport's, is in whole px.
    const whole =
      area.top === 0 && Math.abs(window.innerHeight - area.height) < 1;
    const next = whole ? null : area;
    if (next?.height === written?.height && next?.top === written?.top) return;
    written = next;
    write(next);
  };
  update();
  viewport.addEventListener("resize", update);
  viewport.addEventListener("scroll", update);
  return () => {
    viewport.removeEventListener("resize", update);
    viewport.removeEventListener("scroll", update);
  };
}

/**
 * Declares the visible area for this document, on the body: Chromium styles
 * everything again when the root's lengths change, also what overrides them.
 * Set through the CSSOM, which the Content Security Policy allows, and not in
 * a style sheet: WebKit rebuilds all style rules when one changes. Returns
 * the function that stops tracking and takes the lengths back, or `null`
 * where the API is missing.
 */
export function showVisibleArea(): (() => void) | null {
  // Undefined, despite its type, in browsers without the API.
  const viewport = window.visualViewport;
  if (!viewport) return null;
  const { style } = document.body;
  const declare = (area: VisibleArea | null) => {
    if (area === null) {
      style.removeProperty("--viewport-height");
      style.removeProperty("--viewport-top");
    } else {
      style.setProperty("--viewport-height", `${String(area.height)}px`);
      style.setProperty("--viewport-top", `${String(area.top)}px`);
    }
  };

  // No browser bars in the iOS app: ignore only rounding there, so the
  // tabs don't ride the keyboard through the first or last few frames.
  const toleratedLoss = inIosApp() ? 2 : 100;

  // Safari can pan by the keyboard's entire height, so compare heights,
  // not bottom edges. Android can shrink innerHeight too: retain the
  // pre-keyboard height through successive resizes, but not a rotation.
  let width = window.innerWidth;
  let fullHeight = 0;
  let open = false;
  const updateKeyboard = (height: number) => {
    if (width !== window.innerWidth) {
      width = window.innerWidth;
      fullHeight = 0;
    }
    // Focus allows a keyboard to open, but doesn't tell us when it closes:
    // blur may come first, or Android's Back may leave the field focused.
    fullHeight =
      open || document.activeElement?.matches(":read-write")
        ? Math.max(fullHeight, window.innerHeight, height)
        : height;
    const next = fullHeight - height > toleratedLoss;
    if (next === open) return;
    open = next;
    if (!open) fullHeight = height;
    document.documentElement.toggleAttribute("data-keyboard-open", open);
  };
  const stop = trackVisibleArea(viewport, declare, updateKeyboard);
  return () => {
    stop();
    document.documentElement.removeAttribute("data-keyboard-open");
    declare(null);
  };
}
