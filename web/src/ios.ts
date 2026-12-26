/**
 * What the page does only in the iOS app, which marks it before any script
 * runs (native/). Everywhere else, the macOS app and iOS browsers included,
 * nothing here has an effect.
 */

import { invoke } from "@tauri-apps/api/core";

/** Whether this page runs in the iOS app. */
export function inIosApp(): boolean {
  return document.documentElement.dataset["croffleIos"] === "true";
}

/**
 * Plays a short haptic: `selection` for a choice that changes under the
 * finger, `lift` for a row picked up, the firmest, `impact` for an action
 * that lands, `success` for a finished task. A missing or refused one, such
 * as `lift` in an app built before it, is no problem of the action it
 * accompanies.
 */
export function haptic(
  kind: "selection" | "lift" | "impact" | "success",
): void {
  if (!inIosApp()) return;
  invoke("ios_haptic", { kind }).catch(() => undefined);
}

/** The theme last handed to the app, unless it refused it. */
let sentDark: boolean | null = null;

/**
 * Gives the app's own surfaces, the area behind the page and the keyboard,
 * the page's theme. Sent only when it changes; one the app did not take is
 * sent again with the next call.
 */
export function syncTheme(dark: boolean): void {
  if (!inIosApp() || dark === sentDark) return;
  sentDark = dark;
  invoke("ios_theme", { dark }).catch(() => {
    if (sentDark === dark) sentDark = null;
  });
}

/** Movement up to this far, in CSS px, is still a tap. */
const SLOP_PX = 10;
/** A swipe down this far closes the keyboard. */
const SWIPE_PX = 40;
/**
 * A finger resting this long is a press: it selects text, moves the caret,
 * opens a menu, or picks up a row. No later than the roster's long press.
 */
const HOLD_MS = 400;
/** Zoomed in beyond this, one finger pans the page. */
const ZOOMED = 1.01;

/** Input types without an on-screen keyboard or picker to close. */
const NO_KEYBOARD =
  /^(?:button|checkbox|color|file|hidden|image|radio|range|reset|submit)$/;

/**
 * What answers a tap itself: controls, which may take or keep the focus, and
 * the popups of a field, which leave it there.
 */
const ANSWERS_TAP =
  "a[href],button,input,select,textarea,label,summary,[role=listbox],[role=menu],[role=toolbar]";

type Field = HTMLInputElement | HTMLTextAreaElement;

/** One finger on the page while a text field has the focus. */
interface Gesture {
  readonly field: Field;
  readonly target: Element;
  readonly x: number;
  readonly y: number;
  readonly at: number;
  /** The selection in the field, null for types that report none. */
  readonly from: number | null;
  readonly to: number | null;
  /** Whether a swipe down moves content under the finger. */
  readonly scrolls: boolean;
  /** Whether the finger went beyond a tap, downward. */
  swiping: boolean;
}

function focusedField(): Field | null {
  const focused = document.activeElement;
  return focused instanceof HTMLTextAreaElement ||
    (focused instanceof HTMLInputElement && !NO_KEYBOARD.test(focused.type))
    ? focused
    : null;
}

/** The gesture `event` begins, or null for one that is not ours. */
function begin(event: TouchEvent): Gesture | null {
  const touch = event.touches[0];
  const { target } = event;
  if (
    touch === undefined ||
    event.touches.length > 1 ||
    event.defaultPrevented ||
    !(target instanceof Element)
  ) {
    return null;
  }
  const field = focusedField();
  if (field === null) return null;
  let scrolls = (window.visualViewport?.scale ?? 1) > ZOOMED;
  for (
    let element: Element | null = target;
    element !== null &&
    element !== document.body &&
    element !== document.documentElement;
    element = element.parentElement
  ) {
    // A drag handle, or the picture of a screen or browser under control.
    if (getComputedStyle(element).touchAction === "none") return null;
    if (element.scrollTop > 0) {
      // Through a long draft the finger may well end over the keyboard.
      if (element instanceof HTMLTextAreaElement) return null;
      scrolls = true;
    }
  }
  return {
    field,
    target,
    x: touch.clientX,
    y: touch.clientY,
    at: event.timeStamp,
    from: field.selectionStart,
    to: field.selectionEnd,
    scrolls,
    swiping: false,
  };
}

/** Whether a finger at `y` is past the visible page, on the keyboard. */
function onKeyboard(y: number): boolean {
  const viewport = window.visualViewport;
  return viewport ? y >= viewport.offsetTop + viewport.height : false;
}

/** Whether the finger may be selecting text or dragging the caret. */
function selects({ field, from, to }: Gesture): boolean {
  return (
    from !== to ||
    field.selectionStart !== from ||
    field.selectionEnd !== to ||
    document.getSelection()?.type === "Range"
  );
}

/**
 * In the iOS app, whose keyboard has no Done button, lets a tap beside the
 * controls or a swipe down take the focus from a text field and so close the
 * keyboard. Where the swipe scrolls, it closes only once the finger reaches
 * the keyboard, as in the system's own chats. An input method's composition,
 * a selection, a long press, a second finger, and a sideways or upward move
 * are left alone, as is anything a component handles itself. It only listens:
 * scrolling and clicks go on as they would. Returns the function that stops
 * it, or null outside the app.
 */
export function closeKeyboardByTouch(): (() => void) | null {
  if (!inIosApp()) return null;
  let gesture: Gesture | null = null;
  let composing = false;

  const close = ({ field }: Gesture) => {
    gesture = null;
    // The focus may have moved on under the finger.
    if (!composing && document.activeElement === field) field.blur();
  };
  const listening = new AbortController();
  const options = { passive: true, signal: listening.signal };

  document.addEventListener(
    "touchstart",
    (event) => {
      gesture = begin(event);
    },
    options,
  );
  document.addEventListener(
    "touchmove",
    (event) => {
      const touch = event.touches[0];
      if (gesture === null || touch === undefined) return;
      if (event.defaultPrevented) {
        gesture = null;
        return;
      }
      const across = Math.abs(touch.clientX - gesture.x);
      const down = touch.clientY - gesture.y;
      if (!gesture.swiping) {
        if (Math.hypot(across, down) <= SLOP_PX) return;
        if (down <= across || event.timeStamp - gesture.at >= HOLD_MS) {
          gesture = null;
          return;
        }
        gesture.swiping = true;
      }
      if (
        down < SWIPE_PX ||
        down <= across ||
        (gesture.scrolls && !onKeyboard(touch.clientY))
      ) {
        return;
      }
      if (selects(gesture)) gesture = null;
      else close(gesture);
    },
    options,
  );
  document.addEventListener(
    "touchend",
    (event) => {
      const ended = gesture;
      gesture = null;
      if (
        ended !== null &&
        !ended.swiping &&
        !event.defaultPrevented &&
        event.timeStamp - ended.at < HOLD_MS &&
        ended.target.closest(ANSWERS_TAP) === null
      ) {
        close(ended);
      }
    },
    options,
  );
  document.addEventListener(
    "touchcancel",
    () => {
      gesture = null;
    },
    options,
  );
  document.addEventListener(
    "compositionstart",
    () => {
      composing = true;
    },
    options,
  );
  // Not every browser ends the composition before the field loses focus.
  for (const type of ["compositionend", "focusout"]) {
    document.addEventListener(
      type,
      () => {
        composing = false;
      },
      options,
    );
  }
  return () => {
    listening.abort();
  };
}
