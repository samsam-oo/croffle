import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type DragEvent,
  type KeyboardEvent,
  type TouchEvent,
} from "react";

import type { ChatTree } from "../connection";
import {
  canDrop,
  type Dragged,
  type Explorer,
  type RowKey,
  type Target,
} from "./explorer";
import { chatScope } from "./TreeDialogModel";

/** How long a finger rests on a row before it picks the row up. */
const LONG_PRESS_MS = 400;
/** How far a finger may wander before the press counts as a scroll. */
const SLOP_PX = 8;
/** How long a dragged item rests on a collapsed row before it opens. */
const HOVER_OPEN_MS = 600;
/** A touch drag this close to the list's top or bottom edge scrolls it. */
const EDGE_PX = 48;
/** Pixels scrolled each frame while a touch drag rests at an edge. */
const EDGE_STEP_PX = 8;

const PASTE = /Mac|iPhone|iPad/u.test(navigator.userAgent)
  ? "Command+V"
  : "Ctrl+V";

/**
 * Props `bind` gives a row button: native drag and drop for mice, a long
 * press for touch, and cut and paste keys. Target rows also carry their
 * place, for touch drags to find under the finger.
 */
export interface TreeDragProps {
  readonly draggable?: boolean;
  readonly onDragStart?: (event: DragEvent<HTMLElement>) => void;
  readonly onDragEnd?: () => void;
  readonly onDragEnter?: (event: DragEvent<HTMLElement>) => void;
  readonly onDragOver?: (event: DragEvent<HTMLElement>) => void;
  readonly onDragLeave?: (event: DragEvent<HTMLElement>) => void;
  readonly onDrop?: (event: DragEvent<HTMLElement>) => void;
  readonly onTouchStart?: (event: TouchEvent<HTMLElement>) => void;
  readonly onKeyDown: (event: KeyboardEvent<HTMLElement>) => void;
  readonly "data-drop-key"?: RowKey;
  readonly "data-drop-scope"?: string;
  readonly "data-drop-folder"?: string;
}

export interface TreeDrag {
  /** The valid target row a drag rests on. */
  readonly over: RowKey | null;
  /** The row being dragged, or cut for pasting. */
  readonly source: RowKey | null;
  /** Props of a row: `drag` its own item, `target` where it takes drops. */
  readonly bind: (
    key: RowKey,
    drag?: Dragged,
    target?: Target,
  ) => TreeDragProps;
  /** What happened last, for a polite live region. */
  readonly announcement: string;
}

interface Moving {
  readonly dragged: Dragged;
  readonly source: RowKey;
  readonly by: "mouse" | "touch" | "keys";
}

/** The title of what `dragged` names while it can still move, else null. */
function titleOf(
  explorer: Explorer,
  tree: ChatTree,
  dragged: Dragged,
): string | null {
  if (dragged.kind === "folder") {
    const folder = explorer.folders.get(dragged.id);
    return folder === undefined || explorer.hiddenFolder(folder.id)
      ? null
      : folder.title;
  }
  const chat = tree.chats.find((item) => item.id === dragged.id);
  return chat === undefined ||
    chat.archived ||
    explorer.hiddenFolder(chat.folderId)
    ? null
    : chat.title;
}

interface Pending {
  /** Ends the touch session, if one runs. */
  stopTouch: (() => void) | null;
  /** The row a drag rests on, and its pending open. */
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

/**
 * Moves chats and folders by dragging their rows: a mouse drags natively, a
 * finger after a long press (a quick swipe still scrolls), and the keyboard
 * cuts the focused row with Ctrl/Cmd+X and pastes it on a target row with
 * Ctrl/Cmd+V; Escape cancels. Resting on a row opens it after a moment; a
 * drop opens its target. Every move is checked against the latest tree.
 */
export function useTreeDrag({
  explorer,
  tree,
  canChange,
  move,
  expand,
}: {
  readonly explorer: Explorer;
  readonly tree: ChatTree;
  readonly canChange: boolean;
  readonly move: (dragged: Dragged, target: Target) => void;
  readonly expand: (key: RowKey) => void;
}): TreeDrag {
  const [moving, setMoving] = useState<Moving | null>(null);
  const [over, setOver] = useState<RowKey | null>(null);
  const [announcement, setAnnouncement] = useState("");
  const latest = useRef({ explorer, tree, canChange, move, expand });
  useLayoutEffect(() => {
    latest.current = { explorer, tree, canChange, move, expand };
  });
  const pending = useRef<Pending>({ stopTouch: null, hover: null });

  // An item gone or archived elsewhere stops moving.
  const live =
    moving !== null && titleOf(explorer, tree, moving.dragged) !== null
      ? moving
      : null;

  /** Opens `key` after a rest when it holds places of the item's scope. */
  const hoverOn = (key: RowKey | null, dragged: Dragged, target?: Target) => {
    const box = pending.current;
    if (box.hover?.key === key) return;
    clearHover(box);
    if (key === null || target === undefined) return;
    const { explorer: view, tree: now } = latest.current;
    let scope: number | null | undefined;
    if (dragged.kind === "folder") {
      scope = view.folders.get(dragged.id)?.botId;
    } else {
      const chat = now.chats.find((item) => item.id === dragged.id);
      scope = chat === undefined ? undefined : chatScope(chat);
    }
    if (scope !== target.scope) return;
    box.hover = {
      key,
      timer: window.setTimeout(() => {
        latest.current.expand(key);
      }, HOVER_OPEN_MS),
    };
  };

  const end = () => {
    clearHover(pending.current);
    setMoving(null);
    setOver(null);
  };

  /** Moves `dragged` to `target`, row `key`, if it still may; says so. */
  const finish = (dragged: Dragged, target: Target, key: RowKey): boolean => {
    const { explorer: view, tree: now, canChange: may } = latest.current;
    const title = titleOf(view, now, dragged) ?? "This item";
    if (!may || !canDrop(view, now, dragged, target)) {
      setAnnouncement(`Can't move ${title} here.`);
      return false;
    }
    latest.current.move(dragged, target);
    latest.current.expand(key);
    const into =
      target.folderId === null ? undefined : view.folders.get(target.folderId);
    setAnnouncement(
      into !== undefined
        ? `Moved ${title} into ${into.title}.`
        : target.scope === null
          ? `Moved ${title} to Group chats.`
          : `Moved ${title} to the top level.`,
    );
    return true;
  };

  /** Follows one finger from a long press on row `key` to its release. */
  const startTouch = (
    event: TouchEvent<HTMLElement>,
    key: RowKey,
    dragged: Dragged,
  ) => {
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
    let at: { readonly key: RowKey; readonly target: Target } | null = null;
    const row = event.currentTarget;
    let scroller: HTMLElement | null = null;

    const hitTest = () => {
      const under = document
        .elementFromPoint(x, y)
        ?.closest<HTMLElement>("[data-drop-key]");
      const rowKey = under?.dataset["dropKey"];
      const scope = under?.dataset["dropScope"];
      const folder = under?.dataset["dropFolder"];
      const found =
        rowKey === undefined || scope === undefined || folder === undefined
          ? null
          : {
              key: rowKey,
              target: {
                scope: scope === "" ? null : Number(scope),
                folderId: folder === "" ? null : Number(folder),
              },
            };
      hoverOn(found?.key ?? null, dragged, found?.target);
      const { explorer: view, tree: now } = latest.current;
      at =
        found !== null && canDrop(view, now, dragged, found.target)
          ? found
          : null;
      setOver(at?.key ?? null);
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
        if (at !== null) finish(dragged, at.target, at.key);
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
      setMoving({ dragged, source: key, by: "touch" });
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

  const bind = (
    key: RowKey,
    drag?: Dragged,
    target?: Target,
  ): TreeDragProps => {
    const onDragOver = (event: DragEvent<HTMLElement>) => {
      if (live?.by !== "mouse" || target === undefined) return;
      hoverOn(key, live.dragged, target);
      if (!canDrop(explorer, tree, live.dragged, target)) {
        if (over === key) setOver(null);
        return;
      }
      event.preventDefault();
      event.dataTransfer.dropEffect = "move";
      if (over !== key) setOver(key);
    };
    return {
      ...(drag === undefined || !canChange
        ? {}
        : {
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
                titleOf(explorer, tree, drag) ?? "",
              );
              setMoving({ dragged: drag, source: key, by: "mouse" });
              setOver(null);
            },
            onDragEnd: end,
            onTouchStart: (event: TouchEvent<HTMLElement>) => {
              startTouch(event, key, drag);
            },
          }),
      ...(target === undefined
        ? {}
        : {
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
              if (over === key) setOver(null);
              if (pending.current.hover?.key === key) {
                clearHover(pending.current);
              }
            },
            onDrop: (event: DragEvent<HTMLElement>) => {
              event.preventDefault();
              if (live?.by === "mouse") finish(live.dragged, target, key);
              end();
            },
            "data-drop-key": key,
            "data-drop-scope":
              target.scope === null ? "" : String(target.scope),
            "data-drop-folder":
              target.folderId === null ? "" : String(target.folderId),
          }),
      onKeyDown: (event: KeyboardEvent<HTMLElement>) => {
        if (
          !(event.ctrlKey || event.metaKey) ||
          event.altKey ||
          event.shiftKey
        ) {
          return;
        }
        const letter = event.key.toLowerCase();
        if (letter === "x" && drag !== undefined && canChange) {
          event.preventDefault();
          const title = titleOf(explorer, tree, drag);
          if (title === null) return;
          setMoving({ dragged: drag, source: key, by: "keys" });
          setOver(null);
          setAnnouncement(
            `Cut ${title}. Choose a folder and press ${PASTE} to move it there, or Escape to cancel.`,
          );
        } else if (letter === "v" && live?.by === "keys") {
          event.preventDefault();
          if (target === undefined) {
            setAnnouncement(
              `Can't move ${titleOf(explorer, tree, live.dragged) ?? "This item"} here.`,
            );
          } else if (finish(live.dragged, target, key)) {
            end();
          }
        }
      },
    };
  };

  return {
    over: live === null ? null : over,
    source: live?.source ?? null,
    bind,
    announcement,
  };
}
