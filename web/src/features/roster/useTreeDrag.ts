import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
  type RefObject,
  type TouchEvent,
} from "react";

import { t } from "../../i18n";
import { haptic } from "../../ios";
import type { ChatRoot, TreeChange } from "../connection";
import {
  itemKey,
  keyItem,
  landingChanges,
  landingRow,
  type Explorer,
  type Landing,
  type RowKey,
  type Section,
} from "./explorer";

/** How long a finger rests on a row before its menu opens. */
const LONG_PRESS_MS = 400;
/** Movement that starts a pointer drag, or gives a short touch to scrolling. */
const SLOP_PX = 8;
/** How long a dragged item rests on a collapsed folder before it opens. */
const HOVER_OPEN_MS = 600;
/** A drag this close to the list's top or bottom edge scrolls it. */
const EDGE_PX = 48;
/** How far the areas by the line under the pins reach over the rows there. */
const STRIP_REACH_PX = 4;
/** The gap around a folder (`roster-item`), which counts as its edges. */
const GAP_PX = 4;
/** Pixels scrolled each frame while a drag rests at an edge. */
const EDGE_STEP_PX = 8;

const PASTE = /Mac|iPhone|iPad/u.test(navigator.userAgent)
  ? "Command+V"
  : "Ctrl+V";

/** Listens without acting; see where `useTreeDrag` adds it. */
const keepCancelable = () => undefined;

/** Where on a row a dragged item would land. */
export type Mark = "before" | "after" | "into";

/**
 * The row button starts pointer and long-press drags and takes keyboard
 * commands. Its key also marks the line, an empty folder's contents and
 * the gap below a folder.
 */
export interface TreeDragProps {
  readonly onPointerDown?: (event: PointerEvent<HTMLElement>) => void;
  readonly onTouchStart?: (event: TouchEvent<HTMLElement>) => void;
  readonly onKeyDown: (event: KeyboardEvent<HTMLElement>) => void;
  readonly "data-drop-key": RowKey;
}

/** The side an area beside the rows stands for when hit-testing a drag. */
export interface PinDropProps {
  readonly "data-pin-target": "true" | "false";
}

/** The row a drag rests on and where on it the drop lands. */
interface Over {
  readonly key: RowKey;
  readonly item: ChatRoot;
  readonly mark: Mark;
}

/** What a drag rests on: a row, or an area that pins (true) or unpins. */
type Spot = Over | boolean;

export interface TreeDrag {
  /** The valid row a drag rests on. */
  readonly over: Over | null;
  /** Whether a row is being dragged, not just cut. */
  readonly dragging: boolean;
  /** Whether the drag can use the pin targets. */
  readonly draggingChat: boolean;
  /**
   * Whether dropping the dragged chat now pins (true) or unpins (false) it,
   * by an area `bindPin` marks; null when it rests on none that would.
   */
  readonly pinTarget: boolean | null;
  /**
   * Props of an area, without rows in it, that only pins or unpins the chat
   * dropped on it: the chat keeps its folder and its place in the order.
   */
  readonly bindPin: (pinned: boolean) => PinDropProps;
  /** The row being dragged, or cut for pasting. */
  readonly source: RowKey | null;
  /** The lifted item whose copy follows the pointer or finger. */
  readonly lifted: ChatRoot | null;
  /**
   * Takes the lifted item's copy, on the page only while there is one, and
   * keeps `--finger-x` and `--finger-y` on it for the `drag-card` styles, so
   * a move renders nothing.
   */
  readonly cardRef: (card: HTMLElement | null) => void;
  /** Props of an item's row, which drags it and takes drops. */
  readonly bind: (item: ChatRoot) => TreeDragProps;
  /**
   * What happened last, for a polite live region, in the language of this
   * render.
   */
  readonly announcement: string;
}

/**
 * The rows in display order and the held item's neighbors among the places
 * of its section.
 */
interface Targets {
  readonly list: HTMLElement;
  readonly lines: NodeListOf<HTMLElement>;
  /** The areas right above and below the line that ends the pinned chats. */
  readonly strips: NodeListOf<HTMLElement>;
  readonly above: ChatRoot | undefined;
  readonly below: ChatRoot | undefined;
}

function targetsIn(
  list: HTMLElement,
  explorer: Explorer,
  held: ChatRoot,
): Targets | null {
  const section = explorer.sectionOf(held);
  if (section === null) return null;
  const items = explorer.places(section);
  const at = placeOf(items, held);
  return {
    list,
    lines: list.querySelectorAll<HTMLElement>(
      '[data-drop-line]:not([data-drop-line=""]), [data-drop-into], [data-drop-after], [data-pin-target]',
    ),
    strips: list.querySelectorAll<HTMLElement>("[data-pin-strip]"),
    above: items[at - 1],
    below: items[at + 1],
  };
}

/** Unless filing, the center of an adjacent row means crossing it. */
function markAt({ above, below }: Targets, at: number, item: ChatRoot): Mark {
  if (at < 1 / 3) return "before";
  if (at >= 2 / 3) return "after";
  if (item.kind === "folder") return "into";
  if (above?.kind === item.kind && above.id === item.id) return "before";
  if (below?.kind === item.kind && below.id === item.id) return "after";
  return at < 0.5 ? "before" : "after";
}

/**
 * Paste into a folder, or out of it on the folder it is in already;
 * otherwise paste below the row.
 */
function pasteMark(explorer: Explorer, held: ChatRoot, item: ChatRoot): Mark {
  return item.kind === "folder" && explorer.sectionOf(held) !== item.id
    ? "into"
    : "after";
}

/** The place `mark` on the row of `item` stands for; null when not shown. */
function landingOn(
  explorer: Explorer,
  item: ChatRoot,
  mark: Mark,
): Landing | null {
  if (mark === "into") {
    return { section: item.id, beside: null, after: false };
  }
  const section = explorer.sectionOf(item);
  return section === null
    ? null
    : { section, beside: item, after: mark === "after" };
}

/** What landing `held` at `mark` on the row of `item` changes, if anything. */
function changesOn(
  explorer: Explorer,
  held: ChatRoot,
  item: ChatRoot,
  mark: Mark,
): readonly TreeChange[] {
  const landing = landingOn(explorer, item, mark);
  return landing === null ? [] : landingChanges(explorer, held, landing);
}

/** What only pinning or unpinning `held` changes, if anything. */
function pinChanges(
  explorer: Explorer,
  held: ChatRoot,
  pinned: boolean,
): readonly TreeChange[] {
  const chat = held.kind === "chat" ? explorer.chats.get(held.id) : undefined;
  return chat === undefined || chat.pinned === pinned
    ? []
    : [{ op: "pin", id: chat.id, pinned }];
}

function contains(rect: DOMRect, x: number, y: number): boolean {
  return x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom;
}

/** The first line shown from the index `at` on, going up or down. */
function lineBeside(
  lines: NodeListOf<HTMLElement>,
  at: number,
  step: 1 | -1,
): { readonly line: HTMLElement; readonly rect: DOMRect } | null {
  for (let i = at; i >= 0 && i < lines.length; i += step) {
    const line = lines.item(i);
    const rect = line.getBoundingClientRect();
    if (rect.height > 0) return { line, rect };
  }
  return null;
}

/**
 * Each line spans the scroller, even beside a deeply indented row. Read
 * live bounds as we search so a scroll or resize needs no new index.
 * The first-pin heading alone lives outside the scroller.
 */
function spotAt(
  targets: Targets,
  firstPin: HTMLElement | null,
  explorer: Explorer,
  held: ChatRoot,
  x: number,
  y: number,
  previous: Spot | null,
): Spot | null {
  let under: HTMLElement | undefined;
  let at = 0;
  if (firstPin !== null && contains(firstPin.getBoundingClientRect(), x, y)) {
    under = firstPin;
  } else {
    if (!contains(targets.list.getBoundingClientRect(), x, y)) return null;
    const { lines, strips } = targets;
    // The strips are thin, so for a chat they would change they win over the
    // edges of the rows beside them.
    for (const strip of strips) {
      const pinned = strip.dataset["pinTarget"] === "true";
      const rect = strip.getBoundingClientRect();
      if (
        y >= rect.top - (pinned ? STRIP_REACH_PX : 0) &&
        y < rect.bottom + (pinned ? 0 : STRIP_REACH_PX) &&
        pinChanges(explorer, held, pinned).length > 0
      ) {
        return pinned;
      }
    }
    let low = 0;
    let high = lines.length;
    // Find the first covering line: the last folder's gap can overlap the
    // free space below it. A nested gap sharing its parent's edge is hidden.
    search: while (low < high) {
      const mid = Math.floor((low + high) / 2);
      for (let i = mid; i < high; i++) {
        const line = lines.item(i);
        const rect = line.getBoundingClientRect();
        if (rect.height === 0) continue;
        if (y >= rect.bottom) {
          low = i + 1;
          continue search;
        }
        if (y >= rect.top) {
          under = line;
          at = (y - rect.top) / rect.height;
        }
        break;
      }
      high = mid;
    }
    if (under === undefined) {
      // Between two lines, take the edge of the closer one.
      const above = lineBeside(lines, low - 1, -1);
      const below = lineBeside(lines, low, 1);
      const up = above === null ? Infinity : y - above.rect.bottom;
      const down = below === null ? Infinity : below.rect.top - y;
      const near = down < up ? below : above;
      if (near === null || Math.min(up, down) > GAP_PX) return null;
      under = near.line;
      at = near === above ? 1 : 0;
    }
  }
  const side = under.dataset["pinTarget"];
  if (side !== undefined) {
    const pinned = side === "true";
    return previous === pinned || pinChanges(explorer, held, pinned).length > 0
      ? pinned
      : null;
  }
  const into = under.dataset["dropInto"];
  const gap = under.dataset["dropAfter"];
  const key = into ?? gap ?? under.dataset["dropLine"];
  if (key === undefined) return null;
  const sameRow =
    typeof previous === "object" && previous?.key === key ? previous : null;
  const item = sameRow?.item ?? keyItem(key);
  if (item === null) return null;
  const mark =
    into !== undefined
      ? "into"
      : gap !== undefined
        ? "after"
        : markAt(targets, at, item);
  if (sameRow?.mark === mark) return sameRow;
  if (changesOn(explorer, held, item, mark).length === 0) return null;
  if (mark === "into") return { key, item, mark };
  const row = landingRow(explorer, item, mark === "after");
  const lands: Over = {
    key: itemKey(row.item),
    item: row.item,
    mark: row.after ? "after" : "before",
  };
  return typeof previous === "object" &&
    previous?.key === lands.key &&
    previous.mark === lands.mark
    ? previous
    : lands;
}

/** What `item` is called in an announcement. */
function called(explorer: Explorer, item: ChatRoot): string {
  return explorer.titleOf(item) ?? t("roster.move.thisItem");
}

interface Pending {
  /** The press or drag in progress, including before the row lifts. */
  press: { readonly held: ChatRoot; readonly stop: () => void } | null;
  /** A release may click even after preventDefault on pointerup. */
  suppressClick: boolean;
  /** The copy of the lifted row, while on the page. */
  card: HTMLElement | null;
  /** Positions the copy while a row is lifted. */
  follow: (() => void) | null;
  /** The folder a drag rests on, and its pending open. */
  hover: { readonly key: RowKey; readonly timer: number } | null;
}

function clearHover(box: Pending) {
  if (box.hover !== null) window.clearTimeout(box.hover.timer);
  box.hover = null;
}

/** The nearest ancestor that scrolls vertically, if any. */
function scrollParent(node: HTMLElement): HTMLElement | null {
  for (let at = node.parentElement; at !== null; at = at.parentElement) {
    const { overflowY } = getComputedStyle(at);
    if (
      (overflowY === "auto" || overflowY === "scroll") &&
      at.scrollHeight > at.clientHeight
    ) {
      return at;
    }
  }
  return null;
}

/** The row button of `key`, as `bind` marks it. */
function rowOf(key: RowKey): HTMLElement | null {
  return document.querySelector<HTMLElement>(`[data-drop-key="${key}"]`);
}

/** Where `item` stands in its section, or -1. */
function placeOf(items: readonly ChatRoot[], item: ChatRoot): number {
  return items.findIndex(
    (each) => each.kind === item.kind && each.id === item.id,
  );
}

/**
 * Moves chats, folders and rooms by dragging: a mouse or pen after a
 * small movement, a finger after a long press (a quick swipe still scrolls).
 * The long press opens the row's menu (`hold`), which closes again as the finger
 * moves on with the row; a row without one is picked up at once.
 * A drop lands above or below the row it rests on, in that row's section,
 * or in a folder on its middle third. On an area marked by
 * `bindPin` a chat is only pinned or unpinned. An item resting on a
 * collapsed folder opens it after a moment. The keyboard cuts the focused
 * row with Ctrl/Cmd+X and pastes it on another with Ctrl/Cmd+V (see
 * `pasteMark`), and moves it up or down within its section with Alt+ArrowUp
 * and Alt+ArrowDown. Escape cancels. Every move is checked against the
 * latest explorer, and `apply` gets its changes to make one after another;
 * the row shows in its new place as soon as the explorer does.
 */
export function useTreeDrag({
  list,
  firstPin,
  explorer,
  canChange,
  closed,
  expand,
  apply,
  hold,
}: {
  /** What holds every row, there from the first render on. */
  readonly list: RefObject<HTMLElement | null>;
  /** The heading over the controls while dragging the first pin. */
  readonly firstPin: RefObject<HTMLElement | null>;
  readonly explorer: Explorer;
  readonly canChange: boolean;
  /** The folders whose contents are absent from the list. */
  readonly closed: ReadonlySet<number>;
  readonly expand: (folderId: number) => void;
  readonly apply: (changes: readonly TreeChange[]) => void;
  /** Opens the menu of `item` by its row; returns what closes it, if any. */
  readonly hold: (item: ChatRoot, row: HTMLElement) => (() => void) | null;
}): TreeDrag {
  const [moving, setMoving] = useState<{
    readonly held: ChatRoot;
    readonly by: "drag" | "keys";
  } | null>(null);
  const [spot, setSpot] = useState<Spot | null>(null);
  /** What happened last, worded as it is rendered. */
  const [announced, setAnnounced] = useState<{
    readonly say: () => string;
  } | null>(null);
  const announce = useCallback((say: () => string) => {
    setAnnounced({ say });
  }, []);
  const current = { explorer, canChange, closed, expand, apply, hold };
  const latest = useRef(current);
  const pending = useRef<Pending>({
    press: null,
    suppressClick: false,
    card: null,
    follow: null,
    hover: null,
  });
  useLayoutEffect(() => {
    latest.current = current;
    const press = pending.current.press;
    if (
      press !== null &&
      (!canChange || explorer.sectionOf(press.held) === null)
    ) {
      press.stop();
    }
  });
  const cardRef = useCallback((card: HTMLElement | null) => {
    const box = pending.current;
    box.card = card;
    if (card !== null) box.follow?.();
  }, []);
  /**
   * A row moved by keys, to focus again once the list shows it moved:
   * moving a focused row in the page drops its focus.
   */
  const refocus = useRef<{
    readonly item: ChatRoot;
    readonly section: Section;
    readonly at: number;
  } | null>(null);
  useLayoutEffect(() => {
    const wanted = refocus.current;
    if (
      wanted === null ||
      placeOf(explorer.places(wanted.section), wanted.item) === wanted.at
    ) {
      return;
    }
    refocus.current = null;
    const focused = document.activeElement;
    if (focused === null || focused === document.body) {
      rowOf(itemKey(wanted.item))?.focus();
    }
  }, [explorer]);

  // iOS decides as a finger lands whether the page may cancel the rest of
  // its touch, from the listeners there by then. Those a press adds come too
  // late (WebKit bug 184250): the list would scroll the picked up row away,
  // and lifting the finger would open it.
  useEffect(() => {
    const node = list.current;
    if (!canChange || node === null) return;
    // A mouse can return to its starting row or release after Escape. Ignore
    // that click, never a new press or a keyboard/assistive activation.
    const box = pending.current;
    const onDown = () => {
      box.suppressClick = false;
    };
    const onClick = (event: MouseEvent) => {
      if (!box.suppressClick || event.detail === 0) return;
      box.suppressClick = false;
      event.preventDefault();
      event.stopPropagation();
    };
    node.addEventListener("pointerdown", onDown, true);
    node.addEventListener("click", onClick, true);
    node.addEventListener("touchmove", keepCancelable, { passive: false });
    node.addEventListener("touchend", keepCancelable, { passive: false });
    return () => {
      node.removeEventListener("pointerdown", onDown, true);
      node.removeEventListener("click", onClick, true);
      node.removeEventListener("touchmove", keepCancelable);
      node.removeEventListener("touchend", keepCancelable);
    };
  }, [list, canChange]);

  // An item gone or archived elsewhere stops moving.
  const live =
    moving !== null && explorer.sectionOf(moving.held) !== null ? moving : null;

  /** Opens a collapsed folder after an item rests on a valid drop into it. */
  const hoverOn = (item: ChatRoot | null) => {
    const box = pending.current;
    const key = item === null ? null : itemKey(item);
    if (box.hover?.key === key) return;
    clearHover(box);
    if (item === null || key === null || !latest.current.closed.has(item.id))
      return;
    box.hover = {
      key,
      timer: window.setTimeout(() => {
        latest.current.expand(item.id);
      }, HOVER_OPEN_MS),
    };
  };

  const end = () => {
    clearHover(pending.current);
    setMoving(null);
    setSpot(null);
  };

  /** Lands `held` on the row of `item` if it still may; says so. */
  const land = (held: ChatRoot, item: ChatRoot, mark: Mark): boolean => {
    const now = latest.current;
    const changes = now.canChange
      ? changesOn(now.explorer, held, item, mark)
      : [];
    if (changes.length === 0) {
      announce(() =>
        t("roster.move.refused", { title: called(now.explorer, held) }),
      );
      return false;
    }
    now.apply(changes);
    if (mark === "into") now.expand(item.id);
    announce(() =>
      t(
        mark === "into"
          ? "roster.move.into"
          : mark === "after"
            ? "roster.move.below"
            : "roster.move.above",
        {
          title: called(now.explorer, held),
          place: now.explorer.titleOf(item) ?? "",
        },
      ),
    );
    return true;
  };

  /** Pins or unpins `held` if that still changes anything; says so. */
  const landPin = (held: ChatRoot, pinned: boolean) => {
    const now = latest.current;
    const changes = now.canChange ? pinChanges(now.explorer, held, pinned) : [];
    const key =
      changes.length === 0
        ? "roster.move.refused"
        : pinned
          ? "roster.move.pinned"
          : "roster.move.unpinned";
    if (changes.length > 0) now.apply(changes);
    announce(() => t(key, { title: called(now.explorer, held) }));
  };

  /** Follows one press from the row button to release or cancellation. */
  const start = (
    event: PointerEvent<HTMLElement> | TouchEvent<HTMLElement>,
    held: ChatRoot,
  ) => {
    const touch = "touches" in event;
    if (
      !touch &&
      ((event.pointerType !== "mouse" && event.pointerType !== "pen") ||
        !event.isPrimary ||
        event.button !== 0 ||
        event.ctrlKey ||
        event.defaultPrevented)
    ) {
      return;
    }
    const box = pending.current;
    box.press?.stop();
    const origin = touch ? event.touches[0] : event;
    if (origin === undefined || (touch && event.touches.length !== 1)) return;
    const row = event.currentTarget;
    const { clientX: startX, clientY: startY } = origin;
    let x = startX;
    let y = startY;
    let active = false;
    let carried = false;
    /** Closes the menu the press opened, until it turns into a drag. */
    let shut: (() => void) | null = null;
    let timer: number | undefined;
    let frame = 0;
    let scroller: HTMLElement | null = null;
    const listeners = new AbortController();
    const { signal } = listeners;

    const stop = () => {
      listeners.abort();
      window.clearTimeout(timer);
      cancelAnimationFrame(frame);
      row.removeAttribute("data-held");
      box.press = null;
      box.follow = null;
      if (active) end();
    };

    let at: Spot | null = null;
    let checked = latest.current;
    let targets: Targets | null = null;
    const hitTest = () => {
      const node = list.current;
      if (node === null) return null;
      const now = latest.current;
      if (
        targets?.list !== node ||
        checked.explorer !== now.explorer ||
        checked.closed !== now.closed
      ) {
        targets = targetsIn(node, now.explorer, held);
      }
      if (targets === null) return null;
      const next = spotAt(
        targets,
        firstPin.current,
        now.explorer,
        held,
        x,
        y,
        checked.explorer === now.explorer ? at : null,
      );
      checked = now;
      if (at !== next) {
        at = next;
        hoverOn(typeof at === "object" && at?.mark === "into" ? at.item : null);
        setSpot(at);
      }
      return next;
    };
    const follow = () => {
      // The render mounting the card also adds the first-pin target.
      if (box.card === null) return;
      box.card.style.setProperty("--finger-x", `${String(x)}px`);
      box.card.style.setProperty("--finger-y", `${String(y)}px`);
      if (carried) hitTest();
    };
    const lift = () => {
      active = true;
      scroller = scrollParent(row);
      box.follow = follow;
      box.suppressClick = true;
      setMoving({ held, by: "drag" });
      setSpot(null);
    };
    const pickUp = () => {
      lift();
      if ("vibrate" in navigator) navigator.vibrate(10);
      haptic("lift");
    };
    const edgeScroll = () => {
      frame = 0;
      if (scroller === null) return;
      const rect = scroller.getBoundingClientRect();
      if (!contains(rect, x, y)) return;
      const step =
        y < rect.top + EDGE_PX
          ? -EDGE_STEP_PX
          : y > rect.bottom - EDGE_PX
            ? EDGE_STEP_PX
            : 0;
      if (step === 0) return;
      const top = scroller.scrollTop;
      scroller.scrollTop += step;
      if (scroller.scrollTop === top) return;
      hitTest();
      frame = requestAnimationFrame(edgeScroll);
    };
    const move = (moved: Event, clientX: number, clientY: number) => {
      x = clientX;
      y = clientY;
      if (!carried) {
        const away = Math.hypot(x - startX, y - startY) >= SLOP_PX;
        if (shut !== null && away) {
          shut();
          shut = null;
          pickUp();
        }
        if (!active && shut === null) {
          if (!away) return;
          if (touch) {
            // A swipe before the long press scrolls instead.
            stop();
            return;
          }
          lift();
        }
        // A finger resting near an edge neither scrolls the list nor lands.
        carried = away;
      }
      moved.preventDefault();
      follow();
      if (carried && scroller !== null && frame === 0) {
        frame = requestAnimationFrame(edgeScroll);
      }
    };
    const drop = (ended: Event) => {
      if ((active || shut !== null) && ended.cancelable) ended.preventDefault();
      if (carried) {
        // Recheck the release point after scroll, expansion or a tree change.
        const target = hitTest();
        if (typeof target === "boolean") landPin(held, target);
        else if (target !== null) land(held, target.item, target.mark);
      }
      stop();
    };

    row.setAttribute("data-held", "");
    box.press = { held, stop };
    window.addEventListener("blur", stop, { signal });
    if (touch) {
      timer = window.setTimeout(() => {
        shut = latest.current.hold(held, row);
        if (shut === null) pickUp();
        else box.suppressClick = true;
      }, LONG_PRESS_MS);
      // A touch stays with its original element even if a render removes it.
      const target = event.target as HTMLElement;
      target.addEventListener(
        "touchmove",
        (moved) => {
          const finger = moved.touches[0];
          if (
            finger === undefined ||
            moved.touches.length !== 1 ||
            !moved.cancelable
          ) {
            stop();
            return;
          }
          move(moved, finger.clientX, finger.clientY);
        },
        { passive: false, signal },
      );
      target.addEventListener("touchend", drop, { passive: false, signal });
      target.addEventListener("touchcancel", stop, { signal });
      // A long press would open the row's actions as well.
      window.addEventListener(
        "contextmenu",
        (menu) => {
          menu.preventDefault();
          menu.stopPropagation();
        },
        { capture: true, signal },
      );
    } else {
      // Follow the pointer across rows, even if the source is replaced.
      const { pointerId } = event;
      document.addEventListener(
        "pointermove",
        (moved) => {
          if (moved.pointerId !== pointerId) return;
          if ((moved.buttons & 1) === 0) stop();
          else move(moved, moved.clientX, moved.clientY);
        },
        { signal },
      );
      document.addEventListener(
        "pointerup",
        (ended) => {
          if (ended.pointerId !== pointerId) return;
          x = ended.clientX;
          y = ended.clientY;
          drop(ended);
        },
        { signal },
      );
      document.addEventListener(
        "pointercancel",
        (canceled) => {
          if (canceled.pointerId === pointerId) stop();
        },
        { signal },
      );
    }
  };

  // Use Escape before the open chat's listener on the window, which would
  // stop a reply. A press may still be waiting for movement or a long press.
  const cancelable = live !== null;
  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      const box = pending.current;
      if (!cancelable && box.press === null) return;
      event.preventDefault();
      box.press?.stop();
      setMoving(null);
      setSpot(null);
      announce(() => t("roster.move.canceled"));
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
    };
  }, [cancelable, announce]);

  useEffect(() => {
    const box = pending.current;
    return () => {
      box.press?.stop();
    };
  }, []);

  /**
   * Moves the row of `item` one place up or down in its section, with the
   * forks under it.
   */
  const step = (item: ChatRoot, down: boolean) => {
    const section = explorer.sectionOf(item);
    if (!canChange || section === null) return;
    const items = explorer.places(section);
    const at = placeOf(items, item);
    if (at < 0) {
      announce(() =>
        t("roster.move.refused", { title: called(explorer, item) }),
      );
      return;
    }
    const next = items[at + (down ? 1 : -1)];
    if (next === undefined) {
      announce(() =>
        t(down ? "roster.move.last" : "roster.move.first", {
          title: called(explorer, item),
        }),
      );
    } else if (land(item, next, down ? "after" : "before")) {
      refocus.current = { item, section, at };
    }
  };

  const bind = (item: ChatRoot): TreeDragProps => {
    const press = (
      event: PointerEvent<HTMLElement> | TouchEvent<HTMLElement>,
    ) => {
      start(event, item);
    };
    return {
      ...(canChange ? { onPointerDown: press, onTouchStart: press } : {}),
      onKeyDown: (event: KeyboardEvent<HTMLElement>) => {
        const command = event.ctrlKey || event.metaKey;
        if (event.shiftKey || event.altKey === command) return;
        if (event.altKey) {
          if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
          // Not the tree's own focus move.
          event.preventDefault();
          event.stopPropagation();
          step(item, event.key === "ArrowDown");
          return;
        }
        const letter = event.key.toLowerCase();
        if (letter === "x" && canChange) {
          event.preventDefault();
          setMoving({ held: item, by: "keys" });
          setSpot(null);
          announce(() => {
            const title = explorer.titleOf(item);
            return title === null
              ? t("roster.move.cutThis", { keys: PASTE })
              : t("roster.move.cut", { title, keys: PASTE });
          });
        } else if (letter === "v" && live?.by === "keys") {
          event.preventDefault();
          if (land(live.held, item, pasteMark(explorer, live.held, item))) {
            end();
          }
        }
      },
      "data-drop-key": itemKey(item),
    };
  };

  /** Whether dropping the dragged item on that side still changes its pin. */
  const takesPin = (pinned: boolean) =>
    canChange &&
    live !== null &&
    pinChanges(explorer, live.held, pinned).length > 0;

  const bindPin = (pinned: boolean): PinDropProps => ({
    "data-pin-target": pinned ? "true" : "false",
  });

  const dragging = canChange && live?.by === "drag";
  return {
    over: live === null || typeof spot === "boolean" ? null : spot,
    dragging,
    draggingChat: dragging && live.held.kind === "chat",
    pinTarget: typeof spot === "boolean" && takesPin(spot) ? spot : null,
    source: live === null ? null : itemKey(live.held),
    lifted: dragging ? live.held : null,
    cardRef,
    bind,
    bindPin,
    announcement: announced?.say() ?? "",
  };
}
