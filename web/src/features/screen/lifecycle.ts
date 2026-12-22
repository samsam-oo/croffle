import type { ChatEvent } from "../connection";

/** Event kinds that end an AI turn. */
const TERMINAL: Readonly<Record<string, true>> = {
  assistant: true,
  ai_cancelled: true,
  ai_failed: true,
};

/**
 * An `ai_screen` text: the cursor of its turn's `ai_started`, the node, and
 * `:browser` when the bot acted in its own browser there.
 */
const SCREEN_USE = /^([1-9][0-9]{0,18}):([1-9][0-9]{0,14})(:browser)?$/;

/** What a view shows: a node's own screen or a bot's browser on a node. */
export type Source = "computer" | "browser";

/** One screen to view. */
export interface Target {
  readonly nodeId: number;
  /** The bot whose browser it is; null for the node's own screen. */
  readonly botId: number | null;
}

export function sourceOf({ botId }: Target): Source {
  return botId === null ? "computer" : "browser";
}

export function sameTarget(one: Target, other: Target): boolean {
  return one.nodeId === other.nodeId && one.botId === other.botId;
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
  /** Its latest action there has no outcome yet. */
  readonly waits: boolean;
}

/** A step of a bot's work that ended on the screen shown. */
export interface Step {
  /** Cursor of the event that ended it. */
  readonly cursor: bigint;
  readonly turn: bigint;
  readonly botId: bigint;
  readonly target: Target;
  /** It ended the turn, not only one action in it. */
  readonly last: boolean;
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
  readonly expanded: boolean;
  /** Cursor at which a turn that used it last ended; 0 before one did. */
  readonly endedAt: bigint;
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
  /**
   * The latest step that ended live on the screen shown, while it has been
   * in sight ever since; else null.
   */
  readonly step: Step | null;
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
  step: null,
};

/**
 * Whether the user can see the chat now: `active` in the focused window with
 * no dialog over it, `inactive` when either is missing, `hidden` when the
 * page itself is out of sight.
 */
export type Attention = "active" | "inactive" | "hidden";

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
    expanded: false,
    endedAt: 0n,
  };
}

/** Whether only the bots' work keeps the view open, not the user's claim. */
function unclaimed(pinned: boolean, viewing: Viewing): boolean {
  return !pinned && !viewing.expanded;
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
 * turn is at work on what it shows.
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
  let viewing = state.viewing;
  let step = same ? state.step : null;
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
          viewing = { ...viewing, endedAt: event.cursor };
        }
        const use = uses.findLast(({ turn }) => turn === ended);
        if (live && event.kind === "assistant" && use !== undefined) {
          step = {
            cursor: event.cursor,
            turn: use.turn,
            botId,
            target: use.target,
            last: true,
          };
        }
        turns = turns.filter(({ turn }) => turn !== ended);
        uses = uses.filter(({ turn }) => turn !== ended);
      }
      if (event.kind === "ai_started") {
        turns = [...turns, { botId, turn: event.cursor }];
      }
      continue;
    }
    if (event.kind === "result" || event.kind === "error") {
      const turn = turns.find((open) => open.botId === botId)?.turn;
      const use = uses.findLast((other) => other.turn === turn);
      // Any other call's outcome says nothing about a screen.
      if (use?.waits === true) {
        uses = uses.map((other) =>
          other === use ? { ...use, waits: false } : other,
        );
        if (live && event.kind === "result") {
          step = {
            cursor: event.cursor,
            turn: use.turn,
            botId,
            target: use.target,
            last: false,
          };
        }
      }
      continue;
    }
    const match =
      event.kind === "ai_screen" ? SCREEN_USE.exec(event.text) : null;
    if (match === null) {
      continue;
    }
    const id = BigInt(match[1] ?? "");
    const target: Target = {
      nodeId: Number(match[2]),
      botId: match[3] === undefined ? null : Number(botId),
    };
    // An action of a turn that already ended would never close its screen.
    if (!turns.some((turn) => turn.botId === botId && turn.turn === id)) {
      continue;
    }
    uses = [
      ...uses.filter(
        (use) => use.turn !== id || !sameTarget(use.target, target),
      ),
      { turn: id, target, waits: true },
    ];
    if (step !== null && step.turn !== id && sameTarget(step.target, target)) {
      // The picture is about to show another turn's work.
      step = null;
    }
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
  if (viewing !== null) {
    if (attention === "hidden" && unclaimed(state.pinned, viewing)) {
      // A node streams to one viewer at a time: free it for another device.
      viewing = null;
    } else if (viewing.expanded && !viewable(viewing.target)) {
      // A lost screen comes back small, never over the whole app.
      viewing = { ...viewing, expanded: false };
    }
  }
  if (
    step !== null &&
    (!online ||
      attention === "hidden" ||
      viewing === null ||
      !sameTarget(viewing.target, step.target) ||
      !viewable(step.target))
  ) {
    // What the view shows later is no longer what that step led to.
    step = null;
  }
  return same &&
    state.online === online &&
    state.cursor === cursor &&
    state.viewing === viewing &&
    state.step === step
    ? state
    : { ...state, online, log, cursor, turns, uses, viewing, step };
}
