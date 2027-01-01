import { useEffect } from "react";

import { haptic } from "../ios";
import { fieldActions } from "./field-actions";
import {
  byTouch,
  dialogAt,
  fieldAt,
  isMenuKey,
  joined,
  leftToBrowser,
  linkSections,
  notePress,
  ownSections,
  selectedAt,
  targetSections,
  type Section,
} from "./menu-targets";
import type { MenuEvent } from "./menu-trigger";
import type { Anchor } from "./place";
import { useMenu } from "./quick-actions";

/** What `addMenuActions` was given for an event on its way to the page. */
const added = new WeakMap<Event, readonly (() => Section)[]>();

/**
 * Adds actions to the menu of the whole page (`ContextMenu`) for one right
 * click or press of a menu key. Call it from `onContextMenu` and `onKeyDown`
 * of what offers them, which needs no menu of its own then and leaves the
 * event alone. `getActions` runs only if the menu opens.
 */
export function addMenuActions(
  { nativeEvent }: MenuEvent,
  getActions: () => Section,
): void {
  added.set(nativeEvent, [...(added.get(nativeEvent) ?? []), getActions]);
}

/**
 * The menu of the whole page, instead of the browser's or the app window's.
 * Render it once. It opens on every right click, the Menu key and Shift+F10
 * that nothing before it handled (`preventDefault`), as a message, a chat row
 * or a remote screen does: with what is under the pointer and what is added
 * there (`addMenuActions`). An empty place has no menu at all. Shift with a
 * right click leaves a browser its own menu. So does a long press anywhere but
 * on a link or a picture, as the phone's handles for text come with it.
 */
export function ContextMenu() {
  const { show, notify, menu } = useMenu();

  useEffect(() => {
    const open = (
      event: Event,
      target: Element,
      by: "pointer" | "keyboard" | "touch",
      anchor: Anchor,
    ) => {
      const field = fieldAt(target);
      const selected = field === null ? selectedAt(target, event) : "";
      const handles = by === "touch" && (field !== null || selected !== "");
      const own = handles
        ? []
        : field !== null
          ? [fieldActions(field, notify)]
          : by === "touch"
            ? linkSections(target, null)
            : selected === ""
              ? ownSections(target, null)
              : targetSections(target, null, selected);
      if (by === "touch" && own.every((section) => section.length === 0)) {
        return;
      }
      event.preventDefault();
      const dialog = dialogAt(target);
      const actions = joined([
        ...own,
        ...(added.get(event) ?? []).map((getActions) => getActions()),
      ]);
      if (actions.length === 0) {
        return;
      }
      // A right press that kept the selection may not have focused it.
      field?.focus({ preventScroll: true });
      const focused = document.activeElement;
      show({
        actions,
        trigger: focused instanceof HTMLElement ? focused : document.body,
        layer: dialog ?? document.body,
        anchor,
        by,
      });
      if (by === "touch") {
        haptic("selection");
      }
    };
    const onContextMenu = (event: MouseEvent) => {
      const { target, clientX: x, clientY: y } = event;
      if (
        !event.defaultPrevented &&
        target instanceof Element &&
        !leftToBrowser(event)
      ) {
        open(event, target, byTouch(event) ? "touch" : "pointer", {
          left: x,
          right: x,
          top: y,
          bottom: y,
        });
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      const { target } = event;
      if (
        !event.defaultPrevented &&
        target instanceof Element &&
        isMenuKey(event)
      ) {
        open(event, target, "keyboard", target.getBoundingClientRect());
      }
    };
    // The last to hear of them, after every handler of the page.
    document.addEventListener("contextmenu", onContextMenu);
    document.addEventListener("keydown", onKeyDown);
    window.addEventListener("pointerdown", notePress, true);
    return () => {
      document.removeEventListener("contextmenu", onContextMenu);
      document.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("pointerdown", notePress, true);
    };
  }, [show, notify]);

  return menu;
}
