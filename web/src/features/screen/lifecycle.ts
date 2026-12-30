import type { ChatEvent } from "../connection";

/** Event kinds that end an AI turn. */
const TERMINAL: Readonly<Record<string, true>> = {
  assistant: true,
  ai_cancelled: true,
  ai_failed: true,
};

/**
 * An `ai_screen` text: the cursor of its turn's `ai_started`, then the node,
 * `browser` when the bot acted in its own default browser, or both for its
 * browser on that node.
 */
const SCREEN_USE =
  /^([1-9][0-9]{0,18})(?=:)(?::([1-9][0-9]{0,14}))?(:browser)?$/;

/** What a view shows: a node's own screen or a bot's browser. */
export type Source = "computer" | "browser";

/** One screen to view. */
export interface Target {
  /** The node it is on; null for the default browser, which is on none. */
  readonly nodeId: number | null;
  /** The bot whose browser it is; null for the node's own screen. */
  readonly botId: number | null;
}

export function sourceOf({ botId }: Target): Source {
  return botId === null ? "computer" : "browser";
}

export function sameTarget(one: Target, other: Target): boolean {
  return one.nodeId === other.nodeId && one.botId === other.botId;
}

/** The screen the bot of `event` acted on and in which turn, or null. */
export function screenUse({ kind, text, botId }: ChatEvent): Use | null {
  const match = kind === "ai_screen" ? SCREEN_USE.exec(text) : null;
  return match === null
    ? null
    : {
        turn: BigInt(match[1] ?? ""),
        target: {
          nodeId: match[2] === undefined ? null : Number(match[2]),
          botId: match[3] === undefined ? null : Number(botId),
        },
      };
}

/** An open AI turn of the chat. */
interface Turn {
  readonly botId: bigint;
  /** Cursor of its `ai_started` event. */
  readonly turn: bigint;
}

/** A screen an open turn acted on. */
interface Use {
  readonly turn: bigint;
  readonly target: Target;
}

/** The screen shown over the chat. */
export interface Viewing {
  readonly target: Target;
  /** What the user last picked in this view, to come back to; else null. */
  readonly picked: Target | null;
  /** Turns at work on the screens the user switched away from in this view. */
  readonly left: readonly bigint[];
  /** Raised to connect again. */
  readonly attempt: number;
  /**
   * The engine ended it because nobody used the browser. It stays only while
   * large, without a connection, until the user or a bot wants another.
   */
  readonly inactive: boolean;
  readonly expanded: boolean;
  /** Cursor at which a turn that used it last ended; 0 before one did. */
  readonly endedAt: bigint;
  /**
   * When the time to close by itself began, by this device's clock in ms, if
   * that was before the user came back to the chat; else null.
   */
  readonly closingSince: number | null;
}

export interface ScreenState {
  /** The engine was online when `cursor` was read. */
  readonly online: boolean;
  /** Generation of the event log `cursor` belongs to. */
  readonly log: number;
  /** Newest event taken in. */
  readonly cursor: bigint;
  readonly turns: readonly Turn[];
  /** Each screen each open turn acted on, once, the latest action last. */
  readonly uses: readonly Use[];
  /**
   * The user keeps what is open: the idle popup, which is open only while
   * pinned, or the view. Without it the view follows and ends with the work.
   */
  readonly pinned: boolean;
  /** The idle popup is open. */
  readonly choosing: boolean;
  /** The source the idle popup shows; null for the default one. */
  readonly source: Source | null;
  /** What the idle popup offers first for each source, if it still can. */
  readonly chosen: Readonly<Record<Source, Target | null>>;
  readonly viewing: Viewing | null;
}

export const IDLE: ScreenState = {
  online: false,
  log: 0,
  cursor: 0n,
  turns: [],
  uses: [],
  pinned: false,
  choosing: false,
  source: null,
  chosen: { computer: null, browser: null },
  viewing: null,
};

/**
 * Whether the user can see the chat now: `active` in the focused window with
 * no dialog over it, `inactive` when either is missing, `hidden` when the
 * page itself is out of sight, and `closed` when the user closed the app's
 * window, which only hides it: nothing is watched or controlled from there,
 * whatever the user kept open.
 */
export type Attention = "active" | "inactive" | "hidden" | "closed";

/** What the screen follows, as of one render. */
export interface Surroundings {
  readonly events: readonly ChatEvent[];
  readonly log: number;
  readonly sessionId: bigint;
  readonly online: boolean;
  readonly attention: Attention;
  /** Whether a screen can be shown now. */
  readonly viewable: (target: Target) => boolean;
  /** Whether the user closed the screen during that turn. */
  readonly dismissed: (turn: bigint) => boolean;
}

export function opened(target: Target, picked: Target | null = null): Viewing {
  return {
    target,
    picked,
    left: [],
    attempt: 0,
    inactive: false,
    expanded: false,
    endedAt: 0n,
    closingSince: null,
  };
}

/** Whether only the bots' work keeps the view open, not the user's claim. */
function unclaimed(pinned: boolean, viewing: Viewing): boolean {
  return !pinned && !viewing.expanded;
}

/**
 * What the address asks for once it changed: the screen it names, pinned as
 * after "Preview", or with null none of the user's own any more. It returns
 * `state` itself when that is what is open, so nothing connects again.
 */
export function visit(state: ScreenState, target: Target | null): ScreenState {
  const { viewing, pinned } = state;
  if (target === null) {
    return pinned && viewing !== null
      ? { ...state, pinned: false, viewing: null }
      : state;
  }
  if (viewing !== null && sameTarget(viewing.target, target)) {
    return pinned ? state : { ...state, pinned: true };
  }
  return {
    ...state,
    pinned: true,
    choosing: false,
    viewing:
      viewing === null
        ? opened(target, target)
        : {
            ...viewing,
            target,
            picked: target,
            left: [...viewing.left, ...turnsOn(state, viewing.target)],
            attempt: 0,
            inactive: false,
          },
  };
}

/** The open turns that acted on `target`, by the cursor they began at. */
export function turnsOn(
  { uses }: Pick<ScreenState, "uses">,
  target: Target,
): readonly bigint[] {
  return uses
    .filter((use) => sameTarget(use.target, target))
    .map(({ turn }) => turn);
}

/**
 * The ID of the bot at work on `target`: of the open turn that acted on it
 * last, or null.
 */
export function workerOn(
  { turns, uses }: Pick<ScreenState, "turns" | "uses">,
  target: Target,
): number | null {
  const last = turnsOn({ uses }, target).at(-1);
  const botId = turns.find(({ turn }) => turn === last)?.botId;
  return botId === undefined ? null : Number(botId);
}

/** Whether every turn that used the screen shown ended, so it may close. */
export function finished(state: ScreenState): boolean {
  const { viewing, pinned } = state;
  return (
    viewing !== null &&
    unclaimed(pinned, viewing) &&
    turnsOn(state, viewing.target).length === 0
  );
}

/**
 * The screen to show once a turn acted on `target` in front of the user. One
 * the user pinned or expanded stays; any other moves along unless another
 * turn is at work on what it shows. One that was inactive connects again.
 */
function follow(
  viewing: Viewing | null,
  target: Target,
  uses: readonly Use[],
  pinned: boolean,
): Viewing {
  if (viewing === null) {
    return opened(target);
  }
  if (viewing.inactive && sameTarget(viewing.target, target)) {
    return { ...viewing, inactive: false, attempt: viewing.attempt + 1 };
  }
  const stays =
    sameTarget(viewing.target, target) ||
    !unclaimed(pinned, viewing) ||
    uses.some(
      (use) =>
        sameTarget(use.target, viewing.target) &&
        uses.findLast(({ turn }) => turn === use.turn) === use,
    );
  return stays ? viewing : opened(target);
}

/**
 * Takes in the events after `state.cursor` and what changed around the chat;
 * returns `state` itself when nothing did. Only an `ai_screen` that arrives
 * while the engine was and is online can open the screen: the log held at
 * the start and the backlog of each reconnect only tell which turns are open.
 */
export function advance(
  state: ScreenState,
  {
    events,
    log,
    sessionId,
    online,
    attention,
    viewable,
    dismissed,
  }: Surroundings,
): ScreenState {
  const same = state.log === log;
  const live = same && state.online && online;
  const after = same ? state.cursor : 0n;
  const cursor = events.at(-1)?.cursor ?? after;
  let turns = same ? state.turns : [];
  let uses = same ? state.uses : [];
  let { viewing, pinned, choosing } = state;
  const start =
    cursor === after
      ? events.length
      : events.findLastIndex((event) => event.cursor <= after) + 1;
  for (let index = start; index < events.length; index += 1) {
    const event = events[index];
    if (event?.sessionId !== sessionId) {
      continue;
    }
    const { botId } = event;
    if (event.kind === "ai_started" || TERMINAL[event.kind] === true) {
      // One turn per bot at a time; one cut off ends at the bot's next start.
      const ended = turns.find((turn) => turn.botId === botId)?.turn;
      if (ended !== undefined) {
        if (
          viewing !== null &&
          turnsOn({ uses }, viewing.target).includes(ended)
        ) {
          viewing = { ...viewing, endedAt: event.cursor, closingSince: null };
        }
        turns = turns.filter(({ turn }) => turn !== ended);
        uses = uses.filter(({ turn }) => turn !== ended);
      }
      if (event.kind === "ai_started") {
        turns = [...turns, { botId, turn: event.cursor }];
      }
      continue;
    }
    const action = screenUse(event);
    if (action === null) {
      continue;
    }
    const { turn: id, target } = action;
    // An action of a turn that already ended would never close its screen.
    if (!turns.some((turn) => turn.botId === botId && turn.turn === id)) {
      continue;
    }
    uses = [
      ...uses.filter(
        (use) => use.turn !== id || !sameTarget(use.target, target),
      ),
      action,
    ];
    if (
      live &&
      attention === "active" &&
      !state.choosing &&
      !dismissed(id) &&
      viewable(target)
    ) {
      viewing = follow(viewing, target, uses, state.pinned);
    }
  }
  if (attention === "closed") {
    viewing = null;
    pinned = false;
    choosing = false;
  } else if (viewing !== null) {
    if (attention === "hidden" && unclaimed(pinned, viewing)) {
      // A node streams to one viewer at a time: free it for another device.
      viewing = null;
    } else if (viewing.inactive) {
      // Not closed by the user, so the next action of a bot opens it again.
      // Large, it has no stream to lose with the engine or the node.
      if (!viewing.expanded) {
        viewing = null;
        pinned = false;
      }
    } else if (viewing.expanded && !viewable(viewing.target)) {
      // A lost screen comes back small, never over the whole app.
      viewing = { ...viewing, expanded: false };
    }
  }
  return same &&
    state.online === online &&
    state.cursor === cursor &&
    state.viewing === viewing &&
    state.pinned === pinned &&
    state.choosing === choosing
    ? state
    : {
        ...state,
        online,
        log,
        cursor,
        turns,
        uses,
        viewing,
        pinned,
        choosing,
      };
}
