import type { ChatEvent } from "../connection";
import {
  hasEnded,
  parseJobDone,
  parseJobState,
  tookMs,
  type JobState,
} from "../jobs/jobs";
import { parseResolved, type Resolved } from "./asking/resolved";
import { Kept, KeptList } from "./kept";
import {
  draftAddresses,
  readersOf,
  recipientsOf,
  unmentioned,
  type Participant,
} from "./mention";
import {
  parseAction,
  parseChannelCommand,
  parseFriendQuestion,
  parseNotice,
  type FriendQuestion,
  type NoticeText,
} from "./text";
import { DRAW } from "./pictures";
import { quiet, toolKind, type ToolKind } from "./tool";
import { parseToolLabel, type ToolDetail } from "./toolDetail";

/** Outcome of a node action or a channel command: its output, or an engine error code. */
export interface Outcome {
  readonly kind: "result" | "error";
  readonly text: string;
  readonly actorId: bigint;
  /** Answers a channel action (`/say`, `/react`, `/recent`), not a node action. */
  readonly channel: boolean;
}

export interface Decision {
  readonly approve: boolean;
  readonly actorId: bigint;
  /** Closed by the engine because the AI turn that asked has ended. */
  readonly expired: boolean;
}

/** An account the turn moved on to, from an `ai_fallback` event. */
export interface Fallback {
  readonly provider: "codex" | "claude";
  /** The account's ID, as decimal text. */
  readonly account: string;
}

const FALLBACK = /^(codex|claude):([1-9][0-9]{0,18})$/;

/** An `ai_boundary` offset: decimal UTF-16 code units, within a safe integer. */
const BOUNDARY = /^(?:0|[1-9][0-9]{0,14})$/;

/** Words to show, not white space alone. */
const WORDS = /\S/u;

/** An `ai_steered` text: the message's cursor, then its reply offset. */
const STEERED = /^(0|[1-9][0-9]{0,18}):(0|[1-9][0-9]{0,14})$/;

/**
 * One message of an AI reply. A turn that calls tools shows as several: the
 * words before a tool call, then the words after it below the call. While
 * the turn is open its latest message is `streaming` and shows the pieces
 * that arrived, empty below a call no words follow yet; once `done`, each
 * shows its part of the complete stored text; once `stopped` or `failed`,
 * the pieces that arrived before, with the ending on the latest message.
 */
export interface Reply {
  readonly type: "reply";
  /** Cursor of `ai_started` for the first message, of the split before a later one. */
  readonly key: string;
  /** The bot that speaks: the room's lead, or the participant asked. */
  readonly botId: bigint;
  /** Cursor of the turn's `ai_started` event, or 0 when not in the log. */
  readonly turn: bigint;
  readonly state: "streaming" | "done" | "stopped" | "failed";
  readonly text: string;
  /** Who stopped the turn, when `stopped`. */
  readonly actorId: bigint;
  /** The engine's fault code, when `failed`; may be empty. */
  readonly code: string;
  /** Accounts the turn moved on to, in order, before any text. */
  readonly fallbacks: readonly Fallback[];
  /**
   * A tool call or approval of its turn follows its words, so they end
   * there: words still arriving for it belong before that step.
   */
  readonly beforeStep: boolean;
  /**
   * When its words ended, in Unix ms: at the step or message after them, or
   * with the turn. 0 while they are written, or if unknown.
   */
  readonly endedAtMs: number;
}

/** A fact one chat's bot told another chat; never a message of the user. */
export interface Notice extends NoticeText {
  readonly type: "notice";
  readonly key: string;
  /** `in` from the other chat it names, `out` to it. */
  readonly direction: "in" | "out";
  /** The bot of this chat that sent it, or that it came in for. */
  readonly by: bigint;
  /** It started the reply right after it. */
  readonly woke: boolean;
  /** That reply failed. */
  readonly replyFailed: boolean;
}

/** How a background command ended, a line of its own where it did. */
export interface JobEnd {
  readonly type: "job";
  readonly key: string;
  /** The ID of the command. */
  readonly job: number;
  /** The bot that started it. */
  readonly botId: bigint;
  readonly state: JobState;
  /** What the bot called it; null where the log does not say. */
  readonly name: string | null;
  /** How long it ran, in ms; null where the log does not say. */
  readonly tookMs: number | null;
  /** When it ended, in Unix ms, or 0 if unknown. */
  readonly createdAtMs: number;
  /** It started a reply. */
  readonly woke: boolean;
  /** That reply failed. */
  readonly replyFailed: boolean;
}

/**
 * A picture the bot makes, right below its step, until there is one: the
 * gallery that shows it then stands there instead.
 */
export interface Picture {
  readonly type: "picture";
  /** The key of its step after a zero, which reads as the same cursor. */
  readonly key: string;
  readonly botId: bigint;
  /**
   * `making` also while its turn says something else; `stopped` or
   * `unfinished` when that ended before the picture was done.
   */
  readonly state: "making" | "failed" | "stopped" | "unfinished";
  /** Why it failed, as the engine logged it. */
  readonly outcome: Outcome | null;
}

export type Item =
  | {
      /** A wordless turn's delegation status, not an assistant message. */
      readonly type: "bot_wait";
      readonly key: string;
    }
  | {
      /** The shorter context was applied; the transcript remains readable. */
      readonly type: "context_compacted";
      readonly key: string;
      readonly createdAtMs: number;
    }
  | Notice
  | JobEnd
  | Picture
  | {
      /** A message from the source transcript, not a command or an AI turn. */
      readonly type: "import_user" | "import_assistant";
      /** Cursor of the final chunk, which also holds any images. */
      readonly key: string;
      readonly botId: bigint;
      readonly actorId: bigint;
      readonly text: string;
      readonly images: number;
      /** Source time, or 0 if unknown. */
      readonly createdAtMs: number;
    }
  | {
      readonly type: "user";
      readonly key: string;
      readonly kind: string;
      readonly text: string;
      readonly actorId: bigint;
      /** The bot asked to answer: the lead, unless it names others. */
      readonly botId: bigint;
      /** A node command the engine runs, not chat for the AI. */
      readonly command: boolean;
      /** How many images and files it has; with any, `text` may be empty. */
      readonly images: number;
      readonly files: number;
      /** The cursor of the message it answers, 0 for none. */
      readonly replyTo: bigint;
      /** When it was logged, in Unix ms, or 0 if unknown. */
      readonly createdAtMs: number;
    }
  | {
      /** Images a bot sent, a message of its own among its words and steps. */
      readonly type: "images";
      readonly key: string;
      /** The bot that sent them. */
      readonly botId: bigint;
      /** Their caption; may be empty. */
      readonly text: string;
      /** How many there are, at least one. */
      readonly images: number;
      /** When they were logged, in Unix ms, or 0 if unknown. */
      readonly createdAtMs: number;
    }
  | {
      readonly type: "note";
      readonly key: string;
      readonly kind: string;
      readonly text: string;
      readonly actorId: bigint;
    }
  | Reply
  | {
      /**
       * What a bot asked the user, once closed, at the place it asked. Open
       * questions are no items: the engine lists them (see `useAsking`).
       */
      readonly type: "ask";
      readonly key: string;
      readonly botId: bigint;
      readonly resolved: Resolved;
      /** The event that closed it. */
      readonly cursor: bigint;
      /** Who answered. */
      readonly actorId: bigint;
    }
  | {
      /**
       * Where the engine asks about an offer of a friend's bot, and what came
       * of it, which the engine lists as well.
       */
      readonly type: "friend_ask";
      readonly key: string;
      readonly requestId: string;
    }
  | ({
      /** A bot asked a friend's bot in the chat with that one. */
      readonly type: "friend_question";
      readonly key: string;
      readonly botId: bigint;
    } & FriendQuestion)
  | ({ readonly type: "outcome"; readonly key: string } & Outcome)
  | {
      readonly type: "automation";
      readonly key: string;
      readonly kind:
        | "reminder"
        | "check_back"
        | "scheduled"
        | "assignment"
        | "bot_message"
        | "report"
        | "friend_result";
      readonly text: string;
      /** Reveal the trigger when its automatic reply failed. */
      readonly replyFailed: boolean;
      /** When it was logged, in Unix ms, or 0 if unknown. */
      readonly createdAtMs: number;
    }
  | {
      /** A node action the AI ran without needing approval. */
      readonly type: "tool";
      readonly key: string;
      /** The bot whose turn ran it. */
      readonly botId: bigint;
      /** What it did, without the `detail` the engine logs after it. */
      readonly action: string;
      /** What it acted on, when the engine logged that. */
      readonly detail?: ToolDetail;
      readonly outcome: Outcome | null;
      /**
       * Milliseconds from its event to that of its outcome; left out when
       * either has no time or the outcome, naming no step, may be another's.
       */
      readonly elapsedMs?: number;
      /**
       * Its turn went on past it or ended, so no outcome is still coming
       * for it: some tools log none.
       */
      readonly settled: boolean;
      /**
       * How its turn ended while it still waited for an outcome: stopped,
       * or failed or cut off; null when it settled otherwise or not yet.
       */
      readonly interrupted: "stopped" | "failed" | null;
      /**
       * It ran, or may have, at the same time as a shell command or as one
       * itself, so which outcome is its own is not known: none named it.
       */
      readonly unclear: boolean;
    }
  | {
      readonly type: "approval";
      readonly key: string;
      readonly approvalId: bigint;
      /** The action text exactly as requested. */
      readonly action: string;
      readonly requestedBy: bigint;
      /** Asked for by the AI during a turn, not typed by a device. */
      readonly byBot: boolean;
      readonly decision: Decision | null;
      readonly outcome: Outcome | null;
    };

type Approval = Extract<Item, { type: "approval" }>;
type Tool = Extract<Item, { type: "tool" }>;

/**
 * One message of a turn being built. Offsets count UTF-16 code units into
 * the turn's whole reply; `end` is null for the latest message, and `endedAt`
 * when it was set, in Unix ms, else 0.
 */
interface Segment {
  index: number;
  start: number;
  end: number | null;
  endedAt: number;
}

/**
 * The steps of a bot's turn that still owe a result. A result of an older
 * log does not name its step, so while a shell command runs alongside
 * another step none is attributed: the output of an old `/run` could show as
 * another step's, or a failure as a success.
 */
interface Owed {
  /** Where the steps are among the items; `QUIET` for a quiet one. */
  readonly steps: number[];
  /** Whether one of `steps` is a shell command. */
  shell: boolean;
  /** Whether the turn ran an old `/run`, whose result is its raw output. */
  raw: boolean;
  /** Whether results cannot be told apart; with `raw`, until the turn ends. */
  unclear: boolean;
  /**
   * What the turn's silent steps may still log. They owe nothing, so an
   * outcome of such a kind may be theirs and not that of the step waiting.
   */
  readonly stray: Set<Outcome["kind"]>;
  /** Whether such an outcome was taken for that of one of `steps`. */
  doubtful: boolean;
}

/**
 * Times the latest step of a bot's turn, and keeps the outcomes of steps that
 * overlapped, in older logs, whose outcomes do not name their step: one is
 * timed only when no earlier step could still have logged it, so after steps
 * that overlapped, not until each of them has answered.
 */
interface Clock {
  /** Where the steps are that ran since none owed an outcome, or `QUIET`. */
  readonly steps: number[];
  /** The outcomes logged since then, in order. */
  readonly outcomes: Outcome[];
  /** When the latest step was logged, or 0 when that is not known. */
  began: bigint;
  /** The kinds of outcome that can only be that of the latest step. */
  readonly sole: Set<Outcome["kind"]>;
  /** Whether a step that logs nothing but a failure may still log one. */
  faults: boolean;
  /** Whether a failure may have been such a step's: nothing is timed then. */
  lost: boolean;
}

/** Stands for the place of a quiet step, which is not among the items. */
const QUIET = -1;

/** A step as logged, for the outcome that names it. */
interface Call {
  /** Without an outcome. */
  readonly step: Tool;
  /** Where it is among the items, or `QUIET`. */
  readonly index: number;
  /** When it was logged, or 0 when it cannot be timed from there. */
  readonly began: bigint;
}

/**
 * What shows below the step `tool`, one that makes a picture; `landing` tells
 * that its picture is made, but not in the log yet.
 */
function pictureOf(
  { key, botId, outcome, interrupted, settled }: Tool,
  landing: boolean,
): Picture | null {
  if (outcome?.kind === "result" && !landing) {
    return null;
  }
  const state =
    outcome?.kind === "error"
      ? "failed"
      : interrupted === "stopped"
        ? "stopped"
        : outcome === null && settled
          ? "unfinished"
          : "making";
  return {
    type: "picture",
    key: `0${key}`,
    botId,
    state,
    outcome: state === "failed" ? outcome : null,
  };
}

/** Whether the engine logs what became of `step` also when it succeeded. */
function answers({ action, detail }: Tool): boolean {
  // A memory step answers only where the engine names its scope.
  return !toolKind(action).silent || detail?.scope !== undefined;
}

/**
 * An open AI turn of the session being built. Bots addressed
 * together run concurrent turns, at most one per bot, each built apart.
 */
interface Turn {
  readonly turn: bigint;
  readonly botId: bigint;
  /** The automatic trigger its `ai_started` names, or -1. */
  readonly trigger: number;
  /** Text of its `ai_delta` pieces in the log. */
  streamed: string;
  /** Offset in the whole reply where `streamed` starts. */
  base: number;
  /** Whether `base` is known: the turn's start is in the log or a boundary placed it. */
  aligned: boolean;
  /** Text of its `assistant_part` events so far. */
  parts: string;
  readonly segments: Segment[];
  /** The latest of `segments`. */
  last: Segment;
  /**
   * A split before a tool call whose next message shows no text yet: its
   * key, where it starts, and whether a tool or approval sits before it.
   */
  split: { key: string; start: number; separated: boolean } | null;
  /** Whether the latest separator already has a split before it. */
  splitBefore: boolean;
  /** The empty place right after its latest tool call or approval, or -1. */
  slot: number;
  /** Cursor of its latest `ai_delta` piece, or "" before one. */
  lastDelta: string;
  /** Its tool calls without an outcome that may still get one, in order. */
  readonly pending: number[];
  /** How many of `pending`, the first ones, another step was logged after. */
  passed: number;
  /** Whether an outcome named its step, so its steps may run side by side. */
  named: boolean;
  /**
   * Its latest quiet step still waiting, not yet in the conversation: it
   * splits nothing unless it fails or the turn ends before it answers.
   */
  quiet: Tool | null;
}

/** A log being read: takes its events in order, and tells what they made. */
interface Reader {
  readonly take: (event: ChatEvent) => void;
  /** The conversation so far; more events may still follow. */
  readonly items: () => readonly Item[];
}

/**
 * Turns the shared event log into the conversation of one session, in log
 * order. Decisions and action outcomes that carry an approval ID are folded
 * into the approval they answer, so each approval shows who asked, who
 * decided, and what came of it. An AI turn shows at the place it started,
 * split into one reply message per stretch of words between its tool calls
 * and approvals: each later stretch sits right below the call before it.
 * The engine marks each split with `ai_boundary` at the offset into the
 * whole reply, so the complete stored text splits exactly where the streamed
 * pieces did; a turn logged before those markers splits at the pieces that
 * had arrived. With the `participants` its messages can name, a command is
 * read after the leading mentions, the way the engine reads it.
 *
 * Steps of one turn may run at the same time. An outcome with a `call_id`
 * answers the step at that cursor, in whatever order they come in and
 * whatever was logged since; when that step lies before the log, it shows
 * nothing. One without, from an older engine, answers a step by their order,
 * where that tells which. A step shows as running until its outcome, words
 * after it or the end of its turn, but one that logs no success only until
 * the next step.
 *
 * An open turn always has exactly one `streaming` message, its latest: below
 * a tool call or approval it waits there, empty, from the moment the step is
 * logged, and keeps its key while further steps go above it and once its
 * words arrive. A message of white space alone never shows before a step:
 * the next one goes on in its place, under its key.
 *
 * A quiet step (see `quiet`) brings in others, whose own replies then show:
 * while it runs and once it answers it shows nothing and splits nothing, so
 * the words around it stay one message. It shows, and splits the reply like
 * any call, only when it fails or its turn is stopped, fails, or is cut off
 * before it answers. Memory steps show like every other call.
 *
 * Members addressed together answer in concurrent turns whose events
 * interleave in the log. Every turn event names its bot, so each turn, its
 * tool calls, and their outcomes are kept apart by bot: one turn's words,
 * splits, and endings never touch another's.
 *
 * A message sent to a bot while its turn runs shows where it was logged.
 * When the turn took it in, `ai_steered` names it and the reply offset at
 * that moment: the words from there on show right below it, as the same
 * turn, while earlier words, tool calls, and other messages stay in place.
 * One logged before the turn started, while it still waited in line, moves
 * down to that place, as do the messages waiting behind it.
 *
 * A background command shows only its end, where that was logged, and cuts
 * no reply being written there. The `job_done` that starts a reply because of
 * it comes later and shows nothing more, except without that end.
 */
function readLog(
  sessionId: bigint,
  participants: readonly Participant[] | undefined,
): Reader {
  // Null marks a place kept right after a tool call or approval for the
  // words that follow it, or for a question until its end is known; places
  // never used are dropped at the end.
  let items: (Item | null)[] = [];
  // The keys of quiet steps logged outside any turn, which show only when
  // they failed.
  const silent = new Set<string>();
  // The place and key of each question asked, by its request ID.
  const asked = new Map<
    string,
    { readonly index: number; readonly key: string }
  >();
  const approvals = new Map<bigint, number>();
  // The automatic trigger of the latest batch of turns, or -1.
  let trigger = -1;
  // Where the end of each background command shows, by its ID, and by the
  // cursor of the `job_done` that a turn it starts names.
  const jobs = new Map<number, number>();
  const jobCauses = new Map<string, number>();
  // The kind of the session's previous event: the turns of one batch start
  // together, their `ai_started` events next to each other.
  let previous = "";
  // Imported chunks are consecutive within a session. Nothing shows until
  // the final event, even if a history page ends in the middle of a message.
  let imported = "";
  // When the event being read was logged, in Unix ms, or 0.
  let now = 0;
  // An outcome without an approval or tool call answers the session's latest
  // command. Before M6 a device could type `/say` and `/react` itself; such
  // logged commands still word their outcomes for the room. Today they are
  // plain chat, and only the AI's tool calls act on a room.
  let channelCommand = false;
  // The open turns, by bot.
  const turns = new Map<bigint, Turn>();
  // Each bot's latest tool call still waiting for an outcome.
  const tools = new Map<bigint, number>();
  // What each bot's steps still owe, also in a turn cut off at the front.
  const owing = new Map<bigint, Owed>();
  // Each bot's clock, kept as long as what its steps owe.
  const clocks = new Map<bigint, Clock>();
  // Every step by its cursor, for the outcome that names it.
  const calls = new Map<bigint, Call>();
  // Each bot's steps logged outside any turn since its last one.
  const loose = new Map<bigint, number[]>();
  // The empty place right below each chat message, by its cursor, and the
  // bot it asked: a turn that takes the message in goes on there.
  const below = new Map<string, { index: number; readonly botId: bigint }>();
  // The step whose picture is made: the next event of the session shows it.
  let landing = "";

  /**
   * Moves the message at cursor `message`, logged before the turn started at
   * `turn` that takes it in, below what that turn showed so far, and the
   * messages logged between the two, which still wait, after it.
   */
  const lower = (message: bigint, turn: bigint) => {
    for (const [key, place] of below) {
      const cursor = BigInt(key);
      if (cursor < message || cursor >= turn) {
        continue;
      }
      const from = place.index - 1;
      items.push(items[from] ?? null, null);
      items[from] = null;
      place.index = items.length - 1;
    }
  };

  const update = (approvalId: bigint, change: Partial<Approval>): boolean => {
    const index = approvals.get(approvalId);
    const current = index === undefined ? undefined : items[index];
    if (index === undefined || current?.type !== "approval") {
      return false;
    }
    items[index] = { ...current, ...change };
    return true;
  };
  const reply = (
    key: string,
    of: { readonly turn: bigint; readonly botId: bigint },
  ): Reply => ({
    type: "reply",
    key,
    botId: of.botId,
    turn: of.turn,
    state: "streaming",
    text: "",
    actorId: 0n,
    code: "",
    fallbacks: [],
    beforeStep: false,
    endedAtMs: 0,
  });
  /** Marks the call at `index` as one no outcome is coming for. */
  const rest = (index: number, interrupted: Tool["interrupted"]) => {
    const call = items[index];
    if (call?.type === "tool" && call.outcome === null) {
      items[index] = { ...call, settled: true, interrupted };
    }
  };
  const begin = (
    key: string,
    started: bigint,
    botId: bigint,
    aligned: boolean,
    cause: number,
  ): Turn => {
    // Calls logged outside any turn of the bot get no outcome once the bot
    // goes on, but for a picture still being made in this very turn, whose
    // start is not in the log.
    const making: number[] = [];
    for (const index of loose.get(botId) ?? []) {
      const call = items[index];
      if (
        started === 0n &&
        call?.type === "tool" &&
        call.action === DRAW &&
        call.outcome === null
      ) {
        making.push(index);
      } else {
        rest(index, null);
      }
    }
    loose.delete(botId);
    items.push(reply(key, { turn: started, botId }));
    const first: Segment = {
      index: items.length - 1,
      start: 0,
      end: null,
      endedAt: 0,
    };
    const current: Turn = {
      turn: started,
      botId,
      trigger: cause,
      streamed: "",
      base: 0,
      aligned,
      parts: "",
      segments: [first],
      last: first,
      split: null,
      splitBefore: false,
      slot: -1,
      lastDelta: "",
      pending: making,
      passed: 0,
      named: false,
      quiet: null,
    };
    turns.set(botId, current);
    return current;
  };
  // Without its `ai_started` (dropped from memory), a turn still shows.
  const open = (key: string, botId: bigint): Turn =>
    turns.get(botId) ?? begin(key, 0n, botId, false, -1);
  /** Offset in the whole reply just past the pieces that arrived. */
  const arrived = (current: Turn) => current.base + current.streamed.length;
  /** Places the turn's pieces once a boundary says where they start. */
  const align = (current: Turn, base: number) => {
    for (const segment of current.segments) {
      segment.start += base;
      segment.end = segment.end === null ? null : segment.end + base;
    }
    if (current.split !== null) {
      current.split.start += base;
    }
    current.base = base;
    current.aligned = true;
  };
  /**
   * An earlier tool call gets no outcome once its turn ended or went on to
   * `words`; a quiet step that went on answered, and stays out of sight.
   * Past another `step`, or past words where outcomes name their step, as
   * that of a picture always does, one that logs its success still runs.
   */
  const settle = (
    current: Turn,
    by: "step" | "words" | "end",
    interrupted: Tool["interrupted"] = null,
  ) => {
    current.quiet = null;
    const running = current.pending.filter((index) => {
      const call = items[index];
      return (
        by !== "end" &&
        call?.type === "tool" &&
        (by === "step" || current.named || call.action === DRAW) &&
        call.outcome === null &&
        answers(call)
      );
    });
    for (const index of current.pending) {
      if (!running.includes(index)) {
        rest(index, interrupted);
      }
    }
    current.pending.splice(0, Infinity, ...running);
    current.passed = running.length;
  };
  /**
   * Starts timing the step at `index`, logged at `began`; `answers` tells
   * whether the engine logs more of it than a failure.
   */
  const start = (
    botId: bigint,
    index: number,
    answers: boolean,
    began: bigint,
  ) => {
    const clock: Clock = clocks.get(botId) ?? {
      steps: [],
      outcomes: [],
      began,
      sole: new Set(),
      faults: false,
      lost: false,
    };
    clocks.set(botId, clock);
    clock.began = began;
    clock.sole.clear();
    if (clock.outcomes.length >= clock.steps.length) {
      clock.steps.length = 0;
      clock.outcomes.length = 0;
      if (!clock.lost && !clock.faults) {
        clock.sole.add("error");
      }
      if (!clock.lost && answers) {
        clock.sole.add("result");
      }
    }
    if (answers) {
      clock.steps.push(index);
    } else {
      clock.faults = true;
    }
  };
  /**
   * Notes an outcome of the bot's steps, logged at `ended`. Returns how long
   * the latest step took when the outcome is surely its own.
   */
  const stop = (
    botId: bigint,
    outcome: Outcome,
    ended: bigint,
  ): { readonly elapsedMs?: number } => {
    const clock = clocks.get(botId);
    if (clock === undefined) {
      return {};
    }
    const own = clock.sole.has(outcome.kind);
    clock.sole.clear();
    clock.outcomes.push(outcome);
    if (outcome.kind === "error") {
      clock.lost ||= !own && clock.faults;
      clock.faults &&= !own;
    }
    return own && clock.began > 0n && ended >= clock.began
      ? { elapsedMs: Number(ended - clock.began) }
      : {};
  };
  /** Whether the step at `index` is a memory step that logs `ok` once done. */
  const remembers = (index: number): boolean => {
    const call = items[index];
    return call?.type === "tool" && call.detail?.scope !== undefined;
  };
  /**
   * Gives steps that overlapped a memory step their outcomes once all are in
   * and it is certain whose each is: they are the same, or all but one are
   * `ok` and that one is a result, which a memory step never logs, with one
   * other step to have logged it. Else none of the steps has a known outcome.
   */
  const share = ({ steps, outcomes, faults }: Clock) => {
    const complete = outcomes.length === steps.length;
    const failure = outcomes.find(({ kind }) => kind === "error");
    const ok = outcomes.find(
      ({ kind, text }) => kind === "result" && text === "ok",
    );
    const others = outcomes.filter(
      ({ kind, text }) => kind !== "result" || text !== "ok",
    );
    const known =
      complete &&
      (failure === undefined
        ? others.length === 0 ||
          (others.length === 1 &&
            steps.filter((index) => !remembers(index)).length === 1)
        : !faults &&
          outcomes.every(
            ({ kind, text }) => kind === "error" && text === failure.text,
          ));
    if (!complete && failure === undefined) {
      return;
    }
    for (const index of steps) {
      const call = items[index];
      if (call?.type !== "tool") {
        continue;
      }
      const [other] = others;
      const own = remembers(index) ? (ok ?? other) : (other ?? ok);
      if (known && own !== undefined) {
        const channel = parseChannelCommand(call.action) !== null;
        items[index] = {
          ...call,
          outcome: { ...own, channel },
          unclear: false,
        };
      } else {
        const settled = call.settled || complete;
        items[index] = { ...call, outcome: null, settled, unclear: true };
      }
    }
  };
  /** Marks steps whose results cannot be told apart. */
  const blur = (steps: readonly number[]) => {
    for (const index of steps) {
      const call = items[index];
      if (call?.type === "tool") {
        items[index] = { ...call, unclear: true };
      }
    }
  };
  /** Notes what the step just logged at `index` owes, or may still log. */
  const owe = (
    botId: bigint,
    index: number,
    action: string,
    { shell, silent }: ToolKind,
  ) => {
    const owed: Owed = owing.get(botId) ?? {
      steps: [],
      shell: false,
      raw: false,
      unclear: false,
      stray: new Set(),
      doubtful: false,
    };
    owing.set(botId, owed);
    if (silent) {
      owed.stray.add("error");
      // The notes of a chat go by the name of memory, and always logged a
      // result; older engines logged none for the other memory steps.
      if (action.startsWith("/memory ")) {
        owed.stray.add("result");
      }
      return;
    }
    owed.steps.push(index);
    owed.shell ||= shell !== null;
    owed.raw ||= shell === "raw";
    if (owed.unclear) {
      blur([index]);
    } else if (
      owed.shell &&
      (owed.steps.length > 1 || (owed.raw && owed.doubtful))
    ) {
      owed.unclear = true;
      blur(owed.steps);
    }
  };
  /**
   * Takes an outcome logged while the step at `at` waited, if any, off what
   * the bot's turn owes. True when it must not show, as whose it is cannot
   * be told.
   */
  const withheld = (
    botId: bigint,
    kind: Outcome["kind"],
    at: number | undefined,
  ): boolean => {
    const owed = owing.get(botId);
    if (owed === undefined) {
      return false;
    }
    if (!owed.unclear) {
      const own = at !== undefined && at === owed.steps.at(-1);
      if (!own && kind === "error") {
        return false;
      }
      if (own || !owed.shell) {
        owed.doubtful ||= owed.steps.length > 0 && owed.stray.has(kind);
        if (!(owed.shell && owed.raw && owed.doubtful)) {
          owed.steps.pop();
          owed.shell = false;
          return !own && owed.raw && at !== QUIET;
        }
      }
      // The one shell command ran on while a later step began, or this may
      // be the outcome of a silent step before an old `/run`.
      owed.unclear = true;
      blur(owed.steps);
    }
    if (kind === "error" && at === QUIET) {
      return false;
    }
    owed.steps.pop();
    if (owed.steps.length === 0 && !owed.raw) {
      owed.shell = false;
      owed.unclear = false;
    }
    // Withheld from a silent step, a failure must not leave it as done.
    if (kind === "error" && at !== undefined) {
      blur([at]);
    }
    return at !== QUIET;
  };
  /**
   * Gives the step that `event` names its outcome, whichever others run. The
   * bot's outcomes need no telling apart then, so what its steps owe by
   * their order is let go.
   */
  const finish = (
    { text, actorId, botId, callId, createdAtMs: ended }: ChatEvent,
    kind: Outcome["kind"],
  ) => {
    const current = turns.get(botId);
    if (current !== undefined) {
      current.named = true;
    }
    for (const index of owing.get(botId)?.steps ?? []) {
      const owed = items[index];
      if (owed?.type === "tool") {
        items[index] = { ...owed, unclear: false };
      }
    }
    owing.delete(botId);
    clocks.delete(botId);
    const call = calls.get(callId);
    if (call === undefined) {
      return;
    }
    const { step, index, began } = call;
    const channel = parseChannelCommand(step.action) !== null;
    const answered: Tool = {
      ...step,
      outcome: { kind, text, actorId, channel },
      ...(began > 0n && ended >= began
        ? { elapsedMs: Number(ended - began) }
        : {}),
    };
    if (index === QUIET) {
      calls.delete(callId);
      if (current?.quiet?.key === step.key) {
        current.quiet = null;
      }
      if (kind === "error") {
        if (current === undefined) {
          items.push(answered);
        } else {
          separate(current, answered);
        }
      }
      return;
    }
    if (tools.get(botId) === index) {
      tools.delete(botId);
    }
    const shown = items[index];
    if (shown?.type === "tool") {
      const { settled, interrupted } = shown;
      items[index] = { ...answered, settled, interrupted };
      if (kind === "result" && step.action === DRAW) {
        landing = step.key;
      }
    }
  };
  // A split with no tool call or approval after it (the call was invalid and
  // logged nothing, or is a quiet step that shows nothing) joins its words
  // back to the message before.
  const showSplit = (current: Turn) => {
    const split = current.split;
    if (split === null) {
      return;
    }
    current.split = null;
    const before = current.last;
    if (!split.separated) {
      before.end = null;
      before.endedAt = 0;
      return;
    }
    // The key must not repeat one of the turn's: a turn cut at the front
    // can start at the very event that marks its first split. A leading zero
    // sets it apart and still reads as the same cursor.
    const taken = current.segments.some(
      (segment) => items[segment.index]?.key === split.key,
    );
    const key = taken ? `0${split.key}` : split.key;
    const free =
      current.slot > before.index && items[current.slot] === null
        ? current.slot
        : -1;
    const next = reply(key, current);
    if (free === -1) {
      items.push(next);
    } else {
      items[free] = next;
    }
    current.last = {
      index: free === -1 ? items.length - 1 : free,
      start: split.start,
      end: null,
      endedAt: 0,
    };
    current.segments.push(current.last);
  };
  /**
   * Adds a tool call, approval, question, images, or a notice sent by the open
   * turn, ending the words before it, and keeps a place after it for the words
   * that follow; returns where `item` went, null for a place kept.
   */
  const separate = (current: Turn, item: Item | null): number => {
    // Images, questions, and notices may come in while a step still runs.
    if (
      item !== null &&
      item.type !== "images" &&
      item.type !== "ask" &&
      item.type !== "friend_question" &&
      item.type !== "notice"
    ) {
      settle(current, "step");
    }
    const segment = current.last;
    if (current.split === null && !current.splitBefore) {
      if (arrived(current) > segment.start) {
        // Logged before `ai_boundary`: the words split where pieces stopped.
        segment.end = arrived(current);
        segment.endedAt = now;
        current.split = {
          key: current.lastDelta,
          start: segment.end,
          separated: false,
        };
      } else {
        // No words yet, at the start or since a steered message: the reply
        // waits below the call instead of above it.
        const moved = items[segment.index] ?? null;
        items[segment.index] = null;
        segment.index = items.length + 1;
        items.push(item, moved);
        current.slot = -1;
        current.splitBefore = false;
        return items.length - 2;
      }
    }
    if (current.split !== null) {
      current.split.separated = true;
    }
    items.push(item, null);
    current.slot = items.length - 1;
    current.splitBefore = false;
    return items.length - 2;
  };
  /** Writes the texts and states of the turn's messages, from `source`. */
  const write = (
    current: Turn,
    source: string,
    from: number,
    last: Partial<Reply>,
    drop: boolean,
  ) => {
    // The key of a message left out, which the next one goes on under.
    let left: string | null = null;
    current.segments.forEach((segment, position) => {
      const item = items[segment.index];
      if (item?.type !== "reply") {
        return;
      }
      const text = source.slice(
        Math.max(0, segment.start - from),
        segment.end === null ? undefined : Math.max(0, segment.end - from),
      );
      const final = position === current.segments.length - 1;
      const key = left ?? item.key;
      if (
        (drop || !final) &&
        item.fallbacks.length === 0 &&
        !WORDS.test(text)
      ) {
        items[segment.index] = null;
        left = key;
        return;
      }
      left = null;
      // Every message but the latest ends at a step; the latest does once a
      // step follows its split.
      const beforeStep = !final || current.split?.separated === true;
      const { endedAt } = segment;
      items[segment.index] = final
        ? {
            ...item,
            key,
            text,
            beforeStep,
            ...last,
            endedAtMs:
              endedAt === 0 || last.state === undefined
                ? (last.endedAtMs ?? 0)
                : endedAt,
          }
        : {
            ...item,
            key,
            text,
            beforeStep,
            state: "done",
            endedAtMs: endedAt,
          };
    });
  };
  /** Ends the open turn; `stored` is the text of its `assistant` event. */
  const end = (
    key: string,
    botId: bigint,
    ending: Partial<Reply>,
    stored: string | null = null,
  ) => {
    const current = open(key, botId);
    const done = stored !== null;
    const interrupted =
      ending.state === "stopped" || ending.state === "failed"
        ? ending.state
        : null;
    // A quiet step its turn ended before shows, as any call cut short does.
    if (current.quiet !== null && interrupted !== null) {
      calls.delete(BigInt(current.quiet.key));
      separate(current, { ...current.quiet, settled: true, interrupted });
    }
    settle(current, "end", interrupted);
    const whole = done ? current.parts + stored : null;
    let source = current.streamed;
    let from = current.base;
    if (whole !== null) {
      // The complete text holds the pieces; one cut off at the front lines
      // up by where its pieces sit in it.
      const at =
        current.aligned || current.streamed === "" || whole === ""
          ? 0
          : whole.indexOf(current.streamed);
      if (at !== -1) {
        source = whole;
        from = current.aligned ? 0 : -at;
      }
    }
    const split = current.split;
    // Words after the last call get their message; a stop or failure shows
    // below the call even without any.
    if (split !== null && (!done || source.length + from > split.start)) {
      showSplit(current);
    }
    write(current, source, from, ending, done);
    turns.delete(botId);
    tools.delete(botId);
    owing.delete(botId);
    clocks.delete(botId);
  };
  const failed: Partial<Reply> = { state: "failed", code: "" };
  /** Shows the end of command `job`, once; returns where. */
  const showJob = (
    job: number,
    line: Pick<JobEnd, "key" | "botId" | "state" | "name" | "tookMs">,
  ): number => {
    const known = jobs.get(job);
    if (known !== undefined) {
      return known;
    }
    items.push({
      type: "job",
      job,
      ...line,
      createdAtMs: now,
      woke: false,
      replyFailed: false,
    });
    jobs.set(job, items.length - 1);
    return items.length - 1;
  };
  /**
   * Where the cause of a turn is that names the event `key`, or -1. It is
   * right before the turn, but for the end of a command of another bot.
   */
  const causeAt = (key: string): number => {
    const job = jobCauses.get(key);
    if (job !== undefined) {
      return job;
    }
    const at = items.findLastIndex((item) => item?.type !== "job");
    return key !== "" && items[at]?.key === key ? at : -1;
  };

  const take = (event: ChatEvent) => {
    // "bot" and "session" events are roster bookkeeping, "ai_screen" tells
    // the floating screen what to show, "channel" messages stay on their
    // platform, and "chat_rewound" and "chat_restored" tell of messages that
    // show no longer or again; none is conversation here.
    if (
      event.sessionId !== sessionId ||
      event.kind === "bot" ||
      event.kind === "session" ||
      event.kind === "ai_screen" ||
      event.kind === "channel" ||
      event.kind === "chat_react" ||
      event.kind === "chat_rewound" ||
      event.kind === "chat_restored"
    ) {
      return;
    }
    const key = event.cursor.toString();
    const { kind, text, actorId, approvalId, botId } = event;
    if (kind === "job_state") {
      // Logged by itself, also between events that belong together.
      const news = parseJobState(text);
      if (news !== null && hasEnded(news.state)) {
        const { id, state, name } = news;
        now = Number(event.createdAtMs);
        showJob(id, { key, botId, state, name, tookMs: tookMs(news) });
      }
      return;
    }
    landing = "";
    const batched = previous === "ai_started";
    const prior = previous;
    previous = kind;
    now = Number(event.createdAtMs);
    switch (kind) {
      case "context_compacted":
        items.push({ type: "context_compacted", key, createdAtMs: now });
        break;
      case "import_user_part":
      case "import_assistant_part":
        imported = prior === kind ? imported + text : text;
        break;
      case "import_user":
      case "import_assistant":
        items.push({
          type: kind,
          key,
          botId,
          actorId,
          text: prior === `${kind}_part` ? imported + text : text,
          images: event.imageCount,
          createdAtMs: now,
        });
        imported = "";
        break;
      case "user": {
        const readers = readersOf(text, botId, participants);
        // Stored direct messages addressed to another bot predate reference-
        // only mentions. Read their commands using the recorded respondent,
        // without interpreting a new own-bot reference as a guest command.
        const legacy =
          readers === undefined &&
          participants?.[0]?.part === "own" &&
          participants[0].id !== Number(botId)
            ? draftAddresses(text, participants)
            : null;
        const typed =
          legacy?.valid === true &&
          legacy.tokens.length > 0 &&
          legacy.tokens.every(
            ({ target }) => target !== "all" && target.id === Number(botId),
          )
            ? text.slice(legacy.end)
            : unmentioned(text, readers);
        channelCommand = parseChannelCommand(typed) !== null;
        // A node action goes to one bot; addressed to several, it is chat.
        const to =
          readers === undefined ? undefined : recipientsOf(text, readers);
        const command = parseAction(typed) !== null && (to?.length ?? 1) === 1;
        items.push({
          type: kind,
          key,
          kind,
          text,
          actorId,
          botId,
          command,
          images: event.imageCount,
          files: event.fileCount,
          replyTo: event.replyTo,
          createdAtMs: now,
        });
        if (!command) {
          items.push(null);
          below.set(key, { index: items.length - 1, botId });
        }
        break;
      }
      case "reminder":
      case "check_back":
      case "scheduled":
      case "assignment":
      case "bot_message":
      case "report":
      case "friend_result":
        items.push({
          type: "automation",
          key,
          kind,
          text,
          replyFailed: false,
          createdAtMs: now,
        });
        break;
      case "job_done": {
        const done = parseJobDone(text);
        if (done === null) {
          items.push({ type: "note", key, kind, text, actorId });
          break;
        }
        const { id, state } = done;
        jobCauses.set(
          key,
          showJob(id, { key, botId, state, name: null, tookMs: null }),
        );
        break;
      }
      case "notice":
      case "notice_sent": {
        const read = parseNotice(text);
        const notice: Item =
          read === null
            ? { type: "note", key, kind, text, actorId }
            : {
                type: "notice",
                key,
                direction: kind === "notice" ? "in" : "out",
                by: botId,
                ...read,
                woke: false,
                replyFailed: false,
              };
        // One sent is a step of its turn. One that comes in is not: the words
        // of a reply being written go on above it.
        const current = kind === "notice" ? undefined : turns.get(botId);
        if (current === undefined) {
          items.push(notice);
        } else {
          separate(current, notice);
        }
        break;
      }
      case "ai_started":
        if (!batched) {
          // A wake and its start are committed together. A turn can split
          // into several replies around tool calls before it fails.
          trigger = causeAt(text);
          const cause = items[trigger];
          if (cause?.type === "notice" || cause?.type === "job") {
            items[trigger] = { ...cause, woke: true };
          }
          // The engine ends every turn of a batch before the next batch
          // starts; one left open was cut off.
          for (const cut of [...turns.keys()]) {
            end(key, cut, failed);
          }
        } else if (turns.has(botId)) {
          // One turn per bot at a time.
          end(key, botId, failed);
        }
        owing.delete(botId);
        clocks.delete(botId);
        begin(key, event.cursor, botId, true, trigger);
        break;
      case "ai_delta": {
        const current = open(key, botId);
        settle(current, "words");
        current.streamed += text;
        current.lastDelta = key;
        if (current.split !== null && arrived(current) > current.split.start) {
          showSplit(current);
        }
        break;
      }
      case "ai_boundary": {
        if (!BOUNDARY.test(text)) {
          break;
        }
        const offset = Number(text);
        const current = open(key, botId);
        settle(current, "words");
        if (!current.aligned) {
          // Held-back words may still be on their way; at most they shift
          // where a turn cut at the front starts.
          align(current, Math.max(0, offset - current.streamed.length));
        }
        if (current.split !== null && offset > current.split.start) {
          showSplit(current);
        }
        const segment = current.last;
        if (current.split === null && offset > segment.start) {
          segment.end = offset;
          segment.endedAt = now;
          current.split = { key, start: offset, separated: false };
          current.splitBefore = true;
        }
        break;
      }
      case "ai_steered": {
        const match = STEERED.exec(text);
        if (match === null) {
          break;
        }
        const offset = Number(match[2]);
        const current = open(key, botId);
        if (!current.aligned) {
          align(current, Math.max(0, offset - current.streamed.length));
        }
        // Words after the latest step and before the message stay below
        // the step.
        if (current.split !== null && offset > current.split.start) {
          showSplit(current);
        }
        const message = match[1] ?? "";
        const place = below.get(message);
        // A message not in the log or asking another bot leaves the words
        // where they are.
        if (place?.botId !== botId) {
          break;
        }
        const cursor = BigInt(message);
        if (cursor < current.turn) {
          lower(cursor, current.turn);
        }
        below.delete(message);
        // So does one above where the turn now shows (cut at the front).
        if (place.index <= current.last.index) {
          break;
        }
        // Words still to come follow the message, not a step before it.
        current.split = null;
        current.splitBefore = false;
        const segment = current.last;
        if (offset > segment.start) {
          segment.end = offset;
          segment.endedAt = now;
          current.last = {
            index: place.index,
            start: offset,
            end: null,
            endedAt: 0,
          };
          current.segments.push(current.last);
          items[place.index] = reply(key, current);
        } else {
          // Nothing said since the step or start before: that message
          // moves below the steered one.
          items[place.index] = items[segment.index] ?? null;
          items[segment.index] = null;
          segment.index = place.index;
          segment.end = null;
          segment.endedAt = 0;
        }
        break;
      }
      case "ai_fallback": {
        const match = FALLBACK.exec(text);
        if (match === null) {
          items.push({ type: "note", key, kind, text, actorId });
          break;
        }
        const current = open(key, botId);
        const index = current.last.index;
        const item = items[index];
        if (item?.type === "reply") {
          const fallback: Fallback = {
            provider: match[1] === "codex" ? "codex" : "claude",
            account: match[2] ?? "",
          };
          items[index] = {
            ...item,
            fallbacks: [...item.fallbacks, fallback],
          };
        }
        break;
      }
      case "assistant_part":
        open(key, botId).parts += text;
        break;
      case "assistant":
        end(key, botId, { state: "done", endedAtMs: now }, text);
        break;
      case "ai_cancelled":
        end(key, botId, { state: "stopped", actorId, endedAtMs: now });
        break;
      case "ai_failed": {
        const cause = turns.get(botId)?.trigger ?? -1;
        const note = items[cause];
        if (
          note?.type === "automation" ||
          note?.type === "notice" ||
          note?.type === "job"
        ) {
          items[cause] = { ...note, replyFailed: true };
        }
        end(key, botId, { state: "failed", code: text, endedAtMs: now });
        break;
      }
      case "assistant_images": {
        const images: Item = {
          type: "images",
          key,
          botId,
          text,
          images: event.imageCount,
          createdAtMs: now,
        };
        const current = turns.get(botId);
        if (current === undefined) {
          items.push(images);
        } else {
          separate(current, images);
        }
        break;
      }
      case "ai_tool": {
        const { action, detail } = parseToolLabel(text);
        const call: Tool = {
          type: "tool",
          key,
          botId,
          action,
          ...(detail === null ? {} : { detail }),
          outcome: null,
          settled: false,
          interrupted: null,
          unclear: false,
        };
        const current = turns.get(botId);
        let index = QUIET;
        if (current === undefined) {
          items.push(call);
          index = items.length - 1;
          tools.set(botId, index);
          loose.set(botId, [...(loose.get(botId) ?? []), index]);
          if (quiet(action)) {
            silent.add(key);
          }
        } else if (quiet(action)) {
          // A quiet step splits nothing while it runs or once it answers:
          // the words go on in the same message.
          settle(current, "step");
          current.quiet = call;
          tools.delete(botId);
        } else {
          index = separate(current, call);
          tools.set(botId, index);
          current.pending.push(index);
        }
        // Providers report web steps at completion. Match their outcomes,
        // but the log has no start time from which to measure a duration.
        const began = action.startsWith("/web ") ? 0n : event.createdAtMs;
        calls.set(event.cursor, { step: call, index, began });
        start(botId, index, answers(call), began);
        owe(botId, index, action, toolKind(action));
        break;
      }
      case "approval_requested": {
        const current = turns.get(botId);
        const approval: Approval = {
          type: "approval",
          key,
          approvalId,
          action: text,
          requestedBy: actorId,
          byBot: current !== undefined,
          decision: null,
          outcome: null,
        };
        if (current === undefined) {
          items.push(approval);
          approvals.set(approvalId, items.length - 1);
        } else {
          approvals.set(approvalId, separate(current, approval));
        }
        break;
      }
      case "friend_question": {
        const read = parseFriendQuestion(text);
        if (read === null) break;
        const asks: Item = { type: "friend_question", key, botId, ...read };
        const current = turns.get(botId);
        if (current === undefined) items.push(asks);
        else separate(current, asks);
        break;
      }
      case "ask_requested": {
        if (botId === 0n) {
          // One that moved away and came back shows where it is now.
          const before = asked.get(text);
          if (before !== undefined) items[before.index] = null;
          items.push({ type: "friend_ask", key, requestId: text });
          asked.set(text, { index: items.length - 1, key });
          break;
        }
        const current = turns.get(botId);
        if (current === undefined) {
          items.push(null);
          asked.set(text, { index: items.length - 1, key });
        } else {
          asked.set(text, { index: separate(current, null), key });
        }
        break;
      }
      case "ask_resolved": {
        const resolved = parseResolved(text);
        if (resolved === null || botId === 0n) {
          break;
        }
        const place = asked.get(resolved.requestId);
        const ask: Item = {
          type: "ask",
          key: place?.key ?? key,
          botId,
          resolved,
          cursor: event.cursor,
          actorId,
        };
        const current = turns.get(botId);
        if (place !== undefined) {
          items[place.index] = ask;
        } else if (current === undefined) {
          items.push(ask);
        } else {
          separate(current, ask);
        }
        break;
      }
      case "approval_approved":
      case "approval_denied": {
        const approve = kind === "approval_approved";
        const expired = !approve && text === "expired";
        if (!update(approvalId, { decision: { approve, actorId, expired } })) {
          items.push({ type: "note", key, kind, text, actorId });
        }
        break;
      }
      case "result":
      case "error": {
        if (approvalId === 0n && event.callId !== 0n) {
          finish(event, kind);
          break;
        }
        // Without a name, an outcome answers the latest call of the bot that
        // ran it. A quiet step that failed shows like any call; one that
        // answered stays out of sight.
        const step = approvalId === 0n ? turns.get(botId) : undefined;
        if (step !== undefined && !step.named) {
          for (const index of step.pending.splice(0, step.passed)) {
            rest(index, null);
          }
          step.passed = 0;
        }
        const at = approvalId === 0n ? tools.get(botId) : undefined;
        const call = at === undefined ? undefined : items[at];
        const waiting = (step?.quiet ?? null) === null ? at : QUIET;
        const answer: Outcome = { kind, text, actorId, channel: false };
        const timed =
          approvalId === 0n ? stop(botId, answer, event.createdAtMs) : {};
        const hidden = approvalId === 0n && withheld(botId, kind, waiting);
        const clock = approvalId === 0n ? clocks.get(botId) : undefined;
        if (
          clock !== undefined &&
          clock.steps.length > 1 &&
          clock.outcomes.length <= clock.steps.length &&
          clock.steps.some(remembers)
        ) {
          share(clock);
          if (clock.outcomes.length === clock.steps.length) {
            tools.delete(botId);
            owing.delete(botId);
            if (step !== undefined) {
              step.quiet = null;
            }
          }
          break;
        }
        if (hidden) {
          break;
        }
        if (step !== undefined && step.quiet !== null) {
          if (kind === "error") {
            separate(step, { ...step.quiet, outcome: answer, ...timed });
          }
          step.quiet = null;
          break;
        }
        if (at !== undefined && call?.type === "tool") {
          const { agent, silent } = toolKind(call.action);
          if (agent && silent && kind === "result" && text !== "ok") {
            // A memory or document step answers `ok` at most: this is the
            // late result of a step that ran at the same time.
            break;
          }
          const channel = parseChannelCommand(call.action) !== null;
          items[at] = { ...call, outcome: { ...answer, channel }, ...timed };
          tools.delete(botId);
          break;
        }
        const index = approvalId === 0n ? undefined : approvals.get(approvalId);
        const approval = index === undefined ? undefined : items[index];
        const channel =
          approval?.type === "approval"
            ? parseChannelCommand(approval.action) !== null
            : channelCommand;
        const outcome = { ...answer, channel };
        if (approvalId === 0n || !update(approvalId, { outcome })) {
          const item: Item = { type: "outcome", key, ...outcome };
          // A tool call refused before it was logged still ends the words
          // before it.
          const current = turns.get(botId);
          if (current === undefined) {
            items.push(item);
          } else {
            separate(current, item);
          }
        }
        break;
      }
      default:
        items.push({ type: "note", key, kind, text, actorId });
    }
  };

  return {
    take,
    items: () => {
      // The open turns show as they stand, on a copy: the next event goes on
      // from the log alone.
      const read = items;
      items = read.slice();
      for (const turn of turns.values()) {
        const segments = turn.segments.map((segment) => ({ ...segment }));
        const last = segments[turn.segments.indexOf(turn.last)] ?? turn.last;
        const current: Turn = { ...turn, segments, last };
        // The reply waits below its latest step until words follow it.
        if (current.split?.separated === true) {
          showSplit(current);
        }
        write(current, current.streamed, current.base, {}, false);
      }
      const shown: Item[] = [];
      for (const item of items) {
        if (
          item === null ||
          (item.type === "tool" &&
            silent.has(item.key) &&
            item.outcome?.kind !== "error" &&
            item.interrupted === null)
        ) {
          continue;
        }
        shown.push(item);
        if (item.type === "tool" && item.action === DRAW) {
          const picture = pictureOf(item, landing === item.key);
          if (picture !== null) {
            shown.push(picture);
          }
        }
      }
      items = read;
      return shown;
    },
  };
}

/** The conversation of `events`; see `readLog`. */
export function buildTimeline(
  events: readonly ChatEvent[],
  sessionId: bigint,
  participants?: readonly Participant[],
): readonly Item[] {
  const log = readLog(sessionId, participants);
  events.forEach(log.take);
  return log.items();
}

/**
 * The timeline of a chat as its log grows, always what `buildTimeline` makes
 * of it. Only the events added since the last time are read, so a piece of a
 * reply costs the same however long the chat; a log that changed in any other
 * way, such as one compacted as a reply ends, is read again. An item that
 * came out as before stays the same object, and a log with nothing new for
 * the chat gives the same list.
 */
export class Timeline {
  #sessionId: bigint | null = null;
  #members: readonly Participant[] | undefined;
  #events: readonly ChatEvent[] = [];
  #log: Reader | null = null;
  #items: readonly Item[] = [];
  readonly #participants = new Kept<readonly Participant[] | undefined>();
  readonly #kept = new KeptList<Item>(({ key }) => key);

  of(
    events: readonly ChatEvent[],
    sessionId: bigint,
    participants?: readonly Participant[],
  ): readonly Item[] {
    const own = events.filter((event) => event.sessionId === sessionId);
    const members = this.#participants.of(participants);
    const known = this.#events;
    let log = this.#log;
    let from = known.length;
    if (
      log === null ||
      this.#sessionId !== sessionId ||
      this.#members !== members ||
      !known.every((event, at) => event === own[at])
    ) {
      log = readLog(sessionId, members);
      from = 0;
    } else if (own.length === from) {
      return this.#items;
    }
    for (const event of own.slice(from)) {
      log.take(event);
    }
    this.#sessionId = sessionId;
    this.#members = members;
    this.#events = own;
    this.#log = log;
    this.#items = this.#kept.of(log.items());
    return this.#items;
  }
}

/**
 * The latest message of each open AI turn of the session, in timeline
 * order: one per bot answering now, several while members addressed
 * together answer at once.
 */
export function openReplies(items: readonly Item[]): readonly Reply[] {
  return items.filter(
    (item): item is Reply =>
      item.type === "reply" && item.state === "streaming",
  );
}

/** The latest open turn's reply, or null when none is open. */
export function openReply(items: readonly Item[]): Reply | null {
  return openReplies(items).at(-1) ?? null;
}

/** An open turn's reply that has nothing to show yet. */
function unsaid(item: Item): boolean {
  return (
    item.type === "reply" &&
    item.state === "streaming" &&
    item.text === "" &&
    item.fallbacks.length === 0
  );
}

/** A tool call or approved action still running, or an approval waiting. */
export function underWay(item: Item | undefined): boolean {
  switch (item?.type) {
    case "tool":
      return item.outcome === null && !item.settled;
    case "approval":
      return (
        item.decision === null ||
        (item.decision.approve && item.outcome === null)
      );
    default:
      return false;
  }
}

/** What the session is doing now, for the header and the busy indicator. */
export type Activity = "idle" | "replying" | "waiting" | "running";

export function activityOf(items: readonly Item[]): Activity {
  if (items.some((item) => item.type === "approval" && !item.decision)) {
    return "waiting";
  }
  // A reply with nothing yet waits on what came before it. A notice and the
  // end of a background command say nothing about what the chat is doing, nor
  // does a picture that its step does not.
  const last = items.findLast(
    (item) =>
      item.type !== "notice" &&
      item.type !== "job" &&
      item.type !== "picture" &&
      item.type !== "friend_ask" &&
      item.type !== "friend_question" &&
      item.type !== "context_compacted" &&
      !unsaid(item),
  );
  // Any open turn's call still running, even while another turn speaks.
  const open = openReplies(items);
  const speaking = new Set(open.map((reply) => reply.botId));
  if (
    underWay(last) ||
    items.some(
      (item) =>
        item.type === "tool" && speaking.has(item.botId) && underWay(item),
    )
  ) {
    return "running";
  }
  if (open.length > 0) {
    return "replying";
  }
  // Node commands get a result or an error event, never a reply. Plain chat
  // is only answered by an open turn: a message whose turn never started
  // (engine restart, revoked sender, conflict) leaves the session idle.
  if (last?.type === "user" && last.command) {
    return "running";
  }
  return "idle";
}
