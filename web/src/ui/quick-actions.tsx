import { ChevronRight, type LucideIcon } from "lucide-react";
import {
  createContext,
  Fragment,
  use,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type MouseEvent,
  type ReactNode,
  type TouchEvent,
} from "react";
import { createPortal } from "react-dom";

import { copyText } from "../copyText";
import { t, type PlainKey } from "../i18n";
import { haptic } from "../ios";
import { cn } from "./cn";
import {
  byTouch,
  dialogAt,
  fieldAt,
  isMenuKey,
  joined,
  leftToBrowser,
  notePress,
  ownSections,
  selectedAt,
  selects,
  targetSections,
  type Section,
} from "./menu-targets";
import type { MenuEvent } from "./menu-trigger";
import { liftOff, visiblePart, type Lift } from "./lift";
import { place, type Anchor } from "./place";
import { composes } from "./shortcuts";

/**
 * A quick action: run `onSelect`, or copy `copy` to the clipboard, a text or
 * what copies something else and tells whether it did.
 */
export type QuickAction = {
  readonly label: string;
  readonly icon: LucideIcon;
  /** The keys that do the same, shown at the right end. */
  readonly shortcut?: string | undefined;
  /** Begins another group, below a line. */
  readonly apart?: boolean | undefined;
  /** Opens more to choose from, which an arrow at the right end tells. */
  readonly more?: boolean | undefined;
} & (
  | { readonly onSelect: () => void }
  | { readonly copy: string | (() => Promise<boolean>) }
);

/** What a menu has besides its actions. */
export interface QuickActionsOptions {
  /** A line over the actions, such as when the message was sent. */
  readonly heading?: string | undefined;
  /** Room between a menu button and the menu under it, in px; else none. */
  readonly gap?: number | undefined;
  /**
   * For a message: a long press lifts its bubble off the page, which blurs,
   * and puts the menu in line with this end of it.
   */
  readonly lift?: "start" | "end" | undefined;
  /**
   * A row of choices over the actions, such as reactions: buttons with the
   * role `menuitem` or `menuitemcheckbox`. A lifted message has it on its
   * other side, apart from the menu.
   */
  readonly strip?: Strip | undefined;
  /** Called once the menu that opened is closed, whichever way. */
  readonly onClose?: (() => void) | undefined;
}

export interface Strip {
  readonly label: string;
  /** Its buttons, which close the menu by `useMenuClose`. */
  readonly content: ReactNode;
}

const CloseContext = createContext<() => void>(() => undefined);

/** Closes the menu around a strip, and gives the focus back. */
export function useMenuClose(): () => void {
  return use(CloseContext);
}

interface Session extends Omit<QuickActionsOptions, "gap"> {
  readonly actions: readonly QuickAction[];
  /** Gets the focus back from the menu. */
  readonly trigger: HTMLElement;
  /** What the menu is put in: the page, or the open dialog. */
  readonly layer: HTMLElement;
  readonly anchor: Anchor;
  /** What opened the menu, which decides where the focus goes. */
  readonly by: "pointer" | "keyboard" | "touch";
}

/**
 * How long a finger rests on a trigger before the menu opens, as on a chat
 * row: ahead of the browser's own long press, which selects a word.
 */
const LONG_PRESS_MS = 400;
/** Room between what a finger rests on and its menu, in px (spacing 2). */
const TOUCH_GAP = 8;
/**
 * How long after the viewport changed the page may still settle, in ms: a
 * keyboard takes a moment to slide, and a log goes to its end after it.
 */
const SETTLE_MS = 500;
/** How far a finger may wander before the press counts as a scroll. */
const SLOP_PX = 8;

/** Where the menu of a `trigger` goes that a finger rests on. */
function besideFinger(trigger: HTMLElement): Anchor {
  const { left, right, top, bottom } = visiblePart(trigger);
  return { left, right, top: top - TOUCH_GAP, bottom: bottom + TOUCH_GAP };
}

/**
 * Follows the finger of a `touchstart` on a trigger until it lifts, and calls
 * `show`, which returns whether the menu opened, once it has rested there: not
 * every browser reports a long press as `contextmenu` (Safari on iOS does
 * not). Moving, scrolling, a second finger, and the browser canceling the
 * touch give the press up; fields and selected text keep the browser's own.
 * Meanwhile the trigger has `data-held`, for which its styles must turn text
 * selection off; tokens.css does so for the menu iOS has for links. Once open,
 * the rest of the touch neither scrolls, selects, clicks, nor opens the
 * browser's menu on the trigger.
 * Returns what lets go of the page, or null if there is no press: it gives up
 * a press that has not opened the menu, and leaves of one that has only the
 * listeners on the touched elements, which keep its end from clicking.
 */
function followPress(
  event: TouchEvent<HTMLElement>,
  show: () => boolean,
): (() => void) | null {
  const trigger = event.currentTarget;
  // A touch stays with the element it began on, even one a new render of the
  // message took off the page, so only that element is sure to see it end.
  const target = event.target as HTMLElement;
  const finger = event.touches[0];
  if (
    event.touches.length !== 1 ||
    finger === undefined ||
    event.defaultPrevented ||
    fieldAt(target) !== null ||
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
    opened = trigger.isConnected && show();
    giveUp();
  };
  const timer = window.setTimeout(press, LONG_PRESS_MS);
  trigger.setAttribute("data-held", "");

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

/**
 * The trigger whose press just closed its menu. The click that ends the same
 * press would open it again. A later press is another one.
 */
let pressedShut: HTMLElement | null = null;

function noteShut(trigger: HTMLElement): void {
  pressedShut = trigger;
  // On the window, which this press has already passed.
  window.addEventListener(
    "pointerdown",
    () => {
      pressedShut = null;
    },
    { capture: true, once: true },
  );
}

/** How far a strip over a lifted message reaches past its end, in px. */
const STRIP_REACH = 28;

/** Everything in a menu that the focus goes to. */
const ITEMS = '[role="menuitem"], [role="menuitemcheckbox"]';

/** The items of a strip, which stand beside each other. */
const STRIP = '[data-slot="menu-strip"]';

const MODIFIERS = ["Shift", "Control", "Alt", "Meta"];

function Popup({
  session,
  onClose,
  onCopy,
}: {
  readonly session: Session;
  readonly onClose: () => void;
  readonly onCopy: (what: string | (() => Promise<boolean>)) => void;
}) {
  const id = useId();
  const ref = useRef<HTMLDivElement>(null);
  /** The strip, where it stands apart from the menu. */
  const over = useRef<HTMLDivElement>(null);
  const lifted = useRef<Lift | null>(null);
  /** Until when the page moves by itself, by `performance.now()`. */
  const settling = useRef(0);
  const { trigger, layer, heading, strip } = session;
  const touch = session.by === "touch";
  const apart = strip !== undefined && session.lift !== undefined;

  const dismiss = useCallback(() => {
    if (
      ref.current?.contains(document.activeElement) === true ||
      over.current?.contains(document.activeElement) === true
    ) {
      trigger.focus({ preventScroll: true });
    }
    onClose();
  }, [trigger, onClose]);

  /**
   * Focuses the menu or an item. A field the menu is for does not hear that
   * it lost the focus: it gets it back, and some save or close without it.
   */
  const enter = useCallback(
    (target: HTMLElement) => {
      const quiet = (event: FocusEvent) => {
        if (event.target === trigger && fieldAt(trigger) !== null) {
          event.stopImmediatePropagation();
        }
      };
      window.addEventListener("focusout", quiet, true);
      target.focus({ preventScroll: true });
      window.removeEventListener("focusout", quiet, true);
    },
    [trigger],
  );

  useLayoutEffect(() => {
    const popup = ref.current;
    if (popup === null) {
      return;
    }
    // In the top layer nothing around it clips or moves it.
    if ("showPopover" in popup && !popup.matches(":popover-open")) {
      popup.popover = "manual";
      popup.showPopover();
    }
    const { anchor, lift } = session;
    const from = trigger.getBoundingClientRect();
    const raised =
      lift === undefined
        ? null
        : liftOff(
            trigger,
            popup,
            lift,
            TOUCH_GAP,
            over.current === null
              ? null
              : { element: over.current, reach: STRIP_REACH },
          );
    lifted.current = raised;
    const fit = () => {
      if (raised !== null) {
        raised.fit();
        return;
      }
      // Where the anchor is now, if what it belongs to has moved.
      const to = trigger.isConnected ? trigger.getBoundingClientRect() : from;
      const across = to.left - from.left;
      const along = to.top - from.top;
      place(popup, {
        left: anchor.left + across,
        right: anchor.right + across,
        top: anchor.top + along,
        bottom: anchor.bottom + along,
      });
    };
    if (raised === null) {
      fit();
    }

    let frame = 0;
    const follow = () => {
      fit();
      if (performance.now() < settling.current) {
        frame = requestAnimationFrame(follow);
      }
    };
    const { innerWidth: width } = window;
    const settle = () => {
      settling.current = performance.now() + SETTLE_MS;
      cancelAnimationFrame(frame);
      follow();
    };
    const resized = () => {
      // An on-screen keyboard only changes the height: the menu stays.
      if (
        window.innerWidth !== width ||
        !("matchMedia" in window) ||
        !window.matchMedia("(pointer: coarse)").matches
      ) {
        dismiss();
      } else {
        settle();
      }
    };
    const listening = new AbortController();
    const { signal } = listening;
    window.addEventListener("resize", resized, { signal });
    // iOS lays its keyboard over the page, which keeps its size.
    window.visualViewport?.addEventListener("resize", settle, { signal });
    window.visualViewport?.addEventListener("scroll", fit, { signal });
    raised?.stage.addEventListener("click", dismiss, { signal });
    raised?.stage.addEventListener("touchmove", dismiss, {
      passive: true,
      signal,
    });
    raised?.stage.addEventListener("wheel", dismiss, {
      passive: true,
      signal,
    });

    if (session.by === "keyboard") {
      enter(popup.querySelector<HTMLElement>(ITEMS) ?? popup);
    } else {
      // Taking the focus from a field would hide what is selected in it, and
      // put the on-screen keyboard away.
      const focused = document.activeElement;
      if (
        focused === null ||
        fieldAt(focused) === null ||
        (session.by === "pointer" && focused !== trigger)
      ) {
        enter(popup);
      }
    }
    return () => {
      listening.abort();
      cancelAnimationFrame(frame);
      lifted.current = null;
      raised?.drop();
    };
  }, [session, trigger, enter, dismiss]);

  useEffect(() => {
    const holds = (target: EventTarget | null) =>
      target instanceof Node &&
      (ref.current?.contains(target) === true ||
        over.current?.contains(target) === true);
    const outside = (event: Event) => {
      if (holds(event.target)) {
        return;
      }
      if (
        event.type === "scroll" &&
        // Nobody can scroll the page under a lifted message.
        (lifted.current !== null || performance.now() < settling.current)
      ) {
        return;
      }
      if (
        event.target instanceof Node &&
        lifted.current?.stage.contains(event.target) === true
      ) {
        // Closes as the finger lifts, so that nothing under it is clicked.
        return;
      }
      if (event.type === "pointerdown") {
        // The press is for the menu alone: the dialog around it stays open.
        if (layer !== document.body) event.stopPropagation();
        if (event.target instanceof Node && trigger.contains(event.target)) {
          noteShut(trigger);
        }
      }
      dismiss();
    };
    // On the window, as a dialog listens in the document's capture phase and
    // the focus may still be in a field.
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      const popup = ref.current;
      if (popup === null || composes(event)) {
        return;
      }
      if (!popup.isConnected) {
        // Gone with the dialog it was in.
        onClose();
        return;
      }
      const active = document.activeElement;
      const inside = holds(active);
      const row = Array.from(
        (over.current ?? popup).querySelectorAll<HTMLElement>(
          `:is(${STRIP}) :is(${ITEMS})`,
        ),
      );
      const beside = row.findIndex((item) => item === active);
      // The strip is one stop on the way up and down.
      const items = [
        ...row.slice(Math.max(beside, 0), Math.max(beside, 0) + 1),
        ...Array.from(popup.querySelectorAll<HTMLElement>(ITEMS)).filter(
          (item) => !row.includes(item),
        ),
      ];
      const index = items.findIndex((item) => item === active);
      const last = items.length - 1;
      const moves: Record<string, number> = {
        ArrowDown: index === last ? 0 : index + 1,
        ArrowUp: index <= 0 ? last : index - 1,
        Home: 0,
        End: last,
      };
      const across: Record<string, number> = {
        ArrowRight: beside === row.length - 1 ? 0 : beside + 1,
        ArrowLeft: beside <= 0 ? row.length - 1 : beside - 1,
      };
      const sideways =
        across[event.key] !== undefined && (beside !== -1 || index === -1);
      const next = sideways
        ? row[across[event.key] ?? -1]
        : items[moves[event.key] ?? -1];
      if (next !== undefined) {
        enter(next);
      } else if (
        event.key === "Escape" ||
        event.key === "Tab" ||
        // Not to send what is in the field.
        (event.key === "Enter" && !inside)
      ) {
        dismiss();
      } else if (!isMenuKey(event)) {
        // Typing goes on in the field.
        if (!inside && !MODIFIERS.includes(event.key)) {
          onClose();
        }
        return;
      }
      event.preventDefault();
      event.stopPropagation();
    };
    document.addEventListener("pointerdown", outside, true);
    window.addEventListener("keydown", onKeyDown, true);
    // Capture: scrolling panes do not bubble their scroll events.
    window.addEventListener("scroll", outside, true);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("scroll", outside, true);
    };
  }, [layer, trigger, enter, dismiss, onClose]);

  const choose = (action: QuickAction) => {
    dismiss();
    if ("onSelect" in action) {
      action.onSelect();
    } else {
      onCopy(action.copy);
    }
  };

  const quiet = {
    onMouseDown: (event: MouseEvent) => {
      // Keep focus, and with it the selection, in a field.
      event.preventDefault();
    },
    onContextMenu: (event: MouseEvent) => {
      event.preventDefault();
    },
  };
  const row =
    strip === undefined ? null : (
      <div
        role={apart ? undefined : "group"}
        aria-label={apart ? undefined : strip.label}
        data-slot="menu-strip"
        className="
          flex items-center gap-1
          pointer-coarse:gap-0.5
        "
      >
        <CloseContext value={dismiss}>{strip.content}</CloseContext>
      </div>
    );
  // Nothing but the strip: a pill instead of a list.
  const alone = session.actions.length === 0 && heading === undefined;
  const panel = (
    <div
      ref={ref}
      role="menu"
      aria-label={t("menu.quickActions")}
      aria-describedby={heading === undefined ? undefined : `${id}-heading`}
      tabIndex={-1}
      data-slot="quick-actions"
      className={cn(
        `
          fixed z-modal flex w-max max-w-full animate-pop-in flex-col
          overflow-y-auto overscroll-contain text-foreground shadow-md
          focus:outline-none
        `,
        touch
          ? "touch-menu rounded-2xl"
          : cn("bg-surface-raised p-1", alone ? "rounded-full" : "rounded-xl"),
      )}
      {...quiet}
    >
      {apart ? null : row}
      {heading === undefined ? null : (
        <p
          id={`${id}-heading`}
          role="presentation"
          className={cn(
            "text-xs text-muted-foreground",
            touch
              ? "border-b border-foreground/10 px-4 py-2"
              : "px-3 pt-2 pb-1",
          )}
        >
          {heading}
        </p>
      )}
      {session.actions.map((action, index) => {
        const Icon = action.icon;
        const shortcutId = `${id}-${String(index)}`;
        return (
          // The actions of a menu never change; the position is their identity.
          <Fragment key={index}>
            {action.apart === true && index > 0 ? (
              <div
                role="separator"
                className={cn(
                  "shrink-0",
                  touch
                    ? "h-2 bg-background/50"
                    : "mx-3 my-1 border-t border-border",
                )}
              />
            ) : touch && index > 0 ? (
              <div className="shrink-0 border-t border-foreground/10" />
            ) : null}
            <button
              type="button"
              role="menuitem"
              tabIndex={-1}
              aria-describedby={
                action.shortcut === undefined ? undefined : shortcutId
              }
              className={cn(
                `
                  flex w-full shrink-0 cursor-pointer items-center text-left
                  whitespace-nowrap transition-colors duration-150 ease-standard
                  select-none
                  focus-visible:bg-accent focus-visible:outline-2
                  focus-visible:outline-ring
                `,
                touch
                  ? `
                    flex-row-reverse justify-between gap-6 px-4 text-lg
                    active:bg-accent
                  `
                  : `
                    min-h-8 gap-2 rounded-lg px-3 text-sm
                    hover:bg-muted
                    pointer-coarse:min-h-11
                  `,
              )}
              onClick={() => {
                choose(action);
              }}
            >
              <Icon
                aria-hidden="true"
                className={cn(
                  "shrink-0",
                  touch ? "size-5" : "size-4 text-muted-foreground",
                )}
              />
              {action.label}
              {action.shortcut === undefined || touch ? null : (
                <kbd
                  id={shortcutId}
                  aria-hidden="true"
                  className="
                    ml-auto pl-6 font-sans text-xs text-muted-foreground
                    pointer-coarse:hidden
                  "
                >
                  {action.shortcut}
                </kbd>
              )}
              {action.more === true && !touch ? (
                <ChevronRight
                  aria-hidden="true"
                  className="ml-auto size-4 shrink-0 text-muted-foreground"
                />
              ) : null}
            </button>
          </Fragment>
        );
      })}
    </div>
  );
  return createPortal(
    <>
      {apart ? (
        <div
          ref={over}
          role="menu"
          aria-label={strip.label}
          tabIndex={-1}
          data-slot="quick-actions-strip"
          className="
            fixed z-modal w-max animate-pop-in rounded-full bg-surface-raised
            p-1 text-foreground shadow-md
            focus:outline-none
          "
          {...quiet}
        >
          {row}
        </div>
      ) : null}
      {panel}
    </>,
    layer,
  );
}

/**
 * One menu at a time, and a short status after it. Render `menu` once;
 * `show` opens it, and `notify` says a text for a moment, as it also does
 * after a copy.
 */
export function useMenu(): {
  readonly show: (session: Session) => void;
  readonly close: () => void;
  readonly notify: (text: PlainKey) => void;
  readonly menu: ReactNode;
} {
  const [session, setSession] = useState<Session | null>(null);
  const [notice, setNotice] = useState<PlainKey | null>(null);
  /** What to tell once the open menu is closed. */
  const closing = useRef<(() => void) | undefined>(undefined);

  useEffect(() => {
    if (notice === null) {
      return;
    }
    const timer = setTimeout(() => {
      setNotice(null);
    }, 2000);
    return () => {
      clearTimeout(timer);
    };
  }, [notice]);

  const close = useCallback(() => {
    setSession(null);
    const closed = closing.current;
    closing.current = undefined;
    closed?.();
  }, []);

  const show = useCallback(
    (next: Session) => {
      close();
      closing.current = next.onClose;
      setSession(next);
    },
    [close],
  );

  const copy = useCallback((what: string | (() => Promise<boolean>)) => {
    void (typeof what === "string" ? copyText(what) : what()).then((copied) => {
      setNotice(copied ? "menu.copied" : "menu.copyFailed");
    });
  }, []);

  const menu = (
    <>
      {session === null ? null : (
        <Popup session={session} onClose={close} onCopy={copy} />
      )}
      {createPortal(
        <div
          role="status"
          // Named again, as open dialogs hide all else from screen readers.
          aria-live="polite"
          className="
            pointer-events-none fixed inset-x-0 toast-offset z-toast flex
            justify-center
          "
        >
          {notice === null ? null : (
            <p
              className="
                animate-rise-in rounded-full bg-primary px-4 py-2 text-sm
                font-medium text-primary-foreground shadow-md
              "
            >
              {t(notice)}
            </p>
          )}
        </div>,
        document.body,
      )}
    </>
  );

  return { show, close, notify: setNotice, menu };
}

/**
 * Follows one long press at a time, for what opens under a resting finger:
 * call the result from `onTouchStart` with what opens it, which returns
 * whether it did (see `followPress`). A tap still clicks.
 */
export function useLongPress(): (
  event: TouchEvent<HTMLElement>,
  show: () => boolean,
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
 * key and Shift+F10 and calls `getActions` only then. A link, a picture, a
 * file, code or a table under the pointer inside the trigger has a menu of its
 * own instead (`ownSections`). Under a finger, or for selected text, the menu
 * starts with it (`targetSections`) and goes on with the actions; a click has
 * none of that. A
 * field inside is left to the menu of the page (`ContextMenu`), and so is all
 * for which there are no actions; a right click with Shift is the browser's.
 * `getActions` hears whether there is any of it, so that what it adds can tell
 * its own copy from that of the text, link or picture above.
 * A secondary press counts the selection from before it began, since macOS
 * selects the word under it ahead of `contextmenu`; `pointerdown` itself
 * never opens the menu. Called from `onTouchStart` too, `open` also opens the
 * menu by the trigger a finger rests on before it lifts, with larger rows and
 * a message lifted off the page (`lift`), but selected text keeps the
 * browser's own handles; a trigger's styles must turn text selection off while
 * it has `data-held`; a text field with the focus then keeps it. Escape, Tab,
 * a press outside or on the menu's button, scrolling and resizing close the
 * menu, but an on-screen keyboard that comes or goes only moves it; focus
 * returns to the trigger
 * before an action runs. Copy actions report "Copied." or "Copy failed." in a
 * status message.
 * Where a long press may go on to something else, as to drag the row, `hold`
 * opens the same menu by the trigger the finger rests on. It returns what closes
 * the menu again, or null if there is nothing in it, and leaves the touch to the
 * caller.
 */
export function useQuickActions(): {
  open: (
    event: MenuEvent,
    getActions: (beside: boolean) => readonly QuickAction[],
    options?: QuickActionsOptions,
  ) => void;
  hold: (
    trigger: HTMLElement,
    getActions: () => readonly QuickAction[],
    lift: QuickActionsOptions["lift"],
  ) => (() => void) | null;
  menu: ReactNode;
} {
  const { show, close, menu } = useMenu();
  const followTouch = useLongPress();

  const open = useCallback(
    (
      event: MenuEvent,
      getActions: (beside: boolean) => readonly QuickAction[],
      { heading, gap = 0, lift, strip, onClose }: QuickActionsOptions = {},
    ) => {
      const trigger = event.currentTarget;
      const { nativeEvent } = event;
      const target = event.target instanceof Element ? event.target : trigger;
      // React also passes on what happens in a dialog opened from the trigger.
      if (!trigger.contains(target)) {
        return;
      }
      /** Opens the menu if there is anything in it. */
      const offer = (
        anchor: Anchor,
        by: Session["by"],
        selected = "",
        focus = trigger,
      ): boolean => {
        const beside = (sections: readonly Section[]) =>
          sections.some((section) => section.length > 0);
        // A link, a picture or the like has a menu of its own. Under a finger
        // it may be all there is of a message, which then has no other.
        const own =
          event.type === "click" || by === "touch" || selected !== ""
            ? []
            : ownSections(target, trigger);
        const under =
          event.type === "click"
            ? []
            : targetSections(target, trigger, selected);
        const actions = joined(
          beside(own) ? own : [...under, getActions(beside(under))],
        );
        const row = beside(own) ? undefined : strip;
        if (actions.length === 0 && row === undefined) {
          return false;
        }
        const layer = dialogAt(trigger) ?? document.body;
        show({
          actions,
          heading,
          onClose,
          trigger: focus,
          layer,
          anchor,
          by,
          lift: by === "touch" ? lift : undefined,
          strip: row,
        });
        // For a tap on a menu button or a long press, not a right click.
        if (by === "touch" || event.type === "click") {
          haptic("selection");
        }
        return true;
      };
      if ("touches" in event) {
        notePress({ pointerType: "touch", button: 0, ctrlKey: false });
        followTouch(event, () => {
          return offer(besideFinger(trigger), "touch");
        });
        return;
      }
      if (nativeEvent instanceof PointerEvent && event.type === "pointerdown") {
        notePress(nativeEvent);
        return;
      }
      if (event.defaultPrevented) {
        return;
      }
      let opened = false;
      if (event.type === "click") {
        if (pressedShut === trigger) {
          pressedShut = null;
          return;
        }
        const { left, right, top, bottom } = trigger.getBoundingClientRect();
        // A click from Enter or Space has no pointer position (detail 0).
        opened = offer(
          { left, right, top: top - gap, bottom: bottom + gap },
          event.detail === 0 ? "keyboard" : "pointer",
        );
      } else if (fieldAt(target) !== null) {
        return;
      } else if ("key" in event) {
        opened =
          isMenuKey(event) &&
          offer(
            target.getBoundingClientRect(),
            "keyboard",
            selectedAt(target, nativeEvent),
            target instanceof HTMLElement ? target : trigger,
          );
      } else if (event.type === "contextmenu" && !leftToBrowser(event)) {
        const { clientX: x, clientY: y } = event;
        const touch = byTouch(nativeEvent);
        opened =
          !(touch && selects(trigger)) &&
          offer(
            { left: x, right: x, top: y, bottom: y },
            "pointer",
            touch ? "" : selectedAt(target, nativeEvent),
          );
      }
      if (opened) {
        event.preventDefault();
      }
    },
    [show, followTouch],
  );

  const hold = useCallback(
    (
      trigger: HTMLElement,
      getActions: () => readonly QuickAction[],
      lift: QuickActionsOptions["lift"],
    ) => {
      const actions = getActions();
      if (actions.length === 0) {
        return null;
      }
      show({
        actions,
        trigger,
        layer: dialogAt(trigger) ?? document.body,
        anchor: besideFinger(trigger),
        by: "touch",
        lift,
      });
      haptic("selection");
      return close;
    },
    [show, close],
  );

  return { open, hold, menu };
}
