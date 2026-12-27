import {
  type FocusEvent,
  type KeyboardEvent,
  type MouseEvent,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

/** Keys that move the focus through an open list. */
const MOVES = ["ArrowDown", "ArrowUp", "Home", "End"];

/** The gap between a button and its list, in px (`step-popover`). */
const GAP = 4;

/** Room a list keeps from the top and bottom of what shows it, in px. */
const EDGE = 8;

/** A list's tallest height, in rem (`step-popover`). */
const TALLEST = 18;

/** Lower heights `data-room` may cap a list to, in rem. */
const ROOMS = [16, 14, 12, 10, 8, 6, 4];

/** `overflow` values that clip what floats past an element's box. */
const CLIPPING = ["auto", "scroll", "hidden", "clip"];

/**
 * WebKit blurs a pressed button without focusing the next one. Move focus
 * directly instead: a blur to nowhere closes the picker before the click
 * can pick a choice or toggle the list shut.
 */
export function focusPickerButton(event: MouseEvent) {
  const button =
    event.target instanceof Element ? event.target.closest("button") : null;
  if (button !== null && event.button === 0) {
    event.preventDefault();
    button.focus({ preventScroll: true });
  }
}

/** Move focus through a list in response to its navigation keys. */
export function moveInList(event: KeyboardEvent, list: HTMLElement | null) {
  if (!MOVES.includes(event.key)) return;
  const items = Array.from(list?.querySelectorAll<HTMLElement>("button") ?? []);
  const index = items.findIndex((item) => item === document.activeElement);
  const last = items.length - 1;
  const moves: Record<string, number> = {
    ArrowDown: index === last ? 0 : index + 1,
    ArrowUp: index <= 0 ? last : index - 1,
    Home: 0,
    End: last,
  };
  event.preventDefault();
  items[moves[event.key] ?? 0]?.focus();
}

/** Which side of its button a list floats on. */
export type Side = "above" | "below";

/** Where a list floats: its side, the button edge it lines up with, its cap. */
interface Place {
  readonly side: Side;
  /** `end`: from the button's right edge, as the left one would clip it. */
  readonly align: "start" | "end";
  /** One of `ROOMS`, or undefined for `TALLEST`. */
  readonly room: number | undefined;
}

/**
 * Where the list of `wrapper` (its button's box) fits: on the `prefer` side
 * while all of it fits there, else on the side where more of it shows,
 * capped to the room on that side; from the button's left edge unless its
 * right edge clips less of it. The room is what the viewport and every
 * clipping ancestor (the Settings pane, the dialog) show, so the list stays
 * visible and never grows the pane's scroll range.
 */
function placeOf(wrapper: HTMLElement, list: HTMLElement, prefer: Side): Place {
  let top = 0;
  let bottom = window.innerHeight;
  let left = 0;
  let right = window.innerWidth;
  for (
    let node = wrapper.parentElement;
    node !== null && node !== document.body;
    node = node.parentElement
  ) {
    const style = getComputedStyle(node);
    const box = node.getBoundingClientRect();
    if (CLIPPING.includes(style.overflowY)) {
      const inner = box.top + node.clientTop;
      top = Math.max(top, inner);
      bottom = Math.min(bottom, inner + node.clientHeight);
    }
    if (CLIPPING.includes(style.overflowX)) {
      const inner = box.left + node.clientLeft;
      left = Math.max(left, inner);
      right = Math.min(right, inner + node.clientWidth);
    }
  }
  const rem =
    Number.parseFloat(getComputedStyle(document.documentElement).fontSize) ||
    16;
  const anchor = wrapper.getBoundingClientRect();
  const height = Math.min(list.scrollHeight, TALLEST * rem);
  /** The tallest of `ROOMS` that `space` holds; undefined while it holds all. */
  const cap = (space: number) =>
    height <= space
      ? undefined
      : (ROOMS.find((room) => room * rem <= space) ?? 4);
  const rooms: Record<Side, number | undefined> = {
    above: cap(anchor.top - top - GAP - EDGE),
    below: cap(bottom - anchor.bottom - GAP - EDGE),
  };
  const other: Side = prefer === "above" ? "below" : "above";
  const near = rooms[prefer];
  // An undefined room shows all of the list.
  const side =
    near !== undefined && (rooms[other] ?? height / rem) > near
      ? other
      : prefer;
  const width = list.offsetWidth;
  const pastRight = anchor.left + width - right;
  const pastLeft = left - (anchor.right - width);
  return {
    side,
    align: pastRight > 0 && pastLeft < pastRight ? "end" : "start",
    room: rooms[side],
  };
}

/**
 * The shared behavior of a quiet button whose choices float as a list
 * (`root` holds both; `trigger` is the button, `list` the list of choice
 * buttons). While `shown`, the arrow keys, Home, and End walk the choices
 * from the button or a choice without picking; Escape (which leaves
 * Settings open, as the root carries `data-settings-escape`) and `close`
 * shut the list and return the focus to the button; a press outside, or the
 * focus leaving the root (Tab), shuts it without moving the focus.
 *
 * With `prefer`, the hook also places the list (`step-popover`, spread
 * `attributes` on it): on that side while it fits, see `placeOf`, again
 * after every render, scroll, and resize; on opening, the pressed choice
 * scrolls into the list's view once its cap is set. Without it, CSS places
 * the list.
 */
export function useFloatingList<Root extends HTMLElement>(
  shown: boolean,
  setOpen: (open: boolean) => void,
  prefer?: Side,
) {
  const root = useRef<Root>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const initial: Place = {
    side: prefer ?? "below",
    align: "start",
    room: undefined,
  };
  const [place, setPlace] = useState(initial);
  /** The place last set, read where the state is not. */
  const placed = useRef(initial);
  /** The list closed on the user's request: the focus returns to the button. */
  const refocus = useRef(false);
  /** The pressed choice has yet to scroll into view since the list opened. */
  const unscrolled = useRef(true);

  useLayoutEffect(() => {
    if (!shown && refocus.current) {
      refocus.current = false;
      trigger.current?.focus();
    }
  }, [shown]);

  /** Places the list again; false while that changed its place. */
  const reposition = useCallback((): boolean => {
    if (
      prefer === undefined ||
      root.current === null ||
      list.current === null
    ) {
      return true;
    }
    const next = placeOf(root.current, list.current, prefer);
    const before = placed.current;
    if (
      before.side === next.side &&
      before.align === next.align &&
      before.room === next.room
    ) {
      return true;
    }
    placed.current = next;
    setPlace(next);
    return false;
  }, [prefer]);

  // Before the first paint and after every render, as the cards above may
  // have grown or moved. Once the list keeps its place, the pressed choice
  // scrolls to the middle of the list's view, so a capped list shows it.
  useLayoutEffect(() => {
    if (!shown) {
      unscrolled.current = true;
      return;
    }
    if (prefer === undefined || !reposition() || !unscrolled.current) {
      return;
    }
    unscrolled.current = false;
    const element = list.current;
    const checked =
      element?.querySelector<HTMLElement>('[aria-pressed="true"]') ?? null;
    if (element === null || checked === null) {
      return;
    }
    element.scrollTop =
      checked.offsetTop - (element.clientHeight - checked.offsetHeight) / 2;
  });

  useEffect(() => {
    if (!shown) {
      return;
    }
    const outside = (event: PointerEvent) => {
      if (!(
        event.target instanceof Node && root.current?.contains(event.target)
      )) {
        setOpen(false);
      }
    };
    document.addEventListener("pointerdown", outside, true);
    if (prefer !== undefined) {
      // Capture: the Settings pane's scroll events do not bubble.
      window.addEventListener("scroll", reposition, true);
      window.addEventListener("resize", reposition);
    }
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("scroll", reposition, true);
      window.removeEventListener("resize", reposition);
    };
  }, [shown, setOpen, prefer, reposition]);

  const close = () => {
    refocus.current = true;
    setOpen(false);
  };

  const onKeyDown = (event: KeyboardEvent) => {
    if (!shown) {
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      close();
      return;
    }
    moveInList(event, list.current);
  };

  // The focus leaving the button and its list closes the list where it is.
  const onBlur = (event: FocusEvent) => {
    if (shown && !event.currentTarget.contains(event.relatedTarget)) {
      setOpen(false);
    }
  };

  const attributes = {
    "data-side": place.side === "above" ? "above" : undefined,
    "data-align": place.align === "end" ? "end" : undefined,
    "data-room": place.room,
  };

  return { root, trigger, list, attributes, close, onKeyDown, onBlur };
}
