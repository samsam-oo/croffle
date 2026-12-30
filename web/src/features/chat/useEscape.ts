import { useEffect, useEffectEvent, type RefObject } from "react";

import { modalOpen } from "../../ui";

/** Fields that take an Escape themselves. */
const EDITABLE = "input, select, textarea, [contenteditable]";

/**
 * Calls `onEscape` for an Escape that nothing else took while `active`: from
 * anywhere but a field outside of `own`.
 */
export function useEscape(
  active: boolean,
  own: RefObject<HTMLElement | null>,
  onEscape: (event: KeyboardEvent) => void,
): void {
  const pressed = useEffectEvent((event: KeyboardEvent) => {
    const { target } = event;
    if (
      event.key !== "Escape" ||
      event.repeat ||
      event.defaultPrevented ||
      !(target instanceof Element) ||
      (target.closest(EDITABLE) !== null &&
        own.current?.contains(target) !== true) ||
      modalOpen()
    ) {
      return;
    }
    onEscape(event);
  });
  // Last, on the window: whatever Escape closes or cancels handles it before.
  useEffect(() => {
    if (!active) {
      return;
    }
    const listener = (event: KeyboardEvent) => {
      pressed(event);
    };
    window.addEventListener("keydown", listener);
    return () => {
      window.removeEventListener("keydown", listener);
    };
  }, [active]);
}
