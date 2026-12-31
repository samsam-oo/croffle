/**
 * The keys that zoom, as in every browser: Command or Ctrl with plus, minus
 * or zero. The apps for computers have no such keys of their own; they mark
 * the page before any script runs (native/) and take a step from it. In
 * browsers, on phones and in older apps nothing here acts.
 */

import { invoke } from "@tauri-apps/api/core";

import { apple, matchesShortcut, SHORTCUTS } from "./ui";

/** The held keys of a key event. */
export type KeyPress = Pick<
  KeyboardEvent,
  "key" | "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey"
>;

/** One zoom further out or in, or back to 100 %. */
export type ZoomStep = -1 | 0 | 1;

/**
 * The zoom step of a key event, or null for any other key: Command or Control
 * with plus (also unshifted, as `=`), minus, or zero, on the number pad too.
 */
export function zoomKey(event: KeyPress): ZoomStep | null {
  // With both held, AltGr is writing a character.
  if (!(event.ctrlKey || event.metaKey) || event.altKey) {
    return null;
  }
  switch (event.key) {
    case "+":
    case "=":
      return 1;
    case "-":
    case "_":
      return -1;
    case "0":
      return 0;
  }
  // Some layouts write a zero only with Shift.
  if (event.code === "Digit0" && !event.shiftKey) {
    return 0;
  }
  // Another script's layout, or an input method that keeps the key to itself,
  // still means the sign on the key. An accented letter there does not.
  if (
    event.key === "Process" ||
    /^(?!\p{Script=Latin})[\p{L}\p{M}]$/u.test(event.key)
  ) {
    switch (event.code) {
      case "Equal":
      case "NumpadAdd":
        return 1;
      case "Minus":
      case "NumpadSubtract":
        return -1;
      case "Numpad0":
        return 0;
    }
  }
  return null;
}

/** Whether the app around this page zooms it. */
export function zoomsPage(): boolean {
  return document.documentElement.dataset["croffleZoom"] === "true";
}

/** The app keeps the size and its limits. */
function zoomPage(step: ZoomStep): void {
  invoke("zoom_page", { step }).catch(() => undefined);
}

/** The step of a key press for the page, with only this system's own key. */
function pageStep(event: KeyboardEvent): ZoomStep | null {
  const mac = apple();
  return zoomsPage() && event.metaKey === mac && event.ctrlKey !== mac
    ? zoomKey(event)
    : null;
}

/**
 * Zooms the page in the apps for computers, for the page's lifetime. What
 * takes the key itself keeps it: a bot's browser under the user's control, a
 * remote screen, or a shortcut that the user gave these keys.
 */
export function zoomByKeys(): void {
  window.addEventListener("keydown", (event) => {
    const step = event.defaultPrevented ? null : pageStep(event);
    if (
      step !== null &&
      !SHORTCUTS.some((name) => matchesShortcut(event, name))
    ) {
      // Or macOS sounds an alert for a key without a use.
      event.preventDefault();
      zoomPage(step);
    }
  });
  // Some dialogs keep every key from the window, and a shortcut may have
  // nothing to do: what nobody took by the end of the press zooms as well.
  window.addEventListener(
    "keydown",
    (event) => {
      const step = pageStep(event);
      if (step !== null) {
        window.setTimeout(() => {
          if (!event.defaultPrevented) zoomPage(step);
        });
      }
    },
    true,
  );
}
