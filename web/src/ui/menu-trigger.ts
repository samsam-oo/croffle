import type { KeyboardEvent, MouseEvent, TouchEvent } from "react";

/** What may ask for quick actions; see `useQuickActions`. */
export type MenuEvent =
  | MouseEvent<HTMLElement>
  | KeyboardEvent<HTMLElement>
  | TouchEvent<HTMLElement>;

/**
 * For a row or button whose click does something else: opens its quick
 * actions on a right click, the Menu key, Shift+F10, and a long press. It
 * also needs `data-held:select-none`.
 */
export function menuTrigger(open: (event: MenuEvent) => void) {
  return {
    "aria-keyshortcuts": "Shift+F10",
    onContextMenu: open,
    onKeyDown: open,
    onTouchStart: open,
  };
}
