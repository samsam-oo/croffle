import { useRef, type CompositionEvent, type KeyboardEvent } from "react";

interface FieldEvents {
  readonly onCompositionStart: () => void;
  readonly onCompositionEnd: (event: CompositionEvent) => void;
  readonly onKeyDown: (event: KeyboardEvent) => void;
  readonly onKeyUp: (event: KeyboardEvent) => void;
}

/** How long Safari's confirming Enter can follow compositionend. */
const CONFIRM_WINDOW_MS = 100;

/** An iPad also calls itself a Macintosh, but has a touch screen. */
function isDesktopMac(): boolean {
  if (navigator.maxTouchPoints > 1) return false;
  return navigator.userAgent.includes("Macintosh");
}

/**
 * Enter sends, and Shift+Enter starts a new line, as in the chat's message
 * field. An Enter that confirms an input method's text only confirms it:
 * Safari may report it after compositionend. Hangul on a Mac has nothing to
 * confirm, so there the same Enter sends, though Chromium may report it as
 * composing and then only its keyup.
 */
export function useSendOnEnter(send: () => void): FieldEvents {
  const composition = useRef({
    active: false,
    keyed: false,
    endedAt: Number.NEGATIVE_INFINITY,
    /** An Enter pressed while composing, which may still send on release. */
    pending: false,
  });
  return {
    onCompositionStart: () => {
      composition.current = {
        active: true,
        keyed: false,
        endedAt: Number.NEGATIVE_INFINITY,
        pending: false,
      };
    },
    onCompositionEnd: (event) => {
      const ime = composition.current;
      const macHangul = isDesktopMac() && /\p{Script=Hangul}/u.test(event.data);
      ime.active = false;
      ime.pending &&= macHangul;
      ime.endedAt =
        ime.keyed || macHangul ? Number.NEGATIVE_INFINITY : event.timeStamp;
    },
    onKeyDown: (event) => {
      const ime = composition.current;
      const enter = event.key === "Enter" && !event.shiftKey;
      const composing = event.nativeEvent.isComposing;
      const confirming = event.timeStamp - ime.endedAt < CONFIRM_WINDOW_MS;
      ime.endedAt = Number.NEGATIVE_INFINITY;
      ime.pending = enter && composing && ime.active;
      ime.keyed ||= composing;
      if (!enter || composing) return;
      event.preventDefault();
      // Held down, it neither sends again nor opens another line.
      if (!confirming && !event.repeat) send();
    },
    onKeyUp: (event) => {
      const ime = composition.current;
      const sends = ime.pending && !ime.active && event.key === "Enter";
      ime.keyed = false;
      ime.endedAt = Number.NEGATIVE_INFINITY;
      ime.pending = false;
      if (sends && !event.shiftKey) send();
    },
  };
}
