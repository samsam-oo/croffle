import { useCallback, useMemo, useRef, useState } from "react";

import type { ChatEvent } from "../connection";
import { bottomGap } from "./followEnd";
import type { ChatHistoryWindow } from "./useChatHistory";
import {
  EDGE,
  nearStart,
  runwayHeight,
  scrollRange,
  type LogPages,
} from "./useMessageLog";

/**
 * Loads the pages of a bot chat's history as its log needs them: enough to
 * fill the view, then the next one in the direction the reader scrolls, or
 * one page for a button.
 */
export function useLogPages({
  history,
  joining,
  waiting,
}: {
  readonly history: ChatHistoryWindow;
  /** Loaded rows are still to show, before any page. */
  readonly joining: boolean;
  /** For the message a link asked for: no page meanwhile. */
  readonly waiting: boolean;
}): {
  /** What the log plugs in. */
  readonly pages: LogPages;
  /**
   * The loaded messages do not fill the view, and no page came for it. A
   * folded page can add no height at all, even at the end of the runway.
   */
  readonly stalled: boolean;
  /** Loads one page only; scrolling can keep going in that direction. */
  readonly step: (direction: "older" | "newer") => void;
  /** Asks again for the page that did not load. */
  readonly retry: (direction: "older" | "newer") => void;
} {
  // Filling space never moves the window away from its latest messages.
  const heading = useRef<"fill" | "older" | "newer" | null>("fill");
  const [stalled, setStalled] = useState(false);
  // The events shown when more was last asked for: one view asks only once.
  const asked = useRef<readonly ChatEvent[] | null>(null);
  // Live appends may replace the array without advancing its older edge.
  const askedOlder = useRef<bigint | null | undefined>(undefined);
  const head = history.olderCursor;
  // A correction alone must not ask again, even when a page adds no height.
  const armed = useRef({ older: true, newer: true });
  const { newer, older, loading } = history;

  const reset = useCallback(() => {
    heading.current = "fill";
    asked.current = null;
    askedOlder.current = undefined;
    armed.current = { older: true, newer: true };
  }, []);
  const resumed = useCallback(() => {
    heading.current = "fill";
  }, []);
  const landed = useCallback(
    (element: HTMLElement, runway: HTMLElement | null) => {
      armed.current = { older: true, newer: true };
      // A view that ends with the loaded messages fills from below.
      heading.current =
        newer &&
        bottomGap(element) < EDGE &&
        (!older || !nearStart(element, runway))
          ? "newer"
          : "fill";
    },
    [newer, older],
  );

  // A small page can leave the reader at the same edge. Keep going only
  // that way. On reaching the live tail, only a fill is safe: a whole window
  // of events can take as little as one folded line.
  const pageAtEdge = useCallback(
    (element: HTMLElement, runway: HTMLElement | null) => {
      if (
        joining ||
        waiting ||
        history.loading !== null ||
        (asked.current === history.events &&
          (heading.current !== "older" || askedOlder.current === head))
      ) {
        return;
      }
      if (!history.newer && heading.current === "newer") {
        heading.current = "fill";
      }
      // While both edges stay in reach, one scroll gets one page. A folded
      // page may not move either edge at all. The buttons can step again;
      // at the live end a fill can still use any space left in the window.
      if (
        heading.current !== null &&
        heading.current !== "fill" &&
        !armed.current[heading.current] &&
        scrollRange(element, runwayHeight(runway)) < EDGE
      ) {
        heading.current = history.newer ? null : "fill";
      }
      const direction = heading.current;
      if (direction === "newer") {
        if (history.failed !== "newer" && bottomGap(element) < EDGE) {
          asked.current = history.events;
          armed.current.newer = false;
          history.loadNewer();
        }
      } else if (
        direction !== null &&
        history.older &&
        history.failed !== "older" &&
        (direction === "fill" ||
          (armed.current.older && askedOlder.current !== head)) &&
        nearStart(element, runway, direction === "older")
      ) {
        if (direction === "fill") {
          if (!history.full) {
            asked.current = history.events;
            history.loadOlder("fill");
          }
        } else {
          asked.current = history.events;
          askedOlder.current = head;
          armed.current.older = false;
          history.loadOlder();
        }
      }
    },
    [history, joining, waiting, head],
  );

  const settled = useCallback(
    (element: HTMLElement, runway: HTMLElement | null) => {
      setStalled(
        !joining &&
          loading === null &&
          element.scrollTop < runwayHeight(runway),
      );
      pageAtEdge(element, runway);
    },
    [joining, loading, pageAtEdge],
  );

  const pages = useMemo<LogPages>(
    () => ({
      newer,
      reset,
      resumed,
      landed,
      settled,
      latest: () => {
        reset();
        if (newer) {
          history.jumpToLatest();
        }
      },
      scrolled: (element, runway, { moved, short, following }) => {
        const gap = bottomGap(element);
        if (stalled && element.scrollTop >= runwayHeight(runway)) {
          setStalled(false);
        }
        if (short && moved > 0) {
          armed.current.older = true;
        }
        if (gap >= EDGE || moved < 0) {
          armed.current.newer = true;
        }
        if (joining) {
          return;
        }
        // Remember a reversal even during a request. Its result may
        // leave both ends in reach, without another scroll event.
        if (
          moved < 0 &&
          !following &&
          history.older &&
          history.failed !== "older" &&
          (!short || armed.current.older) &&
          nearStart(element, runway, true)
        ) {
          // On a long log, more upward movement after the page came
          // in is enough. Never require a trip back down to rearm.
          if (!short) {
            armed.current.older =
              history.loading !== "older" && askedOlder.current !== head;
          }
          heading.current = "older";
        } else if (moved > 0 && gap < EDGE && armed.current.newer) {
          heading.current = "newer";
        } else {
          return;
        }
        pageAtEdge(element, runway);
      },
    }),
    [
      newer,
      reset,
      resumed,
      landed,
      settled,
      history,
      stalled,
      joining,
      pageAtEdge,
      head,
    ],
  );

  return {
    pages,
    stalled,
    step: (direction) => {
      heading.current = null;
      armed.current = { older: true, newer: true };
      asked.current = history.events;
      if (direction === "older") {
        askedOlder.current = head;
        history.loadOlder();
      } else {
        history.loadNewer();
      }
    },
    retry: (direction) => {
      asked.current = history.events;
      if (direction === "newer") {
        history.loadNewer();
      } else if (heading.current === "fill" && !history.full) {
        history.loadOlder("fill");
      } else {
        askedOlder.current = head;
        history.loadOlder();
      }
    },
  };
}
