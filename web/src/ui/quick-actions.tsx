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
} from "react";
import { createPortal } from "react-dom";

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

type TriggerEvent = MouseEvent<HTMLElement> | KeyboardEvent<HTMLElement>;

interface Session {
  readonly actions: readonly QuickAction[];
  readonly trigger: HTMLElement;
  readonly anchor: Anchor;
  readonly keyboard: boolean;
}

/** Elements inside a trigger that keep the browser's own menu. */
const NATIVE = "a[href], input, textarea, select, [contenteditable]";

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
function anchorFor(event: TriggerEvent, selected?: boolean): Anchor | null {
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
    const own = event.target instanceof Element && event.target.closest(NATIVE);
    if (
      event.type !== "contextmenu" ||
      (own && own !== trigger && trigger.contains(own))
    ) {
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
    const first = session.keyboard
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
        fixed z-modal flex w-max max-w-full flex-col rounded-xl
        bg-surface-raised p-1 text-foreground shadow-md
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
 * Quick actions for one list. Render `menu` once next to the list and call
 * `open` from each trigger's `onContextMenu` and `onKeyDown` (triggers are
 * focusable with `aria-haspopup="menu"`), from a menu button's `onClick`
 * (opens under it), and from `onPointerDown` where the
 * trigger's text is selectable. `open` handles `contextmenu`, the ContextMenu
 * key and Shift+F10 and calls `getActions` only then; selected text on the
 * trigger, and links and fields inside it, keep the browser's menu. A
 * secondary press counts the selection from before it began, since macOS
 * selects the word under it ahead of `contextmenu`; `pointerdown` itself
 * never opens the menu. Escape, Tab, a press outside, scrolling and resizing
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
      const all = anchor === null ? [] : getActions();
      // The Clipboard API exists only in secure contexts.
      const actions =
        (navigator.clipboard as Clipboard | undefined) === undefined
          ? all.filter((action) => !("copy" in action))
          : all;
      if (anchor === null || actions.length === 0) {
        return;
      }
      event.preventDefault();
      setSession({
        actions,
        trigger: event.currentTarget,
        anchor,
        // A click from Enter or Space has no pointer position (detail 0).
        keyboard:
          "key" in event || (event.type === "click" && event.detail === 0),
      });
    },
    [],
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
                animate-fade-in rounded-full bg-primary px-4 py-2 text-sm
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
