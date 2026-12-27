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
 * While pinch-zoomed the visual viewport is a magnified window onto the
 * page, not a smaller screen, so the last unzoomed lengths stay and the user
 * pans over the page as usual. Nothing is declared until a first unzoomed
 * reading, nor without the API or adoptable style sheets; tokens.css then
 * falls back to the dynamic viewport.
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

/** The style rule declaring `area` on the root element. */
export function visibleAreaRule(area: VisibleArea) {
  return `:root{--visual-viewport-height:${String(area.height)}px;--visual-viewport-top:${String(area.top)}px}`;
}

/**
 * Hands `write` the rule for the visible area now and whenever the viewport
 * resizes (keyboard, browser bars, rotation) or pans, only when the rule
 * changes and never while pinch-zoomed. Viewport events already arrive once
 * per rendered frame, so the rule is written in the same frame. `resize`
 * also sees width-only resizes, which don't change the rule. Returns the
 * function that stops listening.
 */
export function trackVisibleArea(
  viewport: VisibleViewport,
  write: (rule: string) => void,
  resize?: (height: number) => void,
) {
  let written: VisibleArea | null = null;
  const update = (event?: Event) => {
    const area = visibleArea(viewport);
    if (area === null) return;
    if (event?.type === "resize" || area.height !== written?.height) {
      resize?.(area.height);
    }
    if (area.height === written?.height && area.top === written.top) return;
    written = area;
    write(visibleAreaRule(area));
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
 * Declares the visible area for this document, in a constructed style sheet
 * it adopts: a sheet holding only those two lengths, so no inline style is
 * written and nothing is injected for the Content Security Policy to refuse.
 * Returns the function that stops tracking and drops the sheet, or `null`
 * where the API or adoptable style sheets are missing.
 */
export function showVisibleArea(): (() => void) | null {
  // Undefined, despite its type, in browsers without the API.
  const viewport = window.visualViewport;
  if (!viewport || !("adoptedStyleSheets" in document)) return null;
  const sheet = new CSSStyleSheet();
  document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];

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
  const stop = trackVisibleArea(
    viewport,
    (rule) => {
      sheet.replaceSync(rule);
    },
    updateKeyboard,
  );
  return () => {
    stop();
    document.documentElement.removeAttribute("data-keyboard-open");
    document.adoptedStyleSheets = document.adoptedStyleSheets.filter(
      (adopted) => adopted !== sheet,
    );
  };
}
