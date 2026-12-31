import type { ChatEvent } from "../connection";
import { parseJobState } from "../jobs/jobs";

/** Words to show, not white space alone. */
const WORDS = /\S/u;

/** What an AI turn leaves in the log between its start and its ending. */
const STEPS: Readonly<Record<string, true>> = {
  ai_delta: true,
  ai_boundary: true,
  ai_steered: true,
  ai_fallback: true,
  context_compacted: true,
  ai_screen: true,
  ai_tool: true,
  result: true,
  error: true,
  approval_requested: true,
  approval_approved: true,
  approval_denied: true,
  ask_requested: true,
  ask_resolved: true,
  friend_question: true,
  assistant_images: true,
  notice_sent: true,
  assistant_part: true,
};
const ENDINGS: Readonly<Record<string, true>> = {
  assistant: true,
  ai_cancelled: true,
  ai_failed: true,
};
/** Those that hold words of a reply. */
const PIECES: Readonly<Record<string, true>> = {
  ai_delta: true,
  assistant_part: true,
  assistant: true,
};
/** Those that a chat also has apart from any turn. */
const OWN: Readonly<Record<string, true>> = {
  context_compacted: true,
  result: true,
  error: true,
  approval_requested: true,
  approval_approved: true,
  approval_denied: true,
};
const REWOUND = /^([1-9][0-9]{0,18}):([0-9]{1,15})$/u;

interface Turn {
  /** From where on its events go: 0n for all of them, null for none. */
  gone: bigint | null;
  /** It has words or images. */
  told: boolean;
}

/** What goes as a message is taken back. */
export interface TakenBack {
  /** Whether the item with that key goes. */
  readonly has: (key: string) => boolean;
  /**
   * How many messages go, as the engine counts them: the user's, and replies
   * with words or images, each once however many steps part it.
   */
  readonly count: number;
}

/**
 * What taking back the user's message at `first` takes along of a chat's
 * `events`, as the engine does (`engine/crates/records/src/chat/branch.rs`): the order alone
 * does not tell. A reply goes with the message it answers, wherever its own
 * events stand, and one that took the message in keeps what came before. What
 * a background command tells of itself goes with the turn that began it.
 */
export function takenBack(
  events: readonly ChatEvent[],
  first: bigint,
): TakenBack {
  const turns: Turn[] = [];
  // A bot runs one turn of a chat at a time.
  const open = new Map<bigint, Turn>();
  const gone = new Set<bigint>();
  /** Each command's events here, and the turn and event that began it. */
  const told: { readonly cursor: bigint; readonly job: number }[] = [];
  const began = new Map<
    number,
    { readonly turn: Turn | null; readonly cursor: bigint }
  >();
  let asked = 0n;
  let count = 0;
  for (const { cursor, kind, botId, text } of events) {
    const job = kind === "job_state" ? parseJobState(text) : null;
    if (job !== null) {
      // Without its start it began before all of this.
      const starts = job.state === "running";
      const turn = starts ? (open.get(botId) ?? null) : null;
      told.push({ cursor, job: job.id });
      if ((turn !== null || !starts) && !began.has(job.id)) {
        began.set(job.id, { turn, cursor });
      }
    } else if (kind === "ai_started") {
      // Without text it answers the message right before it.
      const question = /^[0-9]+$/u.test(text) ? BigInt(text) : asked;
      const turn = { gone: question >= first ? 0n : null, told: false };
      turns.push(turn);
      open.set(botId, turn);
      if (turn.gone !== null) gone.add(cursor);
    } else if (
      (STEPS[kind] === true || ENDINGS[kind] === true) &&
      (open.has(botId) || OWN[kind] !== true)
    ) {
      // One whose start is not loaded is older than anything here.
      const turn = open.get(botId) ?? { gone: null, told: false };
      if (kind === "ai_steered" && text.startsWith(`${String(first)}:`)) {
        turn.gone ??= cursor;
      }
      if (turn.gone !== null) gone.add(cursor);
      turn.told ||=
        kind === "assistant_images" ||
        (PIECES[kind] === true && WORDS.test(text));
      if (ENDINGS[kind] === true) {
        open.delete(botId);
      } else {
        open.set(botId, turn);
      }
    } else {
      if (kind === "user") asked = cursor;
      if (cursor >= first) {
        gone.add(cursor);
        count += kind === "user" ? 1 : 0;
      }
    }
  }
  for (const { cursor, job } of told) {
    const start = began.get(job);
    const from = start === undefined ? first : (start.turn?.gone ?? null);
    if (from !== null && (start?.cursor ?? cursor) >= from) gone.add(cursor);
  }
  for (const turn of turns) {
    count += turn.gone === 0n && turn.told ? 1 : 0;
  }
  return { has: (key) => gone.has(BigInt(key)), count };
}

/** Messages taken back, which can still be undone. */
export interface Rewind {
  /** The cursor of its `chat_rewound` event. */
  readonly id: bigint;
  /** How many messages went. */
  readonly count: number;
}

/**
 * The latest rewind of the chat `sessionId` in `events` that nothing was said
 * after and that was not undone, or null.
 */
export function lastRewind(
  events: readonly ChatEvent[],
  sessionId: bigint,
): Rewind | null {
  const undone = new Set<string>();
  for (let at = events.length - 1; at >= 0; at -= 1) {
    const event = events[at];
    if (event?.sessionId !== sessionId) continue;
    const { cursor, kind, text } = event;
    if (kind === "chat_restored") {
      undone.add(text);
    } else if (kind === "chat_rewound") {
      if (!undone.has(String(cursor))) {
        const count = REWOUND.exec(text)?.[2];
        return count === undefined
          ? null
          : { id: cursor, count: Number(count) };
      }
    } else if (
      ENDINGS[kind] !== true &&
      kind !== "assistant_part" &&
      kind !== "job_state"
    ) {
      // A reply that was cut got another ending, which says nothing new, nor
      // does a command that goes on. One that also began since then did.
      return null;
    }
  }
  return null;
}
