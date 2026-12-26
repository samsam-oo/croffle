import type { LucideIcon } from "lucide-react";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
  type TouchEvent,
} from "react";
import { createPortal } from "react-dom";

import { haptic } from "../ios";
import { place, type Anchor } from "./place";

/** A quick action: run `onSelect`, or copy `copy` to the clipboard. */
export type QuickAction =
  | {
      readonly label: string;
      readonly icon: LucideIcon;
      readonly onSelect: () => void;
    }
  | {
      readonly label: string;
      readonly icon: LucideIcon;
      readonly copy: string;
    };

type TriggerEvent =
  | MouseEvent<HTMLElement>
  | KeyboardEvent<HTMLElement>
  | TouchEvent<HTMLElement>;

interface Session {
  readonly actions: readonly QuickAction[];
  readonly trigger: HTMLElement;
  readonly anchor: Anchor;
  /** What opened the menu, which decides where the focus goes. */
  readonly by: "pointer" | "keyboard" | "touch";
}

/** Elements inside a trigger that keep the browser's own menu. */
const NATIVE = "a[href], input, textarea, [contenteditable]";

/**
 * How long a finger rests on a trigger before the menu opens, as on a chat
 * row: ahead of the browser's own long press, which selects a word.
 */
const LONG_PRESS_MS = 400;
/** How far a finger may wander before the press counts as a scroll. */
const SLOP_PX = 8;

/** Whether the event is on something in its trigger that `NATIVE` lists. */
function onNative(event: TriggerEvent): boolean {
  const trigger = event.currentTarget;
  const own =
    event.target instanceof Element ? event.target.closest(NATIVE) : null;
  return own !== null && own !== trigger && trigger.contains(own);
}

/** Whether the page's selection holds text inside `trigger`. */
function selects(trigger: HTMLElement): boolean {
  const selection = window.getSelection();
  if (selection === null || selection.isCollapsed) {
    return false;
  }
  for (let index = 0; index < selection.rangeCount; index += 1) {
    if (selection.getRangeAt(index).intersectsNode(trigger)) {
      return true;
    }
  }
  return false;
}

/**
 * Where a handled event opens the menu, or null to leave the event alone.
 * `selected` is whether the trigger held selected text when the press that
 * raised this `contextmenu` began; without it, the selection now counts.
 * A click opens the menu under its trigger: the trigger is then a menu
 * button, such as a row's actions button.
 */
function anchorFor(
  event: Exclude<TriggerEvent, TouchEvent<HTMLElement>>,
  selected?: boolean,
): Anchor | null {
  const trigger = event.currentTarget;
  let anchor: Anchor;
  if (event.type === "click") {
    return event.defaultPrevented ? null : trigger.getBoundingClientRect();
  }
  if ("key" in event) {
    const menuKey =
      event.key === "ContextMenu" || (event.key === "F10" && event.shiftKey);
    if (!menuKey || event.target !== trigger) {
      return null;
    }
    anchor = trigger.getBoundingClientRect();
  } else {
    if (event.type !== "contextmenu" || onNative(event)) {
      return null;
    }
    anchor = {
      left: event.clientX,
      right: event.clientX,
      top: event.clientY,
      bottom: event.clientY,
    };
  }
  if (event.defaultPrevented || (selected ?? selects(trigger))) {
    return null;
  }
  return anchor;
}

/**
 * Follows the finger of a `touchstart` on a trigger until it lifts, and calls
 * `show`, which returns whether the menu opened, once it has rested there: not
 * every browser reports a long press as `contextmenu` (Safari on iOS does
 * not). Moving, scrolling, a second finger, and the browser canceling the
 * touch give the press up; links, fields, and selected text keep the
 * browser's own. Meanwhile the trigger has `data-held`, for which its styles
 * must turn text selection off. Once open, the rest of the touch neither
 * scrolls, selects, clicks, nor opens the browser's menu on the trigger.
 * Returns what lets go of the page, or null if there is no press: it gives up
 * a press that has not opened the menu, and leaves of one that has only the
 * listeners on the touched elements, which keep its end from clicking.
 */
function followPress(
  event: TouchEvent<HTMLElement>,
  show: (anchor: Anchor) => boolean,
): (() => void) | null {
  const trigger = event.currentTarget;
  const finger = event.touches[0];
  if (
    event.touches.length !== 1 ||
    finger === undefined ||
    event.defaultPrevented ||
    onNative(event) ||
    selects(trigger)
  ) {
    return null;
  }
  const { clientX: x, clientY: y } = finger;
  /** Listeners on the touched elements, until the touch ends. */
  const touching = new AbortController();
  /** Listeners on the whole page, at most as long. */
  const onPage = new AbortController();
  const { signal } = touching;
  let opened = false;

  const stop = () => {
    window.clearTimeout(timer);
    touching.abort();
    onPage.abort();
    trigger.removeAttribute("data-held");
  };
  const giveUp = () => {
    if (!opened) {
      stop();
    }
  };
  const press = () => {
    window.clearTimeout(timer);
    opened =
      trigger.isConnected && show({ left: x, right: x, top: y, bottom: y });
    giveUp();
  };
  const timer = window.setTimeout(press, LONG_PRESS_MS);
  trigger.setAttribute("data-held", "");

  // A touch stays with the element it began on, even one a new render of the
  // message took off the page, so only that element is sure to see it end.
  const target = event.target as HTMLElement;
  target.addEventListener(
    "touchmove",
    (moved) => {
      const at = moved.touches[0];
      if (opened) {
        if (moved.cancelable) {
          moved.preventDefault();
        }
      } else if (
        at === undefined ||
        Math.hypot(at.clientX - x, at.clientY - y) > SLOP_PX
      ) {
        stop();
      }
    },
    { passive: false, signal },
  );
  target.addEventListener(
    "touchend",
    (ended) => {
      // No click on the message, or on the menu now under the finger.
      if (opened && ended.cancelable) {
        ended.preventDefault();
      }
      stop();
    },
    { passive: false, signal },
  );
  target.addEventListener("touchcancel", stop, { signal });
  // Where the browser does report the long press, it is this same one. The
  // menu keeps its own from opening.
  trigger.addEventListener(
    "contextmenu",
    (menu) => {
      if (!opened) {
        press();
      }
      if (opened) {
        menu.preventDefault();
        menu.stopPropagation();
      }
    },
    { capture: true, signal },
  );
  window.addEventListener("touchstart", giveUp, {
    capture: true,
    passive: true,
    signal: onPage.signal,
  });
  window.addEventListener(
    "scroll",
    (scrolled) => {
      if (
        scrolled.target instanceof Node &&
        scrolled.target.contains(trigger)
      ) {
        giveUp();
      }
    },
    { capture: true, signal: onPage.signal },
  );
  // A browser may have begun to select the word before `data-held` applied.
  document.addEventListener(
    "selectionchange",
    () => {
      if (selects(trigger)) {
        window.getSelection()?.removeAllRanges();
      }
    },
    { signal: onPage.signal },
  );
  return () => {
    onPage.abort();
    giveUp();
  };
}

function Popup({
  session,
  onClose,
  onCopy,
}: {
  readonly session: Session;
  readonly onClose: () => void;
  readonly onCopy: (text: string) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const { trigger } = session;

  const dismiss = useCallback(() => {
    if (ref.current?.contains(document.activeElement) === true) {
      trigger.focus({ preventScroll: true });
    }
    onClose();
  }, [trigger, onClose]);

  useLayoutEffect(() => {
    const popup = ref.current;
    if (popup === null) {
      return;
    }
    place(popup, session.anchor);
    // Taking the focus from a field would put the on-screen keyboard away,
    // and the resize that follows would close the menu.
    if (
      session.by === "touch" &&
      document.activeElement?.matches("input, textarea") === true
    ) {
      return;
    }
    const first =
      session.by === "keyboard"
        ? popup.querySelector<HTMLElement>('[role="menuitem"]')
        : null;
    (first ?? popup).focus({ preventScroll: true });
  }, [session]);

  useEffect(() => {
    const outside = (event: Event) => {
      if (!(
        event.target instanceof Node && ref.current?.contains(event.target)
      )) {
        dismiss();
      }
    };
    document.addEventListener("pointerdown", outside, true);
    // Capture: scrolling panes do not bubble their scroll events.
    window.addEventListener("scroll", outside, true);
    window.addEventListener("resize", dismiss);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("scroll", outside, true);
      window.removeEventListener("resize", dismiss);
    };
  }, [dismiss]);

  const choose = (action: QuickAction) => {
    dismiss();
    if ("onSelect" in action) {
      action.onSelect();
    } else {
      onCopy(action.copy);
    }
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Escape" || event.key === "Tab") {
      event.preventDefault();
      event.stopPropagation();
      dismiss();
      return;
    }
    const items = Array.from(
      event.currentTarget.querySelectorAll<HTMLElement>('[role="menuitem"]'),
    );
    const index = items.findIndex((item) => item === document.activeElement);
    const last = items.length - 1;
    const moves: Record<string, number> = {
      ArrowDown: index === last ? 0 : index + 1,
      ArrowUp: index <= 0 ? last : index - 1,
      Home: 0,
      End: last,
    };
    const next = moves[event.key];
    if (next !== undefined) {
      event.preventDefault();
      items[next]?.focus();
    }
  };

  return createPortal(
    <div
      ref={ref}
      role="menu"
      aria-label="Quick actions"
      tabIndex={-1}
      data-slot="quick-actions"
      className="
        fixed z-modal flex w-max max-w-full animate-pop-in flex-col
        overflow-y-auto overscroll-contain rounded-xl bg-surface-raised p-1
        text-foreground shadow-md
      "
      onKeyDown={onKeyDown}
      onContextMenu={(event) => {
        event.preventDefault();
      }}
    >
      {session.actions.map((action) => {
        const Icon = action.icon;
        return (
          <button
            key={action.label}
            type="button"
            role="menuitem"
            tabIndex={-1}
            className="
              flex min-h-8 w-full cursor-pointer items-center gap-2 rounded-lg
              px-3 text-left text-sm whitespace-nowrap transition-colors
              duration-150 ease-standard select-none
              hover:bg-muted
              focus-visible:bg-accent focus-visible:outline-2
              focus-visible:outline-ring
              pointer-coarse:min-h-11
            "
            onClick={() => {
              choose(action);
            }}
          >
            <Icon aria-hidden="true" className="size-4 text-muted-foreground" />
            {action.label}
          </button>
        );
      })}
    </div>,
    document.body,
  );
}

/**
 * Follows one long press at a time, for what opens under a resting finger:
 * call the result from `onTouchStart` with what opens it, which returns
 * whether it did (see `followPress`). A tap still clicks.
 */
export function useLongPress(): (
  event: TouchEvent<HTMLElement>,
  show: (anchor: Anchor) => boolean,
) => void {
  /** Lets the last long press go of the page; see `followPress`. */
  const releaseTouch = useRef<(() => void) | null>(null);

  useEffect(
    () => () => {
      releaseTouch.current?.();
    },
    [],
  );

  return useCallback((event, show) => {
    releaseTouch.current?.();
    releaseTouch.current = followPress(event, show);
  }, []);
}

/**
 * Quick actions for one list. Render `menu` once next to the list and call
 * `open` from each trigger's `onContextMenu` and `onKeyDown` (triggers are
 * focusable with `aria-haspopup="menu"`), from a menu button's `onClick`
 * (opens under it), and from `onPointerDown` where the
 * trigger's text is selectable. `open` handles `contextmenu`, the ContextMenu
 * key and Shift+F10 and calls `getActions` only then; selected text on the
 * trigger, and links and fields inside it, keep the browser's menu. A
 * secondary press counts the selection from before it began, since macOS
 * selects the word under it ahead of `contextmenu`; `pointerdown` itself
 * never opens the menu. Called from `onTouchStart` too, `open` also opens the
 * menu at a finger that rests on the trigger, or under a menu button, before
 * it lifts; a trigger's styles must turn text
 * selection off while it has `data-held`; a text field with the focus then
 * keeps it. Escape, Tab, a press outside, scrolling and resizing
 * close the menu; focus returns to the trigger before an action runs. Copy
 * actions appear only where the Clipboard API exists, so not on plain HTTP,
 * and report "Copied." or "Copy failed." in a status message.
 */
export function useQuickActions(): {
  open: (event: TriggerEvent, getActions: () => readonly QuickAction[]) => void;
  menu: ReactNode;
} {
  const [session, setSession] = useState<Session | null>(null);
  const [notice, setNotice] = useState("");
  /** The last secondary press on a trigger, until its `contextmenu`. */
  const press = useRef<{
    readonly trigger: HTMLElement;
    readonly selected: boolean;
  } | null>(null);
  const followTouch = useLongPress();

  useEffect(() => {
    if (notice === "") {
      return;
    }
    const timer = setTimeout(() => {
      setNotice("");
    }, 2000);
    return () => {
      clearTimeout(timer);
    };
  }, [notice]);

  const open = useCallback(
    (event: TriggerEvent, getActions: () => readonly QuickAction[]) => {
      const trigger = event.currentTarget;
      /** Opens the menu if the page can run any of the actions. */
      const show = (anchor: Anchor, by: Session["by"]): boolean => {
        const all = getActions();
        // The Clipboard API exists only in secure contexts.
        const actions =
          (navigator.clipboard as Clipboard | undefined) === undefined
            ? all.filter((action) => !("copy" in action))
            : all;
        if (actions.length === 0) {
          return false;
        }
        setSession({ actions, trigger, anchor, by });
        // For a tap on a menu button or a long press, not a right click.
        if (by === "touch" || event.type === "click") {
          haptic("selection");
        }
        return true;
      };
      if ("touches" in event) {
        followTouch(event, (finger) =>
          show(
            trigger instanceof HTMLButtonElement
              ? trigger.getBoundingClientRect()
              : finger,
            "touch",
          ),
        );
        return;
      }
      const last = press.current;
      // Any later event on a trigger ends the press; only its own
      // contextmenu may use it.
      press.current = null;
      if (event.type === "pointerdown") {
        // Right button, or Ctrl+click as macOS has it. Runs before the
        // press's default, which may select a word.
        if (
          !("key" in event) &&
          (event.button === 2 || (event.button === 0 && event.ctrlKey))
        ) {
          press.current = { trigger, selected: selects(trigger) };
        }
        return;
      }
      const anchor = anchorFor(
        event,
        event.type === "contextmenu" && last?.trigger === trigger
          ? last.selected
          : undefined,
      );
      // A click from Enter or Space has no pointer position (detail 0).
      const keyboard =
        "key" in event || (event.type === "click" && event.detail === 0);
      if (anchor !== null && show(anchor, keyboard ? "keyboard" : "pointer")) {
        event.preventDefault();
      }
    },
    [followTouch],
  );

  const close = useCallback(() => {
    setSession(null);
  }, []);

  const copy = useCallback((text: string) => {
    // `open` offers copy actions only where the clipboard exists.
    navigator.clipboard.writeText(text).then(
      () => {
        setNotice("Copied.");
      },
      () => {
        setNotice("Copy failed.");
      },
    );
  }, []);

  const menu = (
    <>
      {session === null ? null : (
        <Popup session={session} onClose={close} onCopy={copy} />
      )}
      {createPortal(
        <div
          role="status"
          className="
            pointer-events-none fixed inset-x-0 toast-offset z-toast flex
            justify-center
          "
        >
          {notice === "" ? null : (
            <p
              className="
                animate-rise-in rounded-full bg-primary px-4 py-2 text-sm
                font-medium text-primary-foreground shadow-md
              "
            >
              {notice}
            </p>
          )}
        </div>,
        document.body,
      )}
    </>
  );

  return { open, menu };
}
