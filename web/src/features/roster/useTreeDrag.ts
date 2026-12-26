import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type DragEvent,
  type KeyboardEvent,
  type RefObject,
  type TouchEvent,
} from "react";

import { haptic } from "../../ios";
import type { ChatRoot, TreeChange } from "../connection";
import {
  itemKey,
  keyItem,
  landingChanges,
  type Explorer,
  type Landing,
  type RowKey,
  type Section,
} from "./explorer";

/** How long a finger rests on a row before it picks the row up. */
const LONG_PRESS_MS = 400;
/** How far a finger may wander before the press counts as a scroll. */
const SLOP_PX = 8;
/** How long a dragged chat rests on a collapsed folder before it opens. */
const HOVER_OPEN_MS = 600;
/** A touch drag this close to the list's top or bottom edge scrolls it. */
const EDGE_PX = 48;
/** Pixels scrolled each frame while a touch drag rests at an edge. */
const EDGE_STEP_PX = 8;
/** How much of a folder row's height, at either end, is beside the folder. */
const BESIDE_FOLDER = 0.25;

const PASTE = /Mac|iPhone|iPad/u.test(navigator.userAgent)
  ? "Command+V"
  : "Ctrl+V";

/** Listens without acting; see where `useTreeDrag` adds it. */
const keepCancelable = () => undefined;

/** Where on a row a dragged item would land. */
export type Mark = "before" | "after" | "into";

/**
 * Props `bind` gives a row button: native drag and drop for mice, a long
 * press for touch, and cut, paste, and reorder keys. The key is there for touch drags to
 * find the row under the finger, anywhere on the line marked `data-drop-line`
 * around it. While a finger is on the row it has `data-held`, for which its
 * styles must turn the browser's own drag off (`native-drag-none`).
 */
export interface TreeDragProps {
  readonly draggable?: boolean;
  readonly onDragStart?: (event: DragEvent<HTMLElement>) => void;
  readonly onDragEnd?: () => void;
  readonly onDragEnter: (event: DragEvent<HTMLElement>) => void;
  readonly onDragOver: (event: DragEvent<HTMLElement>) => void;
  readonly onDragLeave: (event: DragEvent<HTMLElement>) => void;
  readonly onDrop: (event: DragEvent<HTMLElement>) => void;
  readonly onTouchStart?: (event: TouchEvent<HTMLElement>) => void;
  readonly onKeyDown: (event: KeyboardEvent<HTMLElement>) => void;
  readonly "data-drop-key": RowKey;
}

/**
 * Props `bindPin` gives an area beside the rows: drops for mice, and the side
 * it stands for, by which touch drags find it under the finger.
 */
export interface PinDropProps {
  readonly onDragEnter: (event: DragEvent<HTMLElement>) => void;
  readonly onDragOver: (event: DragEvent<HTMLElement>) => void;
  readonly onDragLeave: (event: DragEvent<HTMLElement>) => void;
  readonly onDrop: (event: DragEvent<HTMLElement>) => void;
  readonly "data-pin-target": "true" | "false";
}

/** The row a drag rests on and where on it the drop lands. */
interface Over {
  readonly key: RowKey;
  readonly mark: Mark;
}

/** What a drag rests on: a row, or an area that pins (true) or unpins. */
type Spot = Over | boolean;

export interface TreeDrag {
  /** The valid row a drag rests on. */
  readonly over: Over | null;
  /** Whether a mouse or a finger drags a chat now; a cut one is not dragged. */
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
  /** The item a finger holds up, whose copy `cardRef` follows it. */
  readonly lifted: ChatRoot | null;
  /**
   * Takes the lifted item's copy, on the page only while there is one, and
   * keeps `--finger-x` and `--finger-y` on it for the `drag-card` styles, so
   * a move renders nothing.
   */
  readonly cardRef: (card: HTMLElement | null) => void;
  /** Props of an item's row, which drags it and takes drops. */
  readonly bind: (item: ChatRoot) => TreeDragProps;
  /** What happened last, for a polite live region. */
  readonly announcement: string;
}

/** The title of an item the explorer shows, else null. */
function titleOf(explorer: Explorer, item: ChatRoot): string | null {
  const shown = item.kind === "folder" ? explorer.folders : explorer.chats;
  return shown.get(item.id)?.title ?? null;
}

/** Where `held` would land with the pointer at `y` over the row of `item`. */
function markAt(
  row: Element,
  y: number,
  held: ChatRoot,
  item: ChatRoot,
  open: boolean,
): Mark {
  const rect = row.getBoundingClientRect();
  const at = (y - rect.top) / rect.height;
  if (held.kind === "folder" || item.kind === "chat") {
    return at < 0.5 ? "before" : "after";
  }
  if (at < BESIDE_FOLDER) return "before";
  // Below an open folder's row its own chats begin.
  return at >= 1 - BESIDE_FOLDER && !open ? "after" : "into";
}

/**
 * Where a paste on the row of `item` lands `held`: a chat in a folder, or,
 * on the folder it is in already, out of it, just below; else below the row.
 */
function pasteMark(explorer: Explorer, held: ChatRoot, item: ChatRoot): Mark {
  return held.kind === "chat" &&
    item.kind === "folder" &&
    explorer.sectionOf(held) !== item.id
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

/** Whether the area `node` lies in pins or unpins; null outside of any. */
function pinSideAt(node: EventTarget | null): boolean | null {
  const area =
    node instanceof Element
      ? node.closest<HTMLElement>("[data-pin-target]")
      : null;
  return area === null ? null : area.dataset["pinTarget"] === "true";
}

interface Pending {
  /** Ends the touch session, if one runs. */
  stopTouch: (() => void) | null;
  /** The copy of the lifted row, while on the page. */
  card: HTMLElement | null;
  /** Puts the copy at the finger; there while a finger holds a row up. */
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
function placeOf(explorer: Explorer, section: Section, item: ChatRoot): number {
  return explorer
    .items(section)
    .findIndex((each) => each.kind === item.kind && each.id === item.id);
}

/**
 * Moves chats and folders by dragging their rows: a mouse drags natively, a
 * finger after a long press (a quick swipe still scrolls). A drop lands
 * above or below the row it rests on, and so in that row's section, or, for
 * a chat on the middle of a folder's row, in the folder. On an area marked by
 * `bindPin` a chat is only pinned or unpinned. A chat resting on a
 * collapsed folder opens it after a moment. The keyboard cuts the focused
 * row with Ctrl/Cmd+X and pastes it on another with Ctrl/Cmd+V (see
 * `pasteMark`), and moves it up or down within its section with Alt+ArrowUp
 * and Alt+ArrowDown. Escape cancels. Every move is checked against the
 * latest explorer, and `apply` gets its changes to make one after another;
 * the row shows in its new place as soon as the explorer does.
 */
export function useTreeDrag({
  list,
  explorer,
  canChange,
  isOpen,
  expand,
  apply,
}: {
  /** What holds every row, there from the first render on. */
  readonly list: RefObject<HTMLElement | null>;
  readonly explorer: Explorer;
  readonly canChange: boolean;
  /** Whether a folder shows its chats. */
  readonly isOpen: (folderId: number) => boolean;
  readonly expand: (folderId: number) => void;
  readonly apply: (changes: readonly TreeChange[]) => void;
}): TreeDrag {
  const [moving, setMoving] = useState<{
    readonly held: ChatRoot;
    readonly by: "mouse" | "touch" | "keys";
  } | null>(null);
  const [spot, setSpot] = useState<Spot | null>(null);
  const [announcement, setAnnouncement] = useState("");
  const current = { explorer, canChange, isOpen, expand, apply };
  const latest = useRef(current);
  useLayoutEffect(() => {
    latest.current = current;
  });
  const pending = useRef<Pending>({
    stopTouch: null,
    card: null,
    follow: null,
    hover: null,
  });
  const cardRef = useCallback((card: HTMLElement | null) => {
    const box = pending.current;
    box.card = card;
    box.follow?.();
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
      placeOf(explorer, wanted.section, wanted.item) === wanted.at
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
    node.addEventListener("touchmove", keepCancelable, { passive: false });
    node.addEventListener("touchend", keepCancelable, { passive: false });
    return () => {
      node.removeEventListener("touchmove", keepCancelable);
      node.removeEventListener("touchend", keepCancelable);
    };
  }, [list, canChange]);

  // An item gone or archived elsewhere stops moving.
  const live =
    moving !== null && explorer.sectionOf(moving.held) !== null ? moving : null;

  /** Rests a drag on a spot; the same spot again changes nothing. */
  const restOn = (next: Spot | null) => {
    setSpot((now) =>
      typeof now === "object" &&
      typeof next === "object" &&
      now?.key === next?.key &&
      now?.mark === next?.mark
        ? now
        : next,
    );
  };

  /** Leaves the row of `key`, unless the drag rests elsewhere by now. */
  const leaveRow = (key: RowKey) => {
    setSpot((now) =>
      typeof now === "object" && now?.key === key ? null : now,
    );
  };

  /** Opens the collapsed folder a chat rests on after a moment. */
  const hoverOn = (item: ChatRoot | null, held: ChatRoot) => {
    const box = pending.current;
    const key = item === null ? null : itemKey(item);
    if (box.hover?.key === key) return;
    clearHover(box);
    if (
      item?.kind !== "folder" ||
      key === null ||
      held.kind === "folder" ||
      latest.current.isOpen(item.id)
    ) {
      return;
    }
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
    const title = titleOf(now.explorer, held) ?? "This item";
    const changes = now.canChange
      ? changesOn(now.explorer, held, item, mark)
      : [];
    if (changes.length === 0) {
      setAnnouncement(`Can't move ${title} here.`);
      return false;
    }
    now.apply(changes);
    if (mark === "into") now.expand(item.id);
    const place = titleOf(now.explorer, item) ?? "";
    setAnnouncement(
      mark === "into"
        ? `Moved ${title} into ${place}.`
        : `Moved ${title} ${mark === "after" ? "below" : "above"} ${place}.`,
    );
    return true;
  };

  /** Pins or unpins `held` if that still changes anything; says so. */
  const landPin = (held: ChatRoot, pinned: boolean) => {
    const now = latest.current;
    const title = titleOf(now.explorer, held) ?? "This item";
    const changes = now.canChange ? pinChanges(now.explorer, held, pinned) : [];
    if (changes.length === 0) {
      setAnnouncement(`Can't move ${title} here.`);
      return;
    }
    now.apply(changes);
    setAnnouncement(`${pinned ? "Pinned" : "Unpinned"} ${title}.`);
  };

  /** Follows one finger from a long press on a row to its release. */
  const startTouch = (event: TouchEvent<HTMLElement>, held: ChatRoot) => {
    const box = pending.current;
    box.stopTouch?.();
    const finger = event.touches[0];
    if (event.touches.length !== 1 || finger === undefined) return;
    const startX = finger.clientX;
    const startY = finger.clientY;
    let x = startX;
    let y = startY;
    let active = false;
    /** Whether the finger left the spot where it picked the row up. */
    let carried = false;
    let frame = 0;
    /** The place on a row, or the side of the pins, a release lands on. */
    let at: { readonly item: ChatRoot; readonly mark: Mark } | boolean | null =
      null;
    const row = event.currentTarget;
    // A touch stays with the element it began on, even one a new render took
    // off the page, so only that element is sure to see it move and end.
    const target = event.target as HTMLElement;
    let scroller: HTMLElement | null = null;

    const follow = () => {
      const style = box.card?.style;
      style?.setProperty("--finger-x", `${String(x)}px`);
      style?.setProperty("--finger-y", `${String(y)}px`);
    };
    const hitTest = () => {
      const now = latest.current;
      const point = document.elementFromPoint(x, y);
      const pinned = pinSideAt(point);
      const under =
        point
          ?.closest("[data-drop-line]")
          ?.querySelector<HTMLElement>("[data-drop-key]") ?? null;
      const item = keyItem(under?.dataset["dropKey"]);
      hoverOn(item, held);
      at = null;
      if (pinned !== null) {
        if (
          now.canChange &&
          pinChanges(now.explorer, held, pinned).length > 0
        ) {
          at = pinned;
        }
      } else if (under !== null && item !== null) {
        const open = item.kind === "folder" && now.isOpen(item.id);
        const mark = markAt(under, y, held, item, open);
        if (changesOn(now.explorer, held, item, mark).length > 0) {
          at = { item, mark };
        }
      }
      restOn(
        at === null || typeof at === "boolean"
          ? at
          : { key: itemKey(at.item), mark: at.mark },
      );
    };
    const edgeScroll = () => {
      if (scroller !== null) {
        const rect = scroller.getBoundingClientRect();
        const step =
          y < rect.top + EDGE_PX
            ? -EDGE_STEP_PX
            : y > rect.bottom - EDGE_PX
              ? EDGE_STEP_PX
              : 0;
        if (step !== 0) {
          scroller.scrollTop += step;
          hitTest();
        }
      }
      frame = requestAnimationFrame(edgeScroll);
    };
    const onMove = (moved: globalThis.TouchEvent) => {
      const touch = moved.touches[0];
      if (touch === undefined) return;
      x = touch.clientX;
      y = touch.clientY;
      const away = Math.hypot(x - startX, y - startY) > SLOP_PX;
      if (!active) {
        if (away) stop();
        return;
      }
      // The browser already scrolls: the drag gives way.
      if (!moved.cancelable) {
        stop();
        return;
      }
      moved.preventDefault();
      follow();
      if (!carried) {
        // A row held still near an edge neither scrolls the list nor lands.
        if (!away) return;
        carried = true;
        frame = requestAnimationFrame(edgeScroll);
      }
      hitTest();
    };
    const onEnd = (ended: globalThis.TouchEvent) => {
      if (active) {
        // No click on the row under the finger.
        if (ended.cancelable) ended.preventDefault();
        if (typeof at === "boolean") landPin(held, at);
        else if (at !== null) land(held, at.item, at.mark);
      }
      stop();
    };
    // A long press would open the row's actions as well.
    const onMenu = (menu: Event) => {
      menu.preventDefault();
      menu.stopPropagation();
    };
    const timer = window.setTimeout(() => {
      active = true;
      scroller = scrollParent(row);
      box.follow = follow;
      setMoving({ held, by: "touch" });
      setSpot(null);
      // iOS has no `vibrate`, and `haptic` does nothing anywhere else.
      if ("vibrate" in navigator) navigator.vibrate(10);
      haptic("lift");
    }, LONG_PRESS_MS);
    const stop = () => {
      window.clearTimeout(timer);
      cancelAnimationFrame(frame);
      target.removeEventListener("touchmove", onMove);
      target.removeEventListener("touchend", onEnd);
      target.removeEventListener("touchcancel", stop);
      window.removeEventListener("contextmenu", onMenu, true);
      row.removeAttribute("data-held");
      box.stopTouch = null;
      box.follow = null;
      if (active) end();
    };
    row.setAttribute("data-held", "");
    target.addEventListener("touchmove", onMove, { passive: false });
    target.addEventListener("touchend", onEnd, { passive: false });
    target.addEventListener("touchcancel", stop);
    window.addEventListener("contextmenu", onMenu, true);
    box.stopTouch = stop;
  };

  // Escape drops a cut or a touch drag; a mouse drag has the browser's own.
  // On the document, so it is used up before the open chat's listener on the
  // window, which would stop a reply.
  const cancelable = live !== null && live.by !== "mouse";
  useEffect(() => {
    if (!cancelable) return;
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      event.preventDefault();
      const box = pending.current;
      box.stopTouch?.();
      clearHover(box);
      setMoving(null);
      setSpot(null);
      setAnnouncement("Move canceled.");
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
    };
  }, [cancelable]);

  useEffect(() => {
    const box = pending.current;
    return () => {
      box.stopTouch?.();
      clearHover(box);
    };
  }, []);

  /** Moves the row of `item` one place up or down in its section. */
  const step = (item: ChatRoot, down: boolean) => {
    const section = explorer.sectionOf(item);
    if (!canChange || section === null) return;
    const at = placeOf(explorer, section, item);
    const next = explorer.items(section)[at + (down ? 1 : -1)];
    if (next === undefined) {
      setAnnouncement(
        `${titleOf(explorer, item) ?? "This item"} is already ${down ? "last" : "first"}.`,
      );
    } else if (land(item, next, down ? "after" : "before")) {
      refocus.current = { item, section, at };
    }
  };

  const bind = (item: ChatRoot): TreeDragProps => {
    const key = itemKey(item);
    /** Where a mouse drag over this row would land, if it may. */
    const markOf = (event: DragEvent<HTMLElement>): Mark | null => {
      if (live?.by !== "mouse") return null;
      const open = item.kind === "folder" && isOpen(item.id);
      const mark = markAt(
        event.currentTarget,
        event.clientY,
        live.held,
        item,
        open,
      );
      return changesOn(explorer, live.held, item, mark).length > 0
        ? mark
        : null;
    };
    const onDragOver = (event: DragEvent<HTMLElement>) => {
      if (live?.by !== "mouse") return;
      hoverOn(item, live.held);
      const mark = markOf(event);
      if (mark === null) {
        leaveRow(key);
        return;
      }
      event.preventDefault();
      event.dataTransfer.dropEffect = "move";
      restOn({ key, mark });
    };
    return {
      ...(canChange
        ? {
            draggable: true,
            onDragStart: (event: DragEvent<HTMLElement>) => {
              // A finger already drags it with a long press.
              if (pending.current.stopTouch !== null) {
                event.preventDefault();
                return;
              }
              event.dataTransfer.effectAllowed = "move";
              event.dataTransfer.setData(
                "text/plain",
                titleOf(explorer, item) ?? "",
              );
              // Should a change elsewhere take the row off the page meanwhile,
              // only the row itself can still see its drag end.
              event.currentTarget.addEventListener("dragend", end, {
                once: true,
              });
              setMoving({ held: item, by: "mouse" });
              setSpot(null);
            },
            onDragEnd: end,
            onTouchStart: (event: TouchEvent<HTMLElement>) => {
              startTouch(event, item);
            },
          }
        : {}),
      onDragEnter: onDragOver,
      onDragOver,
      onDragLeave: (event: DragEvent<HTMLElement>) => {
        // Entering the row's own icon or title is no leave.
        if (
          event.relatedTarget instanceof Node &&
          event.currentTarget.contains(event.relatedTarget)
        ) {
          return;
        }
        leaveRow(key);
        if (pending.current.hover?.key === key) clearHover(pending.current);
      },
      onDrop: (event: DragEvent<HTMLElement>) => {
        event.preventDefault();
        const mark = markOf(event);
        if (live?.by === "mouse" && mark !== null) land(live.held, item, mark);
        end();
      },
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
          setAnnouncement(
            `Cut ${titleOf(explorer, item) ?? "this item"}. Press ${PASTE} on a folder to move it there, on the folder it is in to take it out, or on another row to move it below, or Escape to cancel.`,
          );
        } else if (letter === "v" && live?.by === "keys") {
          event.preventDefault();
          if (land(live.held, item, pasteMark(explorer, live.held, item))) {
            end();
          }
        }
      },
      "data-drop-key": key,
    };
  };

  /** Whether dropping the dragged item on that side still changes its pin. */
  const takesPin = (pinned: boolean) =>
    canChange &&
    live !== null &&
    pinChanges(explorer, live.held, pinned).length > 0;

  const bindPin = (pinned: boolean): PinDropProps => {
    const onDragOver = (event: DragEvent<HTMLElement>) => {
      if (live?.by !== "mouse" || !takesPin(pinned)) return;
      event.preventDefault();
      event.dataTransfer.dropEffect = "move";
      restOn(pinned);
    };
    return {
      onDragEnter: onDragOver,
      onDragOver,
      onDragLeave: (event: DragEvent<HTMLElement>) => {
        // Areas of one side touch: entering the next one is no leave.
        if (pinSideAt(event.relatedTarget) === pinned) return;
        setSpot((now) => (now === pinned ? null : now));
      },
      onDrop: (event: DragEvent<HTMLElement>) => {
        event.preventDefault();
        if (live?.by === "mouse") landPin(live.held, pinned);
        end();
      },
      "data-pin-target": pinned ? "true" : "false",
    };
  };

  return {
    over: live === null || typeof spot === "boolean" ? null : spot,
    draggingChat:
      canChange &&
      live !== null &&
      live.by !== "keys" &&
      live.held.kind === "chat",
    pinTarget: typeof spot === "boolean" && takesPin(spot) ? spot : null,
    source: live === null ? null : itemKey(live.held),
    lifted: live?.by === "touch" ? live.held : null,
    cardRef,
    bind,
    bindPin,
    announcement,
  };
}
