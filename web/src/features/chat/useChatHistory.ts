import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import type {
  ChatEvent,
  ChatHistory,
  Engine,
  HistoryPage,
} from "../connection";

import { compactTurn } from "../connection";
import { chatReaction, withChatReactions } from "../connection/chatReactions";
import type { ChatHistories, HeldHistory } from "./histories";
import { messageAt } from "./linked";
import { takenBack } from "./takenBack";
import { buildTimeline } from "./timeline";

/** Ordinary events in the window, apart from reply pieces and tool traffic. */
export const WINDOW = 240;
/** Hard limit including both: room for a turn of 200 calls with screen markers. */
const RAW = 3 * WINDOW;
/** Events of one history page, the engine's limit. */
export const PAGE = 40;
/** Most pages fetched without the reader paging or resuming a search. */
const FURTHER = 20;
/** Most events of a chat kept once it is left, reply pieces included. */
export const KEPT = 80;
/** Most text of a chat kept once it is left, in UTF-16 code units. */
const KEPT_TEXT = 100_000;

/** Event kinds that end an AI turn. */
const TERMINAL: Readonly<Record<string, true>> = {
  assistant: true,
  ai_cancelled: true,
  ai_failed: true,
};
/** Event kinds that carry an open AI turn's reply. */
const PIECES: Readonly<Record<string, true>> = {
  ai_delta: true,
  ai_boundary: true,
  ai_steered: true,
  assistant_part: true,
  ai_fallback: true,
};

/**
 * Event kinds that tell of a change to what was logged before them: messages
 * taken back, or back again. Of their chat the live log holds nothing older.
 */
const REWRITES: Readonly<Record<string, true>> = {
  chat_rewound: true,
  chat_restored: true,
};
/** The first message a `chat_rewound` text names. */
const FIRST = /^[1-9][0-9]{0,18}(?=:)/;

type Direction = "older" | "newer";

interface Request {
  /**
   * `fill` adds earlier events without displacing the latest ones. `latest`
   * does so on the live tail instead of the current window, and `renew` as
   * well, without the reader having asked; `target` loads the window around a
   * message.
   */
  readonly page: Direction | "fill" | "latest" | "renew" | "target";
  readonly cursor: bigint;
  /** Finish just the turn cut off at the head of the initial replay. */
  readonly tool?: bigint;
}

/** The message asked for by its cursor, and how far finding it got. */
interface Seek {
  readonly cursor: bigint;
  /** `done` once the window showed it, or the reader left for the latest. */
  readonly status: "loading" | "failed" | "missing" | "done";
  /** The cursor the message goes by in the window, once found. */
  readonly at?: bigint;
  /** Where looking for it goes on when it was not reached yet. */
  readonly reached?: Search;
}

/** Events loaded while looking for a message, without a gap. */
interface Search {
  /** The logged event asked for. */
  readonly target: ChatEvent;
  /** The cursor its message goes by in `events`; null while not shown. */
  readonly at: bigint | null;
  /** Within both window limits. */
  readonly events: readonly ChatEvent[];
  /** As in `HeldHistory`. */
  readonly from: bigint;
  readonly through: bigint;
  /** Further events exist after `through`. */
  readonly more: boolean;
}

/** What the hook remembers for one session of one log. */
interface State extends HeldHistory {
  /** Consecutive fills, including any pages compacted away in full. */
  readonly fills?: number;
  /** Apart from the live tail: events after `through` are not shown. */
  readonly newer: boolean;
  readonly request: Request | null;
  readonly failed: Direction | null;
  readonly seek: Seek | null;
  /** The latest change of the past (`REWRITES`) it was loaded after, or 0. */
  readonly revision: bigint;
}

/** The window as last rendered, read when a page arrives. */
interface View {
  readonly state: State;
  /** The live log and the start of its tail it was built from. */
  readonly live: readonly ChatEvent[];
  readonly tail: bigint | null;
  /** Every session event the window could show, before trimming. */
  readonly all: readonly ChatEvent[];
  /** `all` holds every session event from this cursor on; null: unknown. */
  readonly floor: bigint | null;
  /** Newest cursor of the live log; `all` is complete up to it unless apart. */
  readonly last: bigint;
  /** The window's events: `all` trimmed to fit. */
  readonly held: readonly ChatEvent[];
  readonly full: boolean;
  /** Cursor the next older page lies before; null when there is none. */
  readonly lower: bigint | null;
  readonly older: boolean;
  readonly events: readonly ChatEvent[];
}

/** The window as last built, for what of it outlives a change of the past. */
class LastView {
  #view: View | null = null;

  /** Keeps `view` in place of the one before. */
  keep(view: View): View {
    this.#view = view;
    return view;
  }

  /** The state after `change`; what is asked for in `state` still is. */
  renew(state: State, change: ChatEvent): State {
    return this.#view === null
      ? initial(
          state.key,
          state.log,
          state.sessionId,
          change.cursor,
          state.seek,
        )
      : renew(this.#view, change);
  }
}

export interface ChatHistoryWindow {
  /**
   * The open session's events, oldest first; at the live tail also, ahead
   * of them, the live markers from `pinned` they leave out.
   */
  readonly events: readonly ChatEvent[];
  /** Older events exist above `events`. */
  readonly older: boolean;
  /** Cursor loadOlder requests before, including events hidden from the rows. */
  readonly olderCursor: bigint | null;
  /** Newer events exist below `events`; false at the live tail. */
  readonly newer: boolean;
  readonly loading: Direction | null;
  readonly failed: Direction | null;
  /** Filling from above would displace events or exceed the page limit. */
  readonly full: boolean;
  /** Loads the page above. A fill keeps only as much of it as fits. */
  readonly loadOlder: (mode?: "fill") => void;
  /** Loads the page below; a no-op while loading or at the live tail. */
  readonly loadNewer: () => void;
  /**
   * Returns to the live tail. When that alone holds few of the session's
   * events, the window stays until the page above it has loaded too.
   */
  readonly jumpToLatest: () => void;
  /**
   * Where the message asked for is: on its way, the window staying as it is
   * until then; not loaded, or not reached yet in a very long reply, see
   * `retryTarget`; or not in this chat. Null once `events` show it, and
   * without one.
   */
  readonly seeking?: "loading" | "failed" | "missing" | null;
  /**
   * The cursor the message asked for goes by in `events`, once found; not
   * always the one asked for, which may be of an event inside a reply that
   * went by it while its start was not loaded.
   */
  readonly target?: bigint | null;
  /** Changes when messages before were taken back, or came back. */
  readonly revision: bigint;
  /**
   * Looks for the message again, from where a very long reply was left; a
   * no-op unless that failed.
   */
  readonly retryTarget?: () => void;
  /** Goes back to the message asked for, wherever paging went since. Stable. */
  readonly seekAgain?: () => void;
}

function initial(
  key: string,
  log: number,
  sessionId: bigint,
  revision: bigint,
  seek: Seek | null = null,
): State {
  return {
    key,
    log,
    sessionId,
    archive: [],
    from: null,
    through: 0n,
    filled: false,
    newer: false,
    request: null,
    failed: null,
    seek,
    revision,
  };
}

/** The latest event of the session that changed what was before it. */
function rewrite(
  live: readonly ChatEvent[],
  sessionId: bigint,
): ChatEvent | null {
  return (
    live.findLast(
      (event) => event.sessionId === sessionId && REWRITES[event.kind] === true,
    ) ?? null
  );
}

/**
 * The state after `change`, which `last` was built before: what that showed
 * and still shows stays until the end of the chat is loaded again. A reply
 * that ran on past the first message that goes stays whole, so that nothing of
 * it seems under way again.
 */
function renew(last: View, change: ChatEvent): State {
  const { state, all, floor } = last;
  const first =
    change.kind === "chat_rewound"
      ? BigInt(FIRST.exec(change.text)?.[0] ?? 0)
      : change.cursor;
  const fresh = initial(
    state.key,
    state.log,
    state.sessionId,
    change.cursor,
    state.seek,
  );
  if (state.newer && all.every(({ cursor }) => cursor < first)) {
    // Older messages, shown without the latest: none of them is changed.
    return { ...state, revision: change.cursor };
  }
  if (state.newer || floor === null) return fresh;
  const { has } = takenBack(all, first);
  return {
    ...fresh,
    archive: all.filter(({ cursor }) => !has(String(cursor))),
    from: floor,
    through: change.cursor - 1n,
    filled: true,
    request: { page: "renew", cursor: change.cursor },
  };
}

/** Looks for the message at `target` instead of the one before, if any. */
function aim(state: State, target: bigint | null): State {
  return {
    ...state,
    request: state.request?.page === "target" ? null : state.request,
    seek: target === null ? null : { cursor: target, status: "loading" },
  };
}

/**
 * Where a session just opened starts: with what was kept of it when it was
 * left, while that is of the same log and no event between it and the live
 * tail was dropped; else with the live tail alone.
 */
function reopen(
  histories: ChatHistories | undefined,
  key: string,
  log: number,
  sessionId: bigint,
  tail: bigint | null,
  revision: bigint,
): State {
  const kept = histories?.get(sessionId);
  return kept?.key === key &&
    kept.log === log &&
    tail !== null &&
    kept.from !== null &&
    kept.from <= tail &&
    kept.through + 1n >= tail &&
    kept.through >= revision
    ? {
        ...kept,
        newer: false,
        request: null,
        failed: null,
        seek: null,
        revision,
      }
    : initial(key, log, sessionId, revision);
}

/** Reply pieces disappear on completion, so do not size pages by them. */
const counts = (event: ChatEvent) => event.kind !== "ai_delta";

/** A folded call, its screen marker or its outcome, not an approval's. */
function toolTraffic(event: ChatEvent): boolean {
  return (
    event.kind === "ai_tool" ||
    event.kind === "ai_screen" ||
    ((event.kind === "result" || event.kind === "error") &&
      event.approvalId === 0n)
  );
}

/** How many of `events` count, up to `limit`. */
function countUpTo(events: readonly ChatEvent[], limit: number): number {
  let count = 0;
  for (const event of events) {
    if (counts(event)) {
      count += 1;
      if (count === limit) {
        break;
      }
    }
  }
  return count;
}

/**
 * How much fits from one end, allowing for `reserve` more ordinary events.
 * A closed list can be hundreds of events on one line. Count them and the
 * transient reply pieces only against the raw limit, in either direction.
 */
function windowSize(
  events: readonly ChatEvent[],
  keep: Direction,
  reserve = 0,
): number {
  const limit = WINDOW - reserve;
  if (events.length <= limit) {
    return events.length;
  }
  const max = Math.min(events.length, RAW - reserve);
  let count = 0;
  for (let at = 0; at < max; at += 1) {
    const event = events[keep === "older" ? at : events.length - 1 - at];
    if (event !== undefined && counts(event) && !toolTraffic(event)) {
      count += 1;
      if (count > limit) {
        return at;
      }
    }
  }
  return max;
}

const windowStart = (events: readonly ChatEvent[]) =>
  events.length - windowSize(events, "newer");

function full(events: readonly ChatEvent[], fills: number): boolean {
  return (
    fills >= FURTHER ||
    events.length >= RAW ||
    windowSize(events, "older", 1) < events.length
  );
}

/**
 * Compacts the turns that completed with `compactTurn`, as in the live log:
 * their `assistant_part` and `assistant` events hold the full text. Stopped
 * or failed turns keep their pieces, and turns other bots run alongside in a
 * group keep theirs until they complete. Repeating it changes nothing, so
 * it runs again whenever held events and a page or the tail are joined.
 */
function compact(events: readonly ChatEvent[]): ChatEvent[] {
  const kept: ChatEvent[] = [];
  for (const event of events) {
    if (event.kind === "assistant") {
      compactTurn(kept, event);
    }
    kept.push(event);
  }
  return kept;
}

const isBoundary = (event: ChatEvent) =>
  event.kind === "ai_started" || TERMINAL[event.kind] === true;

/**
 * Indexes of the starts of the turns still open at the end of the session
 * events `events`, newest first: a group session runs one per answering bot
 * at once.
 */
function openStarts(events: readonly ChatEvent[]): number[] {
  const starts: number[] = [];
  const seen = new Set<bigint>();
  for (let index = events.length - 1; index >= 0; index -= 1) {
    const event = events[index];
    if (event === undefined || !isBoundary(event) || seen.has(event.botId)) {
      continue;
    }
    seen.add(event.botId);
    if (event.kind === "ai_started") {
      starts.push(index);
    }
  }
  return starts;
}

/** Keep live turns whole where possible, never exceeding the raw limit. */
function keepOpenTurn(all: readonly ChatEvent[], cut: number): number {
  if (all.length - cut === RAW) {
    return cut;
  }
  const start = openStarts(all).at(-1);
  return start !== undefined && start < cut
    ? Math.max(start, all.length - RAW)
    : cut;
}

/**
 * Hides the turns of the session events `events` cut off at the front, up to
 * their ends, so no reply shows only its last pieces. A turn starting among
 * the hidden events hides with them, through its end. Nothing is hidden past
 * half the window or half a page, so what comes in at the end never hides
 * more at the front, nor any piece of a turn whose start lies ahead and that
 * is still open, such as one pinned ahead while other bots end theirs.
 */
function dropFront(events: readonly ChatEvent[]): readonly ChatEvent[] {
  // The last event to hide: the latest end of a turn cut off at the front,
  // within the first half.
  const half = countUpTo(events, PAGE) / 2;
  let last = -1;
  let seen = 0;
  // Bots with a start or end in `events`.
  const bounded = new Set<bigint>();
  // Each other bot's first piece: its open turn started ahead of `events`.
  const ahead = new Map<bigint, number>();
  for (const [index, event] of events.entries()) {
    const bot = event.botId;
    seen += counts(event) ? 1 : 0;
    if (isBoundary(event)) {
      if (!bounded.has(bot)) {
        bounded.add(bot);
        ahead.delete(bot);
        if (TERMINAL[event.kind] === true && seen <= half) {
          last = index;
        }
      }
    } else if (
      PIECES[event.kind] === true &&
      !bounded.has(bot) &&
      !ahead.has(bot)
    ) {
      ahead.set(bot, index);
    }
  }
  const limit = Math.min(events.length, ...ahead.values());
  if (last === -1 || last >= limit) {
    return events;
  }
  const running = new Set<bigint>();
  seen = 0;
  for (let index = 0; index < limit; index += 1) {
    const event = events[index];
    if (event === undefined) {
      break;
    }
    seen += counts(event) ? 1 : 0;
    if (seen > half) {
      break;
    }
    if (event.kind === "ai_started") {
      running.add(event.botId);
    } else if (TERMINAL[event.kind] === true) {
      running.delete(event.botId);
    }
    if (index >= last && running.size === 0) {
      return events.slice(index + 1);
    }
  }
  return events;
}

/**
 * The session's live markers that must stay in reach, oldest first: the
 * starts of its turns still open, one per answering bot, and its approval
 * requests still pending, each before cursor `before`; all of them when it
 * is undefined.
 */
function pinned(
  live: readonly ChatEvent[],
  sessionId: bigint,
  before: bigint | undefined,
): ChatEvent[] {
  // Each bot's open turn start, by bot.
  const open = new Map<bigint, ChatEvent>();
  const pending = new Map<bigint, ChatEvent>();
  for (const event of live) {
    if (event.sessionId !== sessionId) {
      continue;
    }
    if (event.kind === "ai_started") {
      open.set(event.botId, event);
    } else if (TERMINAL[event.kind] === true) {
      open.delete(event.botId);
    } else if (event.kind === "approval_requested") {
      pending.set(event.approvalId, event);
    } else if (
      event.kind === "approval_approved" ||
      event.kind === "approval_denied"
    ) {
      pending.delete(event.approvalId);
    }
  }
  return [...pending.values(), ...open.values()]
    .filter((event) => before === undefined || event.cursor < before)
    .sort((a, b) => (a.cursor < b.cursor ? -1 : 1));
}

/** Puts the live markers `events` leave out ahead of them. */
function pin(
  events: readonly ChatEvent[],
  live: readonly ChatEvent[],
  sessionId: bigint,
): readonly ChatEvent[] {
  const markers = pinned(live, sessionId, events[0]?.cursor);
  return markers.length > 0 ? [...markers, ...events] : events;
}

/**
 * Hides the turns cut off at the end, likewise: from the earliest start of
 * one in the second half on.
 */
function dropEnd(events: readonly ChatEvent[]): readonly ChatEvent[] {
  let cut = -1;
  for (const start of openStarts(events)) {
    if (start * 2 < events.length) {
      break;
    }
    cut = start;
  }
  return cut === -1 ? events : events.slice(0, cut);
}

const IMPORT_PARTS: Readonly<Record<string, true>> = {
  import_user_part: true,
  import_assistant_part: true,
};

/**
 * With older events offscreen, the first imported message may be missing
 * any number of chunks, even when only its final event is here. Hold it
 * back until we have the preceding event or the start of this session.
 */
function leadingImport(events: readonly ChatEvent[]): number {
  for (const [index, event] of events.entries()) {
    if (IMPORT_PARTS[event.kind] !== true) {
      return event.kind === "import_user" || event.kind === "import_assistant"
        ? index + 1
        : 0;
    }
  }
  return events.length;
}

function build(
  state: State,
  live: readonly ChatEvent[],
  tail: bigint | null,
  paged: boolean,
): View {
  const newest = live.at(-1)?.cursor ?? 0n;
  // Nothing may have come since what the history alone has.
  const last = tail !== null && tail > newest ? tail - 1n : newest;
  if (!paged) {
    const own = live.filter((event) => event.sessionId === state.sessionId);
    return {
      state,
      live,
      tail: null,
      all: own,
      floor: null,
      last,
      held: own,
      full: false,
      lower: null,
      older: false,
      events: own,
    };
  }
  // Older events ahead of the tail, such as the start of a turn still open,
  // are not contiguous with it; history serves them in place, and until then
  // `pin` shows those still open or pending ahead of the window.
  const since = tail ?? 0n;
  const own = live.filter(
    (event) => event.sessionId === state.sessionId && event.cursor >= since,
  );
  let all: readonly ChatEvent[] = own;
  let floor: bigint | null = tail;
  if (state.newer) {
    all = state.archive;
    floor = state.from;
  } else if (
    state.from !== null &&
    (tail === null || state.through + 1n >= tail)
  ) {
    // A held archive joins the tail while no event between them was dropped.
    const through = state.through;
    all = compact([
      ...state.archive,
      ...own.filter((event) => event.cursor > through),
    ]);
    floor = state.from;
  }
  const start = state.newer ? 0 : windowStart(all);
  const cut = start > 0 ? keepOpenTurn(all, start) : 0;
  const held = cut > 0 ? all.slice(cut) : all;
  const lower = cut > 0 ? (held[0]?.cursor ?? floor) : floor;
  const older = lower !== null && lower > 0n && held[0]?.kind !== "session";
  // While the message asked for is held, no turn is hidden: what it shows by
  // may lie among the events of other bots' turns cut off at either end.
  const target = state.seek?.at;
  const whole =
    target !== undefined && held.some((event) => event.cursor === target);
  const hidden = older ? leadingImport(held) : 0;
  let events = hidden > 0 ? held.slice(hidden) : held;
  if (older && !whole) {
    events = dropFront(events);
  }
  // Apart from the live tail the window shows only what it holds; one
  // reaching the start already holds every marker.
  if (state.newer) {
    events = whole ? events : dropEnd(events);
  } else if (older) {
    events = pin(events, live, state.sessionId);
  }
  return {
    state,
    live,
    tail,
    all,
    floor,
    last,
    held,
    full: full(held, state.fills ?? 0),
    lower,
    older,
    events,
  };
}

/**
 * A tool in the turn cut off above the window. Even a start at the very
 * first cursor lacks the question above it. Look in the contiguous span,
 * not among the live markers pinned ahead of it or only the rows shown.
 */
function leadingTool(events: readonly ChatEvent[]): bigint | undefined {
  for (const [index, event] of events.entries()) {
    if (toolTraffic(event)) {
      return event.cursor;
    }
    if (
      event.kind === "user" ||
      TERMINAL[event.kind] === true ||
      (event.kind === "ai_started" && index > 0)
    ) {
      break;
    }
  }
  return undefined;
}

/** A partial list needs its context even if, say, an image fills the pane. */
function sparse(view: View): boolean {
  return (
    view.older &&
    !view.full &&
    (countUpTo(view.held, PAGE) < PAGE ||
      leadingImport(view.held) === view.held.length ||
      leadingTool(view.held) !== undefined)
  );
}

/**
 * The view's state holding all that its window at the live tail holds, so
 * that none of it goes when the live log drops its oldest events.
 */
function hold(view: View): State {
  const { state, held, last, lower } = view;
  return state.newer || lower === null
    ? state
    : {
        ...state,
        archive: held,
        from: lower,
        through: last > state.through ? last : state.through,
      };
}

/** Asks for the page above the window, whose end at `cursor` stays held. */
function askOlder(view: View, cursor: bigint, page: "older" | "fill"): State {
  return {
    ...hold(view),
    request: { page, cursor },
    failed: null,
  };
}

/** The cursor an `ai_steered` text names: the message the turn took in. */
const TAKEN_IN = /^[1-9][0-9]{0,18}(?=:)/;

/** The message that `event` says its turn took in, by its cursor, or null. */
function takenIn(event: ChatEvent): bigint | null {
  const named =
    event.kind === "ai_steered" ? TAKEN_IN.exec(event.text)?.[0] : undefined;
  return named === undefined ? null : BigInt(named);
}

/**
 * The cursor by which `events` show the message that the logged event
 * `target` names, or null while they do not. `target` itself may be a reply
 * piece compacted away, or lie before `events` when nothing its turn said
 * since does: its message is then the first of that turn. In a window
 * `apart` from the live tail an open reply without words does not show.
 */
function locate(
  events: readonly ChatEvent[],
  target: ChatEvent,
  apart: boolean,
): bigint | null {
  // An entry of a friend or group chat stands for itself.
  if (target.post !== undefined) return target.cursor;
  const items = buildTimeline(events, target.sessionId);
  const passed = (events[0]?.cursor ?? 0n) > target.cursor;
  const message = passed
    ? items.find(
        (item) =>
          item.type === "reply" &&
          item.botId === target.botId &&
          item.turn === 0n,
      )
    : messageAt(
        items,
        events.some((event) => event.cursor === target.cursor)
          ? events
          : [...events, target],
        target.cursor,
      );
  if (
    message === undefined ||
    message === null ||
    (apart &&
      message.type === "reply" &&
      message.state === "streaming" &&
      message.text.trim() === "" &&
      message.fallbacks.length === 0)
  ) {
    return null;
  }
  const at = BigInt(message.key);
  // The words after a message taken in part from those before it only where
  // that message is loaded.
  const taken = passed || at === target.cursor ? null : takenIn(target);
  return taken === null || events.some((event) => event.cursor === taken)
    ? at
    : null;
}

/** Whether `event` is of an AI turn that `events` do not show the end of. */
function unfinished(events: readonly ChatEvent[], event: ChatEvent): boolean {
  return (
    (event.kind === "ai_started" || PIECES[event.kind] === true) &&
    !events.some(
      (other) =>
        other.cursor > event.cursor &&
        other.botId === event.botId &&
        isBoundary(other),
    )
  );
}

type Load = (page: HistoryPage) => Promise<ChatHistory>;

/** The cursor from which on the events after a page's start are held. */
function startOf(page: ChatHistory): bigint {
  return page.more ? (page.events[0]?.cursor ?? 0n) : 0n;
}

/**
 * Loads the page above the event at `cursor` and the one from it on; null
 * when the session has no such event.
 */
async function startSearch(load: Load, cursor: bigint): Promise<Search | null> {
  const [above, below] = await Promise.all([
    load({ before: cursor }),
    load({ after: cursor - 1n }),
  ]);
  const target = below.events[0];
  return target?.cursor === cursor
    ? {
        target,
        at: null,
        events: compact([...above.events, ...below.events]),
        from: startOf(above),
        through: below.events.at(-1)?.cursor ?? cursor,
        more: below.more,
      }
    : null;
}

/**
 * Goes on from `search` until its events show the message, `FURTHER` pages
 * at most and while `wanted`; `at` stays null when they do not yet. A reply
 * shows where its first words come, which may be many tool calls after the
 * event it goes by: the window slides down its turn, never past the turn's
 * end. One that took a message in shows below that message, which may lie
 * many pieces above; where that is out of reach, the window starts at the
 * words after it. Null when the event names no message shown.
 */
async function continueSearch(
  load: Load,
  search: Search,
  wanted: () => boolean,
): Promise<Search | null> {
  const { target } = search;
  const taken = takenIn(target);
  let { events, from, through, more } = search;
  for (let left = FURTHER; ; left -= 1) {
    const at = locate(events, target, more);
    if (at !== null) {
      return { target, at, events, from, through, more };
    }
    if (taken !== null && taken < from && from < target.cursor) {
      if (left <= 0 || windowSize(events, "older", PAGE) < events.length) {
        events = events.filter((event) => event.cursor >= target.cursor);
        from = target.cursor;
      } else {
        const page = await load({ before: from });
        events = compact([...page.events, ...events]);
        from = startOf(page);
      }
    } else if (!more || !unfinished(events, target)) {
      return null;
    } else if (left <= 0 || !wanted()) {
      return { target, at, events, from, through, more };
    } else {
      const page = await load({ after: through });
      events = compact([...events, ...page.events]);
      through = page.events.at(-1)?.cursor ?? through;
      more = page.more;
      const start = windowStart(events);
      if (start > 0) {
        events = events.slice(start);
        from = events[0]?.cursor ?? from;
      }
    }
  }
}

/** Starts looking for the message asked for, unless the window shows it. */
function startSeek(
  view: View,
  seek: Seek,
  online: boolean,
  paged: boolean,
): State {
  const { state, held, tail } = view;
  const event = held.find(
    ({ cursor }, index) =>
      cursor === seek.cursor && (!view.older || index >= leadingImport(held)),
  );
  // Pending approvals older than the live window are pinned in front of
  // it. Opening their historical page instead would disable the decision.
  const at =
    event !== undefined
      ? locate(held, event, state.newer)
      : view.events !== held &&
          view.events.some(
            ({ cursor, kind }) =>
              cursor === seek.cursor && kind === "approval_requested",
          )
        ? seek.cursor
        : null;
  if (at !== null) {
    return { ...state, seek: { ...seek, status: "done", at } };
  }
  if (!paged) {
    return { ...state, seek: { ...seek, status: "missing" } };
  }
  return online && tail !== null
    ? {
        ...state,
        request: { page: "target", cursor: seek.cursor },
        failed: null,
      }
    : state;
}

/**
 * What the state becomes by itself; the same state when nothing is due. It
 * looks for the message asked for first, ahead of any page under way. At the
 * live tail it drops history that no longer joins the tail, loads one page
 * above a sparse one or recovers a cut tool turn, and takes live events in
 * well before the live log drops them, once they outnumber what still
 * joins the two.
 */
function advance(view: View, online: boolean, paged: boolean): State {
  const { state, tail, last, lower } = view;
  const { seek } = state;
  if (seek?.status === "loading" && state.request?.page !== "target") {
    const started = startSeek(view, seek, online, paged);
    if (started !== state) {
      return started;
    }
  }
  if (state.newer || state.request !== null || tail === null) {
    return state;
  }
  if (state.from !== null && state.through + 1n < tail) {
    return initial(state.key, state.log, state.sessionId, state.revision, seek);
  }
  if (
    online &&
    !state.filled &&
    state.failed === null &&
    lower !== null &&
    sparse(view)
  ) {
    return askOlder(view, lower, "fill");
  }
  return state.from !== null &&
    last > state.through &&
    last - state.through > state.through - tail
    ? hold(view)
    : state;
}

/**
 * The end of the window at the live tail, to keep once the chat is left: at
 * most `KEPT` events and `KEPT_TEXT` of text. Null when there is none, or
 * when that would cut a reply still coming in.
 */
function recent(view: View): HeldHistory | null {
  const { state, live, held, lower, last } = view;
  if (state.newer || lower === null || state.request?.page === "renew") {
    return null;
  }
  let text = 0;
  let cut = held.length;
  while (cut > 0 && held.length - cut < KEPT) {
    text += held[cut - 1]?.text.length ?? 0;
    if (text > KEPT_TEXT) {
      break;
    }
    cut -= 1;
  }
  let from = lower;
  if (cut > 0) {
    const first = held[cut];
    if (
      first === undefined ||
      pinned(live, state.sessionId, first.cursor).some(
        (event) => event.kind === "ai_started",
      )
    ) {
      return null;
    }
    from = first.cursor;
  }
  return {
    key: state.key,
    log: state.log,
    sessionId: state.sessionId,
    archive: cut > 0 ? held.slice(cut) : held,
    from,
    through: last > state.through ? last : state.through,
    filled: state.filled && cut === 0 && state.request?.tool === undefined,
  };
}

/**
 * Continue only as far as the start and question of the original turn.
 * The first page of a quiet session may itself be where its tools begin.
 * A page reaching the question can overlap a different tool run; don't
 * follow that one too. Bound the work even if compaction sheds whole pages.
 */
function recoverTurn(
  view: View,
  archive: readonly ChatEvent[],
  from: bigint,
  fills: number,
): Request | null {
  const { state } = view;
  const pending = state.request?.tool;
  if (state.filled && pending === undefined) {
    return null;
  }
  const tool = pending ?? leadingTool(view.held) ?? leadingTool(archive);
  if (
    tool === undefined ||
    archive.some(
      (event, index) =>
        event.cursor < tool &&
        (event.kind === "user" || (index > 0 && isBoundary(event))),
    ) ||
    full(archive, fills)
  ) {
    return null;
  }
  return { page: "fill", cursor: from, tool };
}

/** Only paging up, not filling space above, can displace the newest events. */
function addOlder(
  view: View,
  before: bigint,
  page: ChatHistory,
  fill: boolean,
): State {
  const { state } = view;
  if (view.floor === null || view.floor > before) {
    // The window no longer reaches the page: drop it.
    return { ...state, request: null };
  }
  let archive = compact([
    ...page.events,
    ...view.all.filter((event) => event.cursor >= before),
  ]);
  let through = state.newer
    ? state.through
    : view.last > state.through
      ? view.last
      : state.through;
  let newer = state.newer;
  let from = startOf(page);
  const fills = fill ? (state.fills ?? 0) + 1 : 0;
  if (fill) {
    // Count after joining: live events may have arrived during the request.
    const start = windowStart(archive);
    const cut = newer || start === 0 ? start : keepOpenTurn(archive, start);
    if (cut > 0) {
      archive = archive.slice(cut);
      from = archive[0]?.cursor ?? from;
    }
  } else {
    const end = windowSize(archive, "older");
    if (end < archive.length) {
      archive = archive.slice(0, end);
      through = archive.at(-1)?.cursor ?? through;
      newer = true;
    }
  }
  return {
    ...state,
    archive,
    from,
    through,
    filled: true,
    fills,
    newer,
    request:
      fill && !newer && page.more && from < before
        ? recoverTurn(view, archive, from, fills)
        : null,
    failed: null,
  };
}

/**
 * Puts what `renew` kept from before the page now loaded ahead of it: no
 * change reaches that far back, and the reader may be there.
 */
function keepOlder(next: State, state: State): State {
  const { from, archive } = next;
  if (from === null || state.from === null || state.from >= from) {
    return next;
  }
  return {
    ...next,
    archive: compact([
      ...state.archive.filter(({ cursor }) => cursor < from),
      ...archive,
    ]),
    from: state.from,
    request: null,
  };
}

/** Adds the page below, trimming the far end to fit. */
function addNewer(
  view: View,
  after: bigint,
  page: ChatHistory,
  last: bigint,
): State {
  const { state } = view;
  if (!state.newer || state.through !== after) {
    return { ...state, request: null };
  }
  let archive = compact([...state.archive, ...page.events]);
  let from = state.from;
  const start = windowStart(archive);
  if (start > 0) {
    archive = archive.slice(start);
    from = archive[0]?.cursor ?? from;
  }
  const end = page.events.at(-1)?.cursor ?? after;
  return {
    ...state,
    archive,
    from,
    // Nothing more after the page: the session had no events between it and
    // the live log's newest cursor when the page was asked for.
    through: page.more ? end : end > last ? end : last,
    newer: page.more,
    filled: page.more || leadingTool(archive) === undefined,
    fills: 0,
    request: null,
    failed: null,
  };
}

/**
 * Shows the message asked for among the events found, or stays when it was
 * not found or not reached yet. `last` is the live log's newest cursor when
 * they were asked for.
 */
function addTarget(
  view: View,
  cursor: bigint,
  found: Search | null,
  last: bigint,
): State {
  const { state, tail } = view;
  if (found === null) {
    return { ...state, request: null, seek: { cursor, status: "missing" } };
  }
  const { at, events, from, more } = found;
  if (at === null) {
    return {
      ...state,
      request: null,
      seek: { cursor, status: "failed", reached: found },
    };
  }
  const through = more || found.through > last ? found.through : last;
  return {
    ...state,
    archive: events,
    from,
    through,
    filled: true,
    fills: 0,
    // Apart also when the live log dropped events since they were loaded.
    newer: more || tail === null || through + 1n < tail,
    request: null,
    failed: null,
    seek: { cursor, status: "done", at },
  };
}

/**
 * The open session's chat as a bounded window of its events: the live tail
 * of `engine.events`, extended upward with history pages on request. Paging
 * away from the live tail trims the far end to both limits and then shows
 * no live events until paged back or `jumpToLatest`.
 * At the live tail, an open turn's start and pending approval requests the
 * window leaves out still show ahead of it.
 * A sparse session loads one page above by itself; a partial leading tool
 * turn loads back to its question while it fits.
 * History loaded onto the live tail stays while the live log drops its
 * oldest events, and with `histories` the window's end is there again when
 * the user comes back to the session.
 * With `target`, the cursor a message goes by, the window moves to that
 * message once, unless it already shows it; paging goes on from there.
 * What the chat held before messages were taken back, or came back, is loaded
 * again. Events up to `copied`, those a forked chat started with, come from
 * the history alone.
 * Without `engine.history` it is the session's live events, unbounded.
 */
export function useChatHistory(
  engine: Engine,
  sessionId: bigint,
  histories?: ChatHistories,
  target: bigint | null = null,
  copied = 0n,
): ChatHistoryWindow {
  const { key, history, status } = engine;
  const log = engine.log ?? 0;
  const paged = history !== undefined;
  const change = useMemo(
    () => (paged ? rewrite(engine.events, sessionId) : null),
    [paged, engine.events, sessionId],
  );
  const revision = change?.cursor ?? 0n;
  // Where what the live log holds of this chat begins to be all there is.
  const since = revision > copied ? revision : copied + 1n;
  const tail =
    engine.tail === undefined
      ? 0n
      : engine.tail === null || !paged || (copied === 0n && revision === 0n)
        ? engine.tail
        : engine.tail > since
          ? engine.tail
          : since;
  const [stored, setState] = useState(() =>
    reopen(histories, key, log, sessionId, tail, revision),
  );
  const [built] = useState(() => new LastView());
  let state = stored;
  if (
    stored.key !== key ||
    stored.log !== log ||
    stored.sessionId !== sessionId
  ) {
    state = reopen(histories, key, log, sessionId, tail, revision);
  } else if (change !== null && change.cursor > state.revision) {
    state = built.renew(state, change);
  }
  if ((state.seek?.cursor ?? null) !== target) {
    state = aim(state, target);
  }
  if (state !== stored) {
    setState(state);
  }
  const online = status === "online";
  const view = useMemo(
    () => built.keep(build(state, engine.events, tail, paged)),
    [built, state, engine.events, tail, paged],
  );
  const advanced = advance(view, online, paged);
  if (advanced !== state) {
    setState(advanced);
  }
  const latest = useRef(view);
  useEffect(() => {
    latest.current = view;
  });

  // Runs with the last view of the session left, before the next one's.
  useEffect(
    () => () => {
      const kept = recent(latest.current);
      if (kept !== null) {
        histories?.keep(kept);
      }
    },
    [histories, key, log, sessionId],
  );

  const { request } = state;
  const asked = request?.page;
  const cursor = request?.cursor;

  // One request at a time; a new session, key, or log drops it unheard.
  useEffect(() => {
    if (history === undefined || asked === undefined || cursor === undefined) {
      return;
    }
    let active = true;
    const last = latest.current.last;
    // An import can span 65 events. A page of 40 chunks alone advances
    // neither the visible edge nor a link to the final chunk. Take the
    // adjacent page as well to reach the message boundary.
    const load: Load = async (page) => {
      const result = await history(sessionId, page);
      const { events } = result;
      const before = "before" in page;
      const edge = before ? events[0] : events.at(-1);
      if (
        !active ||
        !result.more ||
        edge === undefined ||
        (before
          ? leadingImport(events) !== events.length
          : events.some(({ kind }) => IMPORT_PARTS[kind] !== true))
      ) {
        return result;
      }
      const next = await history(
        sessionId,
        before ? { before: edge.cursor } : { after: edge.cursor },
      );
      return {
        events: before
          ? [...next.events, ...events]
          : [...events, ...next.events],
        more: next.more,
      };
    };
    if (asked === "target") {
      const settle = (change: (now: View) => State) => {
        if (active) {
          const now = latest.current;
          const next = change(now);
          setState((prev) => (prev === now.state ? next : prev));
        }
      };
      const reached = latest.current.state.seek?.reached;
      const started =
        reached === undefined
          ? startSearch(load, cursor)
          : Promise.resolve(reached);
      started
        .then((search) =>
          search === null ? null : continueSearch(load, search, () => active),
        )
        .then(
          (found) => {
            settle((now) => addTarget(now, cursor, found, last));
          },
          () => {
            settle(({ state: now }) => ({
              ...now,
              request: null,
              seek: { ...now.seek, cursor, status: "failed" },
            }));
          },
        );
      return () => {
        active = false;
      };
    }
    const page = asked === "newer" ? { after: cursor } : { before: cursor };
    load(page).then(
      (result) => {
        if (!active) {
          return;
        }
        const now = latest.current;
        const joined =
          asked === "newer"
            ? addNewer(now, cursor, result, last)
            : addOlder(
                asked === "latest" || asked === "renew"
                  ? build(
                      initial(
                        key,
                        log,
                        sessionId,
                        now.state.revision,
                        now.state.seek,
                      ),
                      now.live,
                      now.tail,
                      true,
                    )
                  : now,
                cursor,
                result,
                asked !== "older",
              );
        const next = asked === "renew" ? keepOlder(joined, now.state) : joined;
        setState((prev) => (prev === now.state ? next : prev));
      },
      () => {
        if (!active) {
          return;
        }
        const now = latest.current;
        setState((prev) =>
          prev !== now.state
            ? prev
            : asked === "latest" || asked === "renew"
              ? // The live tail still shows, with a retry for what is above.
                {
                  ...initial(key, log, sessionId, prev.revision, prev.seek),
                  failed: "older",
                }
              : {
                  ...prev,
                  request: null,
                  failed: asked === "fill" ? "older" : asked,
                },
        );
      },
    );
    return () => {
      active = false;
    };
  }, [history, key, log, sessionId, asked, cursor]);

  const lower = view.lower;
  const loadOlder = (mode?: "fill") => {
    if (
      !view.older ||
      request !== null ||
      lower === null ||
      (mode === "fill" && view.full)
    ) {
      return;
    }
    setState((prev) =>
      prev === state ? askOlder(view, lower, mode ?? "older") : prev,
    );
  };
  const loadNewer = () => {
    if (!paged || request !== null || !state.newer) {
      return;
    }
    setState((prev) =>
      prev === state
        ? {
            ...prev,
            request: { page: "newer", cursor: prev.through },
            failed: null,
          }
        : prev,
    );
  };
  const jumpToLatest = () => {
    if (asked === "latest" || asked === "renew") {
      return;
    }
    // Leaving for the latest messages also gives up on the one asked for.
    const seek: Seek | null =
      target === null ? null : { cursor: target, status: "done" };
    const fresh = initial(key, log, sessionId, state.revision, seek);
    const end = build(fresh, engine.events, tail, paged);
    setState(
      online && end.lower !== null && sparse(end)
        ? {
            ...state,
            request: { page: "latest", cursor: end.lower },
            failed: null,
            seek,
          }
        : fresh,
    );
  };
  const retryTarget = () => {
    setState((prev) =>
      prev === state && prev.seek?.status === "failed"
        ? { ...prev, seek: { ...prev.seek, status: "loading" } }
        : prev,
    );
  };
  const seekAgain = useCallback(() => {
    setState((prev) =>
      prev.seek === null ? prev : aim(prev, prev.seek.cursor),
    );
  }, []);
  const seeking = state.seek?.status ?? "done";
  const events = useMemo(() => {
    if (engine.chatReactionChanges !== undefined)
      return withChatReactions(view.events, engine.chatReactionChanges);
    // Lightweight engines without an index still project their loaded pages.
    const changes = new Map<bigint, readonly ChatEvent[]>();
    for (const source of [view.all, engine.events]) {
      for (const event of source) {
        const delta = chatReaction(event);
        if (delta === null) continue;
        const previous = changes.get(delta.of) ?? [];
        if (previous.some(({ cursor }) => cursor === event.cursor)) continue;
        changes.set(
          delta.of,
          [...previous, event].sort((a, b) =>
            a.cursor < b.cursor ? -1 : a.cursor > b.cursor ? 1 : 0,
          ),
        );
      }
    }
    return withChatReactions(view.events, changes);
  }, [view, engine.events, engine.chatReactionChanges]);

  return {
    events,
    older: view.older,
    olderCursor: view.lower,
    newer: paged && state.newer,
    full: view.full,
    loading:
      asked === undefined || asked === "target" || asked === "renew"
        ? null
        : asked === "older" || asked === "fill"
          ? "older"
          : "newer",
    failed: state.failed,
    loadOlder,
    loadNewer,
    jumpToLatest,
    seeking: seeking === "done" ? null : seeking,
    target: state.seek?.at ?? null,
    revision: state.revision,
    retryTarget,
    seekAgain,
  };
}
