import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type DragEvent,
  type KeyboardEvent,
  type TouchEvent,
} from "react";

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

/** Where on a row a dragged item would land. */
export type Mark = "before" | "after" | "into";

/**
 * Props `bind` gives a row button: native drag and drop for mice, a long
 * press for touch, and cut, paste, and reorder keys. The key is there for touch drags to
 * find the row under the finger.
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

/** The row a drag rests on and where on it the drop lands. */
interface Over {
  readonly key: RowKey;
  readonly mark: Mark;
}

export interface TreeDrag {
  /** The valid target a drag rests on. */
  readonly over: Over | null;
  /** The row being dragged, or cut for pasting. */
  readonly source: RowKey | null;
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

interface Pending {
  /** Ends the touch session, if one runs. */
  stopTouch: (() => void) | null;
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
 * a chat on the middle of a folder's row, in the folder. A chat resting on a
 * collapsed folder opens it after a moment. The keyboard cuts the focused
 * row with Ctrl/Cmd+X and pastes it on another with Ctrl/Cmd+V (see
 * `pasteMark`), and moves it up or down within its section with Alt+ArrowUp
 * and Alt+ArrowDown. Escape cancels. Every move is checked against the
 * latest explorer, and `apply` gets its changes to make one after another.
 */
export function useTreeDrag({
  explorer,
  canChange,
  isOpen,
  expand,
  apply,
}: {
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
  const [over, setOver] = useState<Over | null>(null);
  const [announcement, setAnnouncement] = useState("");
  const current = { explorer, canChange, isOpen, expand, apply };
  const latest = useRef(current);
  useLayoutEffect(() => {
    latest.current = current;
  });
  const pending = useRef<Pending>({ stopTouch: null, hover: null });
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

  // An item gone or archived elsewhere stops moving.
  const live =
    moving !== null && explorer.sectionOf(moving.held) !== null ? moving : null;

  /** Rests a drag on a spot; the same spot again changes nothing. */
  const restOn = (next: Over | null) => {
    setOver((now) =>
      now?.key === next?.key && now?.mark === next?.mark ? now : next,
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
    setOver(null);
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
    let frame = 0;
    let at: { readonly item: ChatRoot; readonly mark: Mark } | null = null;
    const row = event.currentTarget;
    let scroller: HTMLElement | null = null;

    const hitTest = () => {
      const now = latest.current;
      const under =
        document
          .elementFromPoint(x, y)
          ?.closest<HTMLElement>("[data-drop-key]") ?? null;
      const item = keyItem(under?.dataset["dropKey"]);
      hoverOn(item, held);
      at = null;
      if (under !== null && item !== null) {
        const open = item.kind === "folder" && now.isOpen(item.id);
        const mark = markAt(under, y, held, item, open);
        if (changesOn(now.explorer, held, item, mark).length > 0) {
          at = { item, mark };
        }
      }
      restOn(at === null ? null : { key: itemKey(at.item), mark: at.mark });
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
      if (!active) {
        if (Math.hypot(x - startX, y - startY) > SLOP_PX) stop();
        return;
      }
      // The browser already scrolls: the drag gives way.
      if (!moved.cancelable) {
        stop();
        return;
      }
      moved.preventDefault();
      hitTest();
    };
    const onEnd = (ended: globalThis.TouchEvent) => {
      if (active) {
        // No click on the row under the finger.
        if (ended.cancelable) ended.preventDefault();
        if (at !== null) land(held, at.item, at.mark);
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
      setMoving({ held, by: "touch" });
      setOver(null);
      if ("vibrate" in navigator) navigator.vibrate(10);
      frame = requestAnimationFrame(edgeScroll);
    }, LONG_PRESS_MS);
    const stop = () => {
      window.clearTimeout(timer);
      cancelAnimationFrame(frame);
      window.removeEventListener("touchmove", onMove);
      window.removeEventListener("touchend", onEnd);
      window.removeEventListener("touchcancel", stop);
      window.removeEventListener("contextmenu", onMenu, true);
      box.stopTouch = null;
      if (active) end();
    };
    window.addEventListener("touchmove", onMove, { passive: false });
    window.addEventListener("touchend", onEnd, { passive: false });
    window.addEventListener("touchcancel", stop);
    window.addEventListener("contextmenu", onMenu, true);
    box.stopTouch = stop;
  };

  // Escape drops a cut or a touch drag; a mouse drag has the browser's own.
  const cancelable = live !== null && live.by !== "mouse";
  useEffect(() => {
    if (!cancelable) return;
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (event.key !== "Escape") return;
      const box = pending.current;
      box.stopTouch?.();
      clearHover(box);
      setMoving(null);
      setOver(null);
      setAnnouncement("Move canceled.");
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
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
        if (over?.key === key) setOver(null);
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
              setMoving({ held: item, by: "mouse" });
              setOver(null);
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
        if (over?.key === key) setOver(null);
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
          setOver(null);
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

  return {
    over: live === null ? null : over,
    source: live === null ? null : itemKey(live.held),
    bind,
    announcement,
  };
}
