import {
  startTransition,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { MOVING } from "../../ui";

/**
 * Rows a chat opens with, its latest: what a phone shows. They come in while
 * the chat still slides, so each one more could cost a frame of that. A view
 * with room left gets the next ones at once.
 */
const FIRST = 10;
/** Earlier rows that join them at a time, few enough to keep frames coming. */
const MORE = 20;
/** New history mounts in smaller chunks than an ordinary chat entrance. */
const PAGE_ROWS = 8;
/** Approximate Markdown work per chunk, in UTF-16 code units. */
const PAGE_TEXT = 16_000;
/** The longest a pane takes to come in, in milliseconds. */
const ENTRANCE = 300;
/** A frame between two joins, for whatever else is waiting. */
const BREATH = 16;
/** How long after the last touch or key what it set off may still move. */
const QUIET = 400;
/** What tells that the page is in use. A mouse only passing by is not. */
const INPUTS = ["pointerdown", "pointerup", "touchmove", "wheel", "keydown"];

interface Opened {
  readonly chat: bigint | string;
  /** The first row shown; null for all of them, undefined before any came. */
  readonly first: string | null | undefined;
  /** Another number each time other rows than before come first. */
  readonly step: number;
  /** The entrance is over. */
  readonly rested: boolean;
  /** The loaded head, to distinguish a prepend from a newly opened chat. */
  readonly head?: string | undefined;
  /** A costly older page, not the chat's opening animation. */
  readonly paging?: boolean;
}

/** Earlier rows about to join those of `step`, from `first` on. */
interface Joined {
  readonly step: number;
  readonly first: string | null;
}

/** The next rows above `start`, with one indivisible message always allowed. */
function pageStart<Row>(
  rows: readonly Row[],
  start: number,
  cost: (row: Row) => number,
): number {
  let next = start;
  let text = 0;
  while (next > 0 && start - next < PAGE_ROWS) {
    const row = rows[next - 1];
    if (row === undefined) break;
    const more = cost(row);
    if (next < start && text + more > PAGE_TEXT) break;
    text += more;
    next -= 1;
  }
  return next;
}

/**
 * The rows of a chat as it opens: the latest ones at once, so that a long
 * chat opens as fast as a short one, then the earlier ones a few at a time.
 * They are loaded already, only not shown: `earlier` tells such rows from the
 * start of the log, and `showEarlier` shows the next of them right away, for
 * a view with room left or a reader on the way up. `whole` shows all, as to
 * go to any one of them. Opening rows wait while the page is in use. Costly
 * prepends use `cost` to join in small chunks without another entrance delay,
 * even during scrolling; neither kind joins while a pane slides.
 */
export function useLatestRows<Row extends { readonly id: string }>(
  rows: readonly Row[],
  chat: bigint | string,
  whole: boolean,
  cost?: (row: Row) => number,
): {
  readonly shown: readonly Row[];
  readonly earlier: boolean;
  readonly showEarlier: () => void;
} {
  const [stored, setOpened] = useState<Opened>({
    chat,
    first: undefined,
    step: 0,
    rested: false,
  });
  // Rows join in a transition, and React keeps nothing that a render corrects
  // in a state with one still to come: each render would correct it again, and
  // what is then set after each commit renders once more, without an end. So
  // it has a state of its own, which no render corrects.
  const [joined, setJoined] = useState<Joined | null>(null);
  let opened = stored;
  if (opened.chat !== chat) {
    opened = { chat, first: undefined, step: stored.step + 1, rested: false };
  } else if (joined?.step === opened.step) {
    const { first, step } = joined;
    opened = { ...opened, first, step: step + 1, rested: true };
  }
  if (whole) {
    if (opened.first !== null) {
      opened = {
        ...opened,
        first: null,
        step: opened.step + 1,
        paging: false,
      };
    }
  } else if (opened.first === null && cost !== undefined) {
    const before = rows.findIndex(({ id }) => id === opened.head);
    // Small pages remain one commit. Large Markdown pages must not parse and
    // mount all their offscreen messages in the reader's next scroll frame.
    if (before > PAGE_ROWS) {
      let text = 0;
      for (let at = 0; at < before && text <= PAGE_TEXT; at += 1) {
        const row = rows[at];
        if (row !== undefined) text += cost(row);
      }
      if (text > PAGE_TEXT) {
        const first = rows[pageStart(rows, before, cost)]?.id ?? null;
        opened = {
          ...opened,
          first,
          step: opened.step + 1,
          paging: true,
          rested: true,
        };
      }
    }
  }
  if (!whole && opened.first === undefined && rows.length > 0) {
    // A few more are not worth a second step.
    const first =
      rows.length > FIRST + MORE / 4
        ? rows[rows.length - FIRST]?.id
        : undefined;
    opened = { ...opened, first: first ?? null };
  }
  const head = rows[0]?.id;
  if (opened.head !== head) {
    opened = { ...opened, head };
  }
  if (opened !== stored) {
    setOpened(opened);
  }

  const { first, step, rested, paging } = opened;
  // A first row that is gone, as live messages trim the oldest, leaves only
  // rows after it: all of them show.
  const start =
    typeof first === "string"
      ? Math.max(
          0,
          rows.findIndex(({ id }) => id === first),
        )
      : 0;
  const earlier = start > 0;
  const nextStart =
    paging && cost !== undefined
      ? pageStart(rows, start, cost)
      : Math.max(0, start - MORE);
  const next = nextStart > 0 ? (rows[nextStart]?.id ?? null) : null;
  const showEarlier = useCallback(() => {
    setOpened((now) =>
      now.step === step ? { ...now, first: next, step: step + 1 } : now,
    );
  }, [step, next]);

  // When the page was last in use, across the joins.
  const used = useRef(Number.NEGATIVE_INFINITY);
  useEffect(() => {
    if (!earlier) {
      return;
    }
    const use = () => {
      used.current = performance.now();
    };
    for (const input of INPUTS) {
      window.addEventListener(input, use, { capture: true, passive: true });
    }
    return () => {
      for (const input of INPUTS) {
        window.removeEventListener(input, use, { capture: true });
      }
    };
  }, [earlier]);
  useEffect(() => {
    if (!earlier) {
      return;
    }
    let timer = 0;
    const join = () => {
      const left = used.current + QUIET - performance.now();
      if (
        (!paging && left > 0) ||
        document.querySelector(`[${MOVING}]`) !== null
      ) {
        timer = window.setTimeout(join, Math.max(left, BREATH));
        return;
      }
      startTransition(() => {
        setJoined({ step, first: next });
      });
    };
    timer = window.setTimeout(join, paging || rested ? BREATH : ENTRANCE);
    return () => {
      window.clearTimeout(timer);
    };
  }, [earlier, step, next, rested, paging]);

  const shown = useMemo(
    () => (start > 0 ? rows.slice(start) : rows),
    [rows, start],
  );
  return { shown, earlier, showEarlier };
}
