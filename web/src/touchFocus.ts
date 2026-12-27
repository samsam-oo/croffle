import { composes } from "./ui";

const NAVIGATION_KEYS: Record<string, true> = {
  Tab: true,
  Escape: true,
  ArrowUp: true,
  ArrowDown: true,
  ArrowLeft: true,
  ArrowRight: true,
  Home: true,
  End: true,
  PageUp: true,
  PageDown: true,
  ContextMenu: true,
  F6: true,
  F10: true,
};

/** Mark direct touch before focus moves, even when a control handles the event. */
export function trackTouchFocus(): () => void {
  const root = document.documentElement;
  const attribute = "data-touch-focus";
  const reset = () => {
    root.removeAttribute(attribute);
  };
  const pointer = ({ pointerType }: PointerEvent) => {
    root.toggleAttribute(
      attribute,
      pointerType === "touch" || pointerType === "pen",
    );
  };
  const keyboard = (event: KeyboardEvent) => {
    if (!root.hasAttribute(attribute) || composes(event)) return;
    const { key, target } = event;
    // Space and Return also come from the on-screen keyboard while editing.
    if (
      Object.hasOwn(NAVIGATION_KEYS, key) ||
      event.metaKey ||
      event.ctrlKey ||
      event.altKey ||
      ((key === "Enter" || key === " ") &&
        !(target instanceof Element && target.matches(":read-write")))
    ) {
      reset();
    }
  };

  window.addEventListener("pointerdown", pointer, true);
  window.addEventListener("keydown", keyboard, true);
  // Navigation from browser or OS chrome may not deliver a key to the page.
  window.addEventListener("blur", reset);
  document.addEventListener("visibilitychange", reset);
  return () => {
    window.removeEventListener("pointerdown", pointer, true);
    window.removeEventListener("keydown", keyboard, true);
    window.removeEventListener("blur", reset);
    document.removeEventListener("visibilitychange", reset);
    reset();
  };
}
