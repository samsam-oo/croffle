import {
  startTransition,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { MOVING } from "../../ui";
import type { Row } from "./rows";

/**
 * Rows a chat opens with, its latest: what a phone shows. They come in while
 * the chat still slides, so each one more could cost a frame of that. A view
 * with room left gets the next ones at once.
 */
const FIRST = 10;
/** Earlier rows that join them at a time, few enough to keep frames coming. */
const MORE = 20;
/** The longest a pane takes to come in, in milliseconds. */
const ENTRANCE = 300;
/** A frame between two joins, for whatever else is waiting. */
const BREATH = 16;
/** How long after the last touch or key what it set off may still move. */
const QUIET = 400;
/** What tells that the page is in use. A mouse only passing by is not. */
const INPUTS = ["pointerdown", "pointerup", "touchmove", "wheel", "keydown"];

interface Opened {
  readonly sessionId: bigint;
  /** The first row shown; null for all of them, undefined before any came. */
  readonly first: string | null | undefined;
  /** The entrance is over. */
  readonly rested: boolean;
}

/**
 * The rows of a chat as it opens: the latest ones at once, so that a long
 * chat opens as fast as a short one, then the earlier ones a few at a time.
 * They are loaded already, only not shown: `earlier` tells such rows from the
 * start of the log, and `showEarlier` shows the next of them right away, for
 * a view with room left or a reader on the way up. `whole` shows all, as to
 * go to any one of them. None joins while the page is in use or a pane slides,
 * so that never waits for them.
 */
export function useLatestRows(
  rows: readonly Row[],
  sessionId: bigint,
  whole: boolean,
): {
  readonly shown: readonly Row[];
  readonly earlier: boolean;
  readonly showEarlier: () => void;
} {
  const [stored, setOpened] = useState<Opened>({
    sessionId,
    first: undefined,
    rested: false,
  });
  let opened = stored;
  if (opened.sessionId !== sessionId) {
    opened = { sessionId, first: undefined, rested: false };
  }
  if (whole) {
    if (opened.first !== null) {
      opened = { ...opened, first: null };
    }
  } else if (opened.first === undefined && rows.length > 0) {
    // A few more are not worth a second step.
    const first =
      rows.length > FIRST + MORE / 4
        ? rows[rows.length - FIRST]?.id
        : undefined;
    opened = { ...opened, first: first ?? null };
  }
  if (opened !== stored) {
    setOpened(opened);
  }

  const { first, rested } = opened;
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
  const next = start > MORE ? (rows[start - MORE]?.id ?? null) : null;
  const showEarlier = useCallback(() => {
    setOpened((now) =>
      now.sessionId === sessionId && now.first === first
        ? { ...now, first: next }
        : now,
    );
  }, [sessionId, first, next]);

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
      if (left > 0 || document.querySelector(`[${MOVING}]`) !== null) {
        timer = window.setTimeout(join, Math.max(left, BREATH));
        return;
      }
      startTransition(() => {
        setOpened((now) =>
          now.sessionId === sessionId && now.first === first
            ? { ...now, first: next, rested: true }
            : now,
        );
      });
    };
    timer = window.setTimeout(join, rested ? BREATH : ENTRANCE);
    return () => {
      window.clearTimeout(timer);
    };
  }, [earlier, sessionId, first, next, rested]);

  const shown = useMemo(
    () => (start > 0 ? rows.slice(start) : rows),
    [rows, start],
  );
  return { shown, earlier, showEarlier };
}
