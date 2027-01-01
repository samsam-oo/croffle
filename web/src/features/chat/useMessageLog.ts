import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
  type UIEvent,
} from "react";

import { focusQuietly, highlightOnce } from "../../ui";
import {
  anchorShift,
  captureAnchors,
  restoreAnchors,
  type Anchor,
} from "./anchor";
import {
  bottomGap,
  EndFollower,
  endOf,
  nearEnd,
  pendingScroll,
  reducedMotion,
} from "./followEnd";

/** Distance from an end of the log for filling, paging down and short logs. */
export const EDGE = 160;

/**
 * How long after a reply ends its last words may still be flowing in, with
 * what shows below them, in milliseconds.
 */
const TRAIL = 1000;

/** What an open question at the end of a log goes by among its keys. */
const ASK = "ask:";

/** The key of the open question `id` among those of the log's entries. */
export function askKey(id: string): string {
  return `${ASK}${id}`;
}

/** Whether the log ends with open questions. */
function asks(keys: readonly string[]): boolean {
  return keys.at(-1)?.startsWith(ASK) === true;
}

/**
 * Pixels between the bottom of the view and the latest there is to read: the
 * first open question, however long its card, or else the end of the log.
 * Not positive while that question is in view, which nothing may cover.
 */
function latestGap(element: HTMLElement): number {
  const ask = element.querySelector('[data-slot="ask"]');
  return ask === null
    ? bottomGap(element)
    : ask.getBoundingClientRect().top -
        element.getBoundingClientRect().top -
        element.clientHeight;
}

/** The room over a question gone to, for the way back to what is before it. */
const ASK_ROOM = 36;
/** How far off a question may stand and still count as gone to. */
const ASK_SLACK = 48;

/**
 * Where the reader is with the first open question: `ahead`, what the bot said
 * before it is in view and the card goes on below; `within`, the card is, and
 * that is out of view above; null with all in view, or nothing to tell.
 */
export type AskPlace = "ahead" | "within" | null;

/** The first open question of the log, where questions show. */
function askOf(scroller: HTMLElement): Element | null {
  return scroller.querySelector('[data-slot="ask"]');
}

/**
 * What the bot said right before the question `ask`, which the card must not
 * push out of view; null where that is the user's own message, or nothing.
 */
function beforeAsk(ask: Element): Element | null {
  let at = ask.previousElementSibling;
  while (at !== null) {
    if (at.hasAttribute("data-mine")) return null;
    if (
      at.querySelector('[data-slot="bubble"], [data-slot="message-images"]') !==
      null
    ) {
      return at;
    }
    at = at.previousElementSibling;
  }
  return null;
}

function askPlace(scroller: HTMLElement, keys: readonly string[]): AskPlace {
  const ask = asks(keys) ? askOf(scroller) : null;
  if (ask === null) return null;
  const before = beforeAsk(ask);
  const card = ask.getBoundingClientRect();
  const start = scroller.getBoundingClientRect().top;
  const end = start + scroller.clientHeight;
  const head = start + covered(scroller);
  const said = before?.getBoundingClientRect().top ?? card.top;
  if (card.top > head + ASK_ROOM + ASK_SLACK) {
    // A reader farther up has the way to the latest messages.
    return card.bottom > end + ASK_SLACK && said < end ? "ahead" : null;
  }
  return said < Math.min(head, card.top) ? "within" : null;
}

/** The runway is room to scroll, not loaded history. */
export function runwayHeight(runway: HTMLElement | null): number {
  return runway?.getBoundingClientRect().height ?? 0;
}

/** How much real content could scroll without paging buttons sharing the pane. */
export function scrollRange(element: HTMLElement, runway: number): number {
  const pane = element.parentElement?.clientHeight ?? 0;
  const content = Math.ceil(element.scrollHeight - runway);
  return content - Math.max(element.clientHeight, pane);
}

/** Look ahead only as the reader scrolls up, not on opening or filling. */
export function nearStart(
  element: HTMLElement,
  runway: HTMLElement | null,
  scrolling = false,
): boolean {
  const edge =
    scrolling && runway !== null
      ? Math.max(EDGE, Math.min(1200, 2 * element.clientHeight))
      : EDGE;
  return element.scrollTop - runwayHeight(runway) < edge;
}

/** How much of the view's top lies under the chat's header, in pixels. */
function covered(scroller: HTMLElement): number {
  return Number.parseFloat(getComputedStyle(scroller).scrollPaddingTop) || 0;
}

/**
 * Scrolls `entry` to the middle of the view below the header, or to its start
 * when taller than that.
 */
function center(scroller: HTMLElement, entry: Element) {
  const { top, height } = entry.getBoundingClientRect();
  const start =
    covered(scroller) +
    (entry === askOf(scroller) && beforeAsk(entry) !== null ? ASK_ROOM : 0);
  scroller.scrollTop +=
    top -
    scroller.getBoundingClientRect().top -
    start -
    Math.max(0, (scroller.clientHeight - start - height) / 2);
}

/** How the reader moved the log. */
export interface LogScroll {
  /** By how many pixels, down is positive; 0 for a position set here. */
  readonly moved: number;
  readonly short: boolean;
  readonly following: boolean;
}

/** What a log whose messages load in pages plugs in (see useLogPages). */
export interface LogPages {
  /** The loaded messages end before the latest ones. */
  readonly newer: boolean;
  /** Another chat opened. */
  readonly reset: () => void;
  /** The log went to the message asked for. */
  readonly landed: (element: HTMLElement, runway: HTMLElement | null) => void;
  /** The latest messages took their place, to be followed. */
  readonly resumed: () => void;
  /** Asked back to the latest messages: loads them where they are not. */
  readonly latest: () => void;
  /** What there is now is laid out, so more may have room. */
  readonly settled: (element: HTMLElement, runway: HTMLElement | null) => void;
  readonly scrolled: (
    element: HTMLElement,
    runway: HTMLElement | null,
    scroll: LogScroll,
  ) => void;
}

/** What MessageLog.tsx draws the log with, and what a chat does with it. */
export interface MessageLogView {
  readonly scroller: RefObject<HTMLDivElement | null>;
  readonly runway: RefObject<HTMLDivElement | null>;
  readonly content: RefObject<HTMLDivElement | null>;
  /** Its children are the entries, one for each key. */
  readonly list: RefObject<HTMLOListElement | null>;
  readonly onScroll: (event: UIEvent<HTMLDivElement>) => void;
  /** All there is fits the view, or nearly. */
  readonly short: boolean;
  /** Loaded rows are still to join above. */
  readonly joining: boolean;
  /** The latest messages are out of view, and the reader is not on the way. */
  readonly away: boolean;
  readonly jumpToLatest: () => void;
  readonly ask: AskPlace;
  /** Goes to the open question, and the focus with it. */
  readonly goToAsk: () => void;
  /** Goes back to the start of what the bot said before it. */
  readonly goBeforeAsk: () => void;
  /** The ref of a message just sent from here: the thread sets off for it. */
  readonly onSendMount: (entry: HTMLLIElement | null) => void;
  /** Lets go of the message a link opened, kept in the middle until then. */
  readonly release: () => void;
  /** Lets go of the message a link asked for before it was there. */
  readonly giveUp: () => void;
  /** For a control that goes away: the log keeps the keyboard's place. Stable. */
  readonly focus: () => void;
}

/**
 * The scrolling of a chat's log, of every kind of chat. It opens at its end
 * and follows it as messages come in, a message grows, or the view gets
 * smaller, for as long as the reader is there; a reader elsewhere stays at
 * what they read, whatever comes or goes around it. A question at the end never
 * moves what the bot said before it out of view. The message asked for
 * (`goal`) is gone to once. The view of it is in MessageLog.tsx.
 */
export function useMessageLog({
  chat,
  keys,
  blank,
  pin,
  goal,
  linkedKey,
  writing = false,
  glides = false,
  joining,
  showEarlier,
  pages,
}: {
  /** The chat shown: another one opens at its end. */
  readonly chat: bigint | string;
  /** One per entry of the list, the same array while they are the same. */
  readonly keys: readonly string[];
  /** The list does not show, as there is nothing for it. */
  readonly blank: boolean;
  /** There is an end to follow. */
  readonly pin: boolean;
  /** The message a link asks for, as the address has it. */
  readonly goal: bigint | string | null;
  /** Its key once it is there, until it is no longer marked. */
  readonly linkedKey: string | null;
  /** A reply is being written in sight. */
  readonly writing?: boolean;
  /**
   * Each message that comes in moves the thread up to it. Without it only
   * those sent from here do, and what comes while a reply is written.
   */
  readonly glides?: boolean;
  /** Loaded rows are still to join above (see useLatestRows). */
  readonly joining: boolean;
  readonly showEarlier: () => void;
  readonly pages?: LogPages | undefined;
}): MessageLogView {
  const scroller = useRef<HTMLDivElement>(null);
  const runway = useRef<HTMLDivElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLOListElement>(null);
  const latestSend = useRef<HTMLLIElement | null>(null);
  const onSendMount = useCallback((entry: HTMLLIElement | null) => {
    if (entry !== null) latestSend.current = entry;
  }, []);
  const following = useRef(true);
  const [follower] = useState(() => new EndFollower());
  // Until when the end moves away bit by bit, as a reply is written; until
  // when what moves it is a send, which also changes the message field; and
  // whether this chat's end was reached before, so nothing moves on opening.
  const flowing = useRef(0);
  const sending = useRef(0);
  const settled = useRef(false);
  // The entries at the top of the view, kept in place when others come or go.
  const anchors = useRef<readonly Anchor[]>([]);
  const anchorRemainder = useRef(0);
  const shownKeys = useRef<readonly string[]>([]);
  const lastTop = useRef(0);
  // Where its end was then. A reader near that is to see what came in since,
  // however tall it is.
  const lastEnd = useRef(0);
  // The view's size as last followed or corrected; null before the first time.
  const fitted = useRef<{
    readonly width: number;
    readonly height: number;
  } | null>(null);
  const [short, setShort] = useState(false);
  // Asked back to the latest messages, which may still have to load.
  const jumping = useRef(false);
  // The message the address names, and whether the log has yet to go to it.
  const named = useRef<bigint | string | null>(null);
  const landing = useRef(false);
  // That message once gone to, kept in the middle while the layout around it
  // settles, until the reader scrolls or its mark goes; with the heights it
  // was centered at, which tell a scroll by the reader from one by layout.
  const centered = useRef<{
    readonly key: string;
    readonly view: number;
    readonly content: number;
  } | null>(null);
  // The question that came last while the end was followed, by its key, until
  // the reader moves: what is before it may still be growing into view.
  const asked = useRef<string | null>(null);
  const [ask, setAsk] = useState<AskPlace>(null);
  const [awayFrom, setAwayFrom] = useState<bigint | string | null>(null);
  const away = awayFrom === chat;
  const newer = pages?.newer ?? false;
  const reset = pages?.reset;
  const landed = pages?.landed;
  const resumed = pages?.resumed;
  const laidOut = pages?.settled;
  const pinned = useRef(pin);

  useEffect(() => {
    pinned.current = pin;
  }, [pin]);

  // Behind a message sent and a reply being written, the thread glides to its
  // end. What was read stays put first, so rows that came or went above never
  // add to the way there, and rows that a thread shorter than the view pushed
  // up do.
  const followEnd = useCallback(
    (
      element: HTMLElement,
      shown: readonly string[],
      { smooth = true, pushed = false, arrived = false } = {},
    ) => {
      const now = performance.now();
      const view = fitted.current;
      const soft =
        smooth &&
        settled.current &&
        (arrived ||
          follower.running ||
          now < flowing.current ||
          now < sending.current) &&
        view?.width === element.clientWidth &&
        (view.height === element.clientHeight || now < sending.current);
      const rows = list.current;
      const shift =
        rows !== null && (soft || follower.running)
          ? anchorShift(element, rows.children, shown, anchors.current)
          : 0;
      settled.current = true;
      follower.follow(element, rows, soft, { shift, pushed });
    },
    [follower],
  );

  /** `followEnd`, but no further than where what is before a question starts. */
  const followAsk = useCallback(
    (
      element: HTMLElement,
      shown: readonly string[],
      options?: Parameters<typeof followEnd>[2],
    ) => {
      const key = asked.current;
      const card =
        key === null
          ? null
          : (list.current?.children.item(shown.indexOf(key)) ?? null);
      if (card === null) asked.current = null;
      followEnd(
        element,
        shown,
        card === null ? options : { ...options, smooth: false },
      );
      if (card === null) return;
      const above =
        (beforeAsk(card) ?? card).getBoundingClientRect().top -
        element.getBoundingClientRect().top -
        covered(element);
      if (above < 0) {
        element.scrollTop += above;
        following.current = nearEnd(element);
        // From here on the entries in view stay put by themselves.
        if (!following.current) asked.current = null;
      }
    },
    [followEnd],
  );

  // Tells whether the reader is at the end, from how far the log `moved` since
  // it was last looked at, and returns how much of that was their doing. If it
  // `changed` its size meanwhile, a moment of being shorter may have taken it
  // up, which WebKit lets show between two frames and even within a commit:
  // that was no reader, unless there was an input to go up.
  const heed = useCallback(
    (element: HTMLElement, moved: number, changed: boolean): number => {
      if (moved < 0 && changed && following.current && !follower.leaving) {
        return 0;
      }
      follower.giveWay(moved);
      const gap = lastEnd.current - lastTop.current - moved;
      following.current =
        !follower.turned &&
        !newer &&
        centered.current === null &&
        (nearEnd(element, gap) || (moved === 0 && following.current));
      return moved;
    },
    [follower, newer],
  );

  const focus = useCallback(() => {
    scroller.current?.focus({ preventScroll: true });
  }, []);

  const jumpToLatest = () => {
    centered.current = null;
    asked.current = null;
    setAwayFrom(null);
    pages?.latest();
    const element = scroller.current;
    if (newer) {
      // Followed once the latest messages take their place.
      jumping.current = true;
    } else if (element !== null) {
      following.current = true;
      settled.current = true;
      follower.follow(element, list.current, true);
      lastTop.current = element.scrollTop;
      lastEnd.current = endOf(element);
    }
  };

  /** Brings `entry` under the header, with `room` left over it. */
  const goTo = (entry: Element, room: number) => {
    const element = scroller.current;
    if (element === null) return;
    centered.current = null;
    asked.current = null;
    element.scrollTo({
      top:
        element.scrollTop +
        entry.getBoundingClientRect().top -
        element.getBoundingClientRect().top -
        covered(element) -
        room,
      behavior: reducedMotion() ? "auto" : "smooth",
    });
  };
  const goToAsk = () => {
    const card = scroller.current === null ? null : askOf(scroller.current);
    if (card === null) return;
    goTo(card, beforeAsk(card) === null ? 0 : ASK_ROOM);
    // The button goes away; the keyboard goes on from the question.
    focusQuietly(card.querySelector<HTMLElement>('article[tabindex="-1"]'));
  };
  const goBeforeAsk = () => {
    const card = scroller.current === null ? null : askOf(scroller.current);
    const before = card === null ? null : beforeAsk(card);
    if (before !== null) goTo(before, 0);
    focus();
  };

  // Another chat opens at its latest message.
  useLayoutEffect(() => {
    named.current = null;
    asked.current = null;
    landing.current = false;
    centered.current = null;
    following.current = true;
    anchors.current = [];
    anchorRemainder.current = 0;
    lastTop.current = scroller.current?.scrollTop ?? 0;
    lastEnd.current = scroller.current === null ? 0 : endOf(scroller.current);
    jumping.current = false;
    flowing.current = 0;
    sending.current = 0;
    settled.current = false;
    reset?.();
    return () => {
      follower.reset();
    };
  }, [chat, follower, reset]);

  // Who turned back a little from a reply that is over by now, and is still
  // near the end, follows what comes next.
  const forgetTurn = useCallback(() => {
    if (performance.now() >= flowing.current) {
      follower.forget();
    }
  }, [follower]);

  useLayoutEffect(() => {
    if (!writing) {
      return;
    }
    forgetTurn();
    flowing.current = Infinity;
    follower.setWriting(true);
    return () => {
      flowing.current = performance.now() + TRAIL;
      follower.setWriting(false);
    };
  }, [chat, writing, follower, forgetTurn]);

  // Another message named in the address is gone to once it shows; the chat
  // named without one, as when picked in the list or on Back, opens at its
  // latest message again. "Jump to latest" is already on its way there.
  useLayoutEffect(() => {
    if (named.current !== goal) {
      named.current = goal;
      landing.current = goal !== null;
      if (goal === null && !following.current && !jumping.current) {
        jumpToLatest();
      }
    }
  });

  // Goes to the message a link asked for, once. Else follows the end at the
  // latest message; anywhere else, the entries in view stay put while pages
  // come in above or below and old ones go.
  useLayoutEffect(() => {
    const element = scroller.current;
    if (element === null) {
      return;
    }
    const entries = list.current?.children;
    const sent = latestSend.current;
    latestSend.current = null;
    if (sent !== null) {
      sending.current = performance.now() + TRAIL;
      asked.current = null;
    }
    if (linkedKey === null) {
      centered.current = null;
    }
    if (landing.current && linkedKey !== null && entries !== undefined) {
      const entry = entries.item(keys.indexOf(linkedKey));
      if (entry !== null) {
        follower.reset();
        landing.current = false;
        jumping.current = false;
        following.current = false;
        anchorRemainder.current = 0;
        center(element, entry);
        centered.current = {
          key: linkedKey,
          view: element.clientHeight,
          content: element.scrollHeight,
        };
        landed?.(element, runway.current);
        setAwayFrom(latestGap(element) > EDGE ? chat : null);
        setAsk(askPlace(element, keys));
        lastTop.current = element.scrollTop;
        lastEnd.current = endOf(element);
        shownKeys.current = keys;
        anchors.current = captureAnchors(element, entries, keys);
        // The keyboard goes on from the message, unless it is in use
        // elsewhere, such as in a dialog. The pane around the log, or its
        // Back button, only has the focus because the page just opened.
        const active = document.activeElement;
        const target = entry.querySelector<HTMLElement>(
          '[aria-current], article[tabindex="-1"]',
        );
        if (
          active === null ||
          active.contains(element) ||
          element.contains(active) ||
          (active.matches("[data-quiet-focus]") &&
            active.closest("main")?.contains(element) === true)
        ) {
          focusQuietly(target);
        }
        // A message marks itself; a question or an approval does not.
        if (target !== null && !target.hasAttribute("aria-current")) {
          highlightOnce(target);
        }
        return;
      }
    }
    forgetTurn();
    let pending = heed(element, pendingScroll(element, lastTop.current), true);
    if (jumping.current && !newer && centered.current === null) {
      jumping.current = false;
      resumed?.();
      following.current = true;
      settled.current = false;
    }
    if (following.current && pin) {
      pending = 0;
      anchorRemainder.current = 0;
      asked.current =
        keys.find(
          (key) => key.startsWith(ASK) && !shownKeys.current.includes(key),
        ) ?? asked.current;
      followAsk(element, keys, {
        pushed: sent !== null,
        arrived: glides && keys.at(-1) !== shownKeys.current.at(-1),
      });
    } else if (entries !== undefined) {
      anchorRemainder.current = restoreAnchors(
        element,
        entries,
        keys,
        anchors.current,
        anchorRemainder.current,
      );
      // Paged back to the latest message while at the end: follow again.
      if (!newer && !follower.turned && nearEnd(element)) {
        following.current = true;
      }
    }
    if (following.current) {
      setAwayFrom(null);
    }
    setAsk(askPlace(element, keys));
    // The next event should see the reader's movement but not our correction.
    lastTop.current = element.scrollTop - pending;
    lastEnd.current = endOf(element);
    shownKeys.current = keys;
    anchors.current =
      entries === undefined ? [] : captureAnchors(element, entries, keys);
  }, [
    follower,
    followAsk,
    forgetTurn,
    heed,
    keys,
    pin,
    newer,
    landed,
    resumed,
    short,
    glides,
    linkedKey,
    goal,
    chat,
  ]);

  useLayoutEffect(() => {
    const element = scroller.current;
    if (element !== null) {
      // With both edges in reach, changing direction to make room for
      // another scroll could just load the page the reader came from.
      const reach = scrollRange(element, runwayHeight(runway.current));
      // What is loaded fills the view before it shows, and before any page.
      if (joining && reach < EDGE) {
        showEarlier();
        return;
      }
      setShort(reach < EDGE);
      laidOut?.(element, runway.current);
    }
  }, [joining, showEarlier, laidOut]);

  // Keeps the latest message, or the one a link just opened, in view when the
  // pane appears or changes size, such as when the message field grows.
  useEffect(() => {
    const element = scroller.current;
    const inside = content.current;
    if (
      element === null ||
      inside === null ||
      typeof ResizeObserver === "undefined"
    ) {
      return;
    }
    // The reader just opened or closed a group of tool calls, or a call in
    // one, or a notice, or used a question's card, which may grow or shrink
    // with it: that is no new message, so the line they used stays in view.
    let toggled = false;
    let frame = 0;
    // The click, also from the keyboard, comes right before the line opens or
    // closes; past the frame after it, a resize is about something else.
    // `toggle` would not do: a group also fires it as leaving the chat closes
    // it.
    const onToggle = (event: MouseEvent) => {
      if (
        event.target instanceof Element &&
        event.target.closest(
          '[data-slot="tool-calls"] summary, [data-slot="notices"] summary, [data-slot="ask"]',
        ) !== null
      ) {
        toggled = true;
        centered.current = null;
        cancelAnimationFrame(frame);
        frame = requestAnimationFrame(() => {
          frame = requestAnimationFrame(() => {
            toggled = false;
          });
        });
      }
    };
    const observer = new ResizeObserver(() => {
      const entries = list.current?.children;
      let pending = pendingScroll(element, lastTop.current);
      if (pending !== 0) {
        centered.current = null;
      }
      pending = heed(element, pending, true);
      const kept = centered.current;
      const entry =
        kept === null
          ? null
          : (entries?.item(shownKeys.current.indexOf(kept.key)) ?? null);
      if (kept !== null && entry !== null) {
        anchorRemainder.current = 0;
        center(element, entry);
        centered.current = {
          key: kept.key,
          view: element.clientHeight,
          content: element.scrollHeight,
        };
        following.current = false;
      } else if (following.current && pinned.current && !toggled) {
        pending = 0;
        anchorRemainder.current = 0;
        followAsk(element, shownKeys.current);
      } else if (entries !== undefined) {
        anchorRemainder.current = restoreAnchors(
          element,
          entries,
          shownKeys.current,
          anchors.current,
          anchorRemainder.current,
        );
      }
      // The end may have moved without a scroll.
      const atEnd = nearEnd(element);
      if (toggled || (kept === null && atEnd && !follower.turned)) {
        following.current = atEnd && !newer;
      }
      setShort(scrollRange(element, runwayHeight(runway.current)) < EDGE);
      setAwayFrom(
        !following.current && latestGap(element) > EDGE ? chat : null,
      );
      setAsk(askPlace(element, shownKeys.current));
      lastTop.current = element.scrollTop - pending;
      lastEnd.current = endOf(element);
      fitted.current = {
        width: element.clientWidth,
        height: element.clientHeight,
      };
      if (entries !== undefined) {
        anchors.current = captureAnchors(element, entries, shownKeys.current);
      }
    });
    inside.addEventListener("click", onToggle);
    observer.observe(element);
    observer.observe(inside);
    // In a thread shorter than the view, only the list itself grows.
    if (!blank && list.current !== null) {
      observer.observe(list.current);
    }
    return () => {
      inside.removeEventListener("click", onToggle);
      cancelAnimationFrame(frame);
      observer.disconnect();
    };
  }, [chat, blank, newer, follower, followAsk, heed]);

  const onScroll = (event: UIEvent<HTMLDivElement>) => {
    const element = event.currentTarget;
    // A view of another size, as when a phone turns or its keyboard
    // opens, was moved by the layout, not the reader: the observer
    // is about to follow the end or put the reading place back.
    if (
      fitted.current !== null &&
      (fitted.current.width !== element.clientWidth ||
        fitted.current.height !== element.clientHeight)
    ) {
      return;
    }
    const moved = pendingScroll(element, lastTop.current);
    // So was a log of another length, while it was followed.
    const changed = endOf(element) !== lastEnd.current;
    // Without a move the event is of a position set here, not the
    // reader's: the log may have grown since, which the observer
    // has yet to follow or correct.
    if (moved !== 0) {
      // With other heights the layout moved it: the observer
      // centers the message a link opened again.
      const kept = centered.current;
      if (
        kept?.view === element.clientHeight &&
        kept.content === element.scrollHeight
      ) {
        centered.current = null;
      }
      if (heed(element, moved, changed) === 0) {
        return;
      }
      asked.current = null;
      const entries = list.current?.children;
      anchorRemainder.current = 0;
      if (entries !== undefined) {
        anchors.current = captureAnchors(element, entries, keys);
      }
    }
    lastTop.current = element.scrollTop;
    const latest = asks(keys) ? latestGap(element) : bottomGap(element);
    const showJump = !following.current && latest > EDGE;
    if (away !== showJump) {
      setAwayFrom(showJump ? chat : null);
    }
    setAsk(askPlace(element, keys));
    pages?.scrolled(element, runway.current, {
      moved,
      short,
      following: following.current,
    });
    // The reader is ahead of the rows still joining.
    if (joining && moved < 0 && nearStart(element, runway.current, true)) {
      showEarlier();
    }
  };

  return {
    scroller,
    runway,
    content,
    list,
    onScroll,
    short,
    joining,
    away,
    jumpToLatest,
    ask,
    goToAsk,
    goBeforeAsk,
    onSendMount,
    release: () => {
      centered.current = null;
    },
    giveUp: () => {
      landing.current = false;
    },
    focus,
  };
}
