import {
  Inbox,
  Keyboard,
  RotateCw,
  Search,
  Settings,
  SquarePen,
  X,
  type LucideIcon,
} from "lucide-react";
import { useEffect } from "react";

import { t } from "../i18n";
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
  selectedAt,
  targetSections,
  type Section,
} from "./menu-targets";
import type { MenuEvent } from "./menu-trigger";
import type { Anchor } from "./place";
import { useMenu } from "./quick-actions";
import {
  shortcutCommand,
  shortcutLabel,
  workspaceAction,
  type WorkspaceShortcut,
} from "./shortcuts";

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

/** What an empty place of the workspace offers. */
const WORKSPACE: readonly (readonly [WorkspaceShortcut, LucideIcon])[] = [
  ["newChat", SquarePen],
  ["searchChats", Search],
  ["inbox", Inbox],
  ["settings", Settings],
  ["shortcuts", Keyboard],
];

function workspaceActions(): Section {
  return WORKSPACE.flatMap(([name, icon]) => {
    const onSelect = workspaceAction(name);
    return onSelect === null
      ? []
      : [
          {
            label: t(shortcutCommand(name).title),
            icon,
            shortcut: shortcutLabel(name),
            onSelect,
          },
        ];
  });
}

/** Closes `dialog` by its own button, or by Escape if it has none. */
function closeActions(dialog: HTMLElement): Section {
  const button =
    dialog.querySelector<HTMLElement>("[data-dialog-close]") ??
    dialog.querySelector<HTMLElement>('[data-slot="dialog-close"]');
  if (button?.matches(":disabled") === true) {
    return [];
  }
  return [
    {
      label: t("common.close"),
      icon: X,
      onSelect: () => {
        if (button !== null) {
          button.click();
        } else {
          dialog.dispatchEvent(
            new KeyboardEvent("keydown", {
              key: "Escape",
              bubbles: true,
              cancelable: true,
            }),
          );
        }
      },
    },
  ];
}

/** Where nothing else is, there is still a menu. */
function emptyActions(dialog: HTMLElement | null): Section {
  const actions = dialog === null ? workspaceActions() : closeActions(dialog);
  return actions.length > 0
    ? actions
    : [
        {
          label: t("menu.reload"),
          icon: RotateCw,
          onSelect: () => {
            window.location.reload();
          },
        },
      ];
}

/**
 * The menu of the whole page, instead of the browser's or the app window's.
 * Render it once. It opens on every right click, the Menu key and Shift+F10
 * that nothing before it handled (`preventDefault`), as a message, a chat row
 * or a remote screen does: with what is under the pointer, what is added
 * there (`addMenuActions`), or else what the workspace or the open dialog
 * offers. Shift with a right click leaves a browser its own menu. So does a
 * long press anywhere but on a link or a picture, as the phone's handles for
 * text come with it.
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
      // A right press that kept the selection may not have focused it.
      field?.focus({ preventScroll: true });
      const focused = document.activeElement;
      show({
        actions: actions.length > 0 ? actions : emptyActions(dialog),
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
