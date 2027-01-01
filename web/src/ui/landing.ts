/**
 * Where a notification, a link or a search result leads: the focus goes there
 * for the keyboard and for screen readers, and what was meant is highlighted
 * once. Neither leaves a mark that stays.
 */

/** Set by `trackTouchFocus` while the page is used with the keyboard. */
export const KEY_FOCUS = "data-key-focus";

/**
 * Focuses `element` without scrolling to it. Browsers draw the focus ring for
 * a focus that the page moves, and it stays until the next press. Unless the
 * keyboard is in use, it is left out until a key is pressed.
 */
export function focusQuietly(element: HTMLElement | null | undefined): void {
  if (!element) return;
  if (!document.documentElement.hasAttribute(KEY_FOCUS)) {
    element.dataset["quietFocus"] = "";
    const listening = new AbortController();
    const loud = () => {
      listening.abort();
      delete element.dataset["quietFocus"];
    };
    element.addEventListener("keydown", loud, { signal: listening.signal });
    element.addEventListener("blur", loud, { signal: listening.signal });
  }
  element.focus({ preventScroll: true });
}

/** How long a highlight stays once in sight, in milliseconds. */
const MARKED = 4000;

/**
 * Calls `done` once what the user was led to was highlighted for a while, from
 * when the page is in sight: a link may open in a background tab. Returns
 * what gives up on it.
 */
export function whileMarked(done: () => void): () => void {
  let timer: number | undefined;
  const stop = () => {
    document.removeEventListener("visibilitychange", start);
    window.clearTimeout(timer);
  };
  const start = () => {
    if (timer === undefined && document.visibilityState !== "hidden") {
      timer = window.setTimeout(() => {
        stop();
        done();
      }, MARKED);
    }
  };
  start();
  document.addEventListener("visibilitychange", start);
  return stop;
}

/**
 * Highlights a card as a linked message is, and fades the highlight away.
 * Messages do this themselves (`linked`).
 */
export function highlightOnce(element: HTMLElement): void {
  element.dataset["highlight"] = "on";
  whileMarked(() => {
    element.dataset["highlight"] = "off";
  });
}
