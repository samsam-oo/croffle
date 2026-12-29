/**
 * Fades the whole page from one theme to the other. A view transition fades a
 * picture of the old page out over the page itself, so replies, screens,
 * scrolling and touches go on underneath, and SVGs, scrollbars and
 * pseudo-elements change along. Webviews without it (iOS before 18) get a
 * transition on every element, for as long as the change takes. `themeFade`
 * on <html> names the kind for the styles in tokens.css.
 */

type Theme = "light" | "dark";

/** The 250 ms of the transitions in tokens.css, and time to get started. */
const ELEMENTS_MS = 500;

/** The color properties that components have transitions of their own for. */
const COLORS = /color|fill|stroke|shadow|background/;

/** Whether a view transition runs, and the theme to show after it. */
let running = false;
let next: Theme | null = null;
let ending: number | undefined;

/**
 * Shows `theme` through `paint`. A change during a view transition waits for
 * its end, as starting another one would first jump to where this one leads.
 * Only the last of several counts.
 */
export function fade(theme: Theme, paint: (theme: Theme) => void): void {
  if (running) {
    next = theme;
    return;
  }
  const { classList, dataset } = document.documentElement;
  if ((theme === "dark") === classList.contains("dark")) return;
  if (
    document.hidden ||
    window.matchMedia("(prefers-reduced-motion: reduce)").matches
  ) {
    paint(theme);
    return;
  }
  if (!("startViewTransition" in document)) {
    dataset["themeFade"] = "elements";
    paint(theme);
    window.clearTimeout(ending);
    ending = window.setTimeout(() => {
      delete dataset["themeFade"];
    }, ELEMENTS_MS);
    return;
  }
  running = true;
  const transition = document.startViewTransition(() => {
    // Only the old page becomes a picture: one of the new page, too, would
    // take no clicks until the end.
    dataset["themeFade"] = "picture";
    paint(theme);
    finishColors();
  });
  // Skipped, as when the page gets hidden: the new theme shows all the same.
  transition.ready.catch(() => undefined);
  const done = () => {
    running = false;
    delete dataset["themeFade"];
    const waiting = next;
    next = null;
    if (waiting !== null) fade(waiting, paint);
  };
  transition.finished.then(done, done);
}

/**
 * Buttons and the like fade their colors by themselves and would trail the
 * rest of the page. Movements go on.
 */
function finishColors(): void {
  for (const animation of document.getAnimations()) {
    if (
      animation instanceof CSSTransition &&
      COLORS.test(animation.transitionProperty)
    ) {
      animation.finish();
    }
  }
}
