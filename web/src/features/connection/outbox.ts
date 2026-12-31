/**
 * The chat messages this device sent that the event log does not show yet,
 * so the app can show them at once (an exception to ADR 0018 item 3, for
 * chat messages only). In the memory of this page only, never stored.
 *
 * The protocol does not name the message an event or a refusal is about.
 * The engine stores a message's text exactly as sent, under this device as
 * actor, and one session's messages in the order they arrived, except a node
 * command, which it stores only once the replies before it ended. So the
 * oldest message on its way with the same session, text, number of images and
 * files, and message answered is the one a `user` event is about. A refusal is attributed only
 * when no other message or decision could have caused it.
 */
import type { Event } from "../../generated/croffle/v1/envelope_pb";
import { problemText } from "./problems";
import type {
  ModelOverride,
  PendingSend,
  ProblemKey,
  SentFile,
  SentImage,
} from "./types";

/**
 * Where the IDs of pending messages start. They stand in for the cursor of a
 * message's event, after every cursor an engine will ever reach.
 */
const FIRST_ID = 2n ** 62n;

/** The `n`th ID for what has no event, for a list of its own. */
export function pendingId(n: number): bigint {
  return FIRST_ID + BigInt(n);
}

/** Whether `id` is a pending message's rather than an event's cursor. */
export function isPendingId(id: bigint): boolean {
  return id >= FIRST_ID;
}

/**
 * Whether `text` may be a node command, which can wait for a whole reply
 * before the engine stores it. A guess on the safe side: without the
 * participants, what follows a group's mentions is not known.
 */
const MAYBE_COMMAND = /(?:^|\s)\/(?:run|read|write|computer)[@\s]/u;

const encoder = new TextEncoder();
const decoder = new TextDecoder();

/** Refusals that always come before the message is stored. */
const EARLY: Readonly<Record<string, true>> = { invalid: true, limited: true };

export interface Outgoing {
  readonly id: bigint;
  readonly sessionId: bigint;
  readonly text: string;
  readonly override: ModelOverride | undefined;
  readonly images: readonly SentImage[];
  readonly imageCount: number;
  readonly files: readonly SentFile[];
  /** The cursor of the message it answers, or 0. */
  readonly replyTo: bigint;
  sentAtMs: number;
  /**
   * `uploading`: the images and files of a retry are on their way. `failed`: the engine
   * refused it, or the connection broke before the engine told of it.
   */
  state: "uploading" | "sending" | "failed";
  /** Why it failed; null while it did not. */
  problem: ProblemKey | null;
  /** Sent on the connection open now, the only one to tell of a refusal. */
  live: boolean;
  /** Its event's cursor, once received; it still shows until published. */
  cursor: bigint | null;
}

/** What a refusal may be about: a message, or a decision by approval ID. */
type Suspect = Outgoing | bigint;

export interface Refusal {
  readonly suspects: Set<Suspect>;
  readonly problem: ProblemKey;
  /**
   * The user need not be told of it apart from the messages: the one it is
   * about says so itself, or one has been sent since.
   */
  told: boolean;
}

function within(inner: Refusal, outer: Refusal): boolean {
  for (const suspect of inner.suspects) {
    if (!outer.suspects.has(suspect)) return false;
  }
  return true;
}

export class Outbox {
  /** Oldest first; a retry counts as sent when it is retried. */
  #sends: Outgoing[] = [];
  #lastId = FIRST_ID;
  #shown: readonly PendingSend[] | null = [];
  #confirmed: ReadonlyMap<string, string> = new Map();
  /** Stored messages of this connection that can still fail. */
  #running: Outgoing[] = [];
  /** Decisions of this connection whose outcome is not logged yet. */
  readonly #decisions = new Set<bigint>();
  /** Refusals not attributed yet, each with what is left to blame. */
  #refusals: Refusal[] = [];
  /**
   * The latest refusal, while it may be about a message, and the newest
   * message as it came.
   */
  #latest: { readonly refusal: Refusal; readonly lastId: bigint } | null = null;

  /** For the snapshot; the same array until something in it changes. */
  get shown(): readonly PendingSend[] {
    this.#shown ??= this.#sends.map(({ problem, ...sent }) => ({
      id: sent.id,
      sessionId: sent.sessionId,
      text: sent.text,
      images: sent.images,
      imageCount: sent.imageCount,
      files: sent.files,
      replyTo: sent.replyTo,
      sentAtMs: sent.sentAtMs,
      state: sent.state === "failed" ? "failed" : "sending",
      get problem() {
        return problem && problemText(problem);
      },
    }));
    return this.#shown;
  }

  /** The pending ID each published message was shown with, by its cursor. */
  get confirmed(): ReadonlyMap<string, string> {
    return this.#confirmed;
  }

  add(
    sessionId: bigint,
    text: string,
    override: ModelOverride | undefined,
    images: readonly SentImage[],
    imageCount: number,
    files: readonly SentFile[],
    replyTo: bigint,
  ): Outgoing {
    this.#lastId += 1n;
    const sent: Outgoing = {
      id: this.#lastId,
      sessionId,
      // As its event brings it back, without what UTF-8 cannot carry.
      text: decoder.decode(encoder.encode(text)),
      override,
      images,
      imageCount,
      files,
      replyTo,
      sentAtMs: Date.now(),
      state: "sending",
      problem: null,
      live: true,
      cursor: null,
    };
    this.#sends.push(sent);
    this.#shown = null;
    return sent;
  }

  /** Takes a failed message up again; null when there is none. */
  resume(id: bigint): Outgoing | null {
    const sent = this.#sends.find((entry) => entry.id === id);
    if (sent?.state !== "failed" || sent.cursor !== null) {
      return null;
    }
    this.#sends = [...this.#sends.filter((entry) => entry !== sent), sent];
    this.#move();
    sent.state = "uploading";
    sent.problem = null;
    sent.sentAtMs = Date.now();
    this.#shown = null;
    return sent;
  }

  /** Whether `sent` still waits for its uploads, to be sent with them. */
  waits(sent: Outgoing): boolean {
    return (
      sent.state === "uploading" &&
      sent.cursor === null &&
      this.#sends.includes(sent)
    );
  }

  /** The retried message was handed to the connection. */
  resent(sent: Outgoing): void {
    sent.state = "sending";
    sent.live = true;
  }

  fail(sent: Outgoing, problem: ProblemKey): void {
    sent.state = "failed";
    sent.problem = problem;
    sent.live = false;
    this.#shown = null;
  }

  discard(id: bigint): void {
    this.#sends = this.#sends.filter(
      (sent) => sent.id !== id || sent.state !== "failed",
    );
    this.#shown = null;
  }

  decided(approvalId: bigint): void {
    this.#decisions.add(approvalId);
  }

  /** Matches a `user` event of this device with the message it stores. */
  store(event: Event): void {
    const { sessionId, text, imageCount, fileCount, replyTo, cursor } = event;
    const same = this.#sends.filter(
      (sent) =>
        sent.cursor === null &&
        sent.sessionId === sessionId &&
        sent.imageCount === imageCount &&
        sent.files.length === fileCount &&
        sent.replyTo === replyTo &&
        sent.text === text,
    );
    // One given up on may turn up late, but never instead of one on its way.
    const sent = same.find(({ state }) => state === "sending") ?? same[0];
    if (sent === undefined) {
      return;
    }
    sent.cursor = cursor;
    if (this.#latest !== null && sent.id > this.#latest.lastId) {
      this.#move();
    }
    if (sent.live) {
      this.#running.push(sent);
      // A refusal comes after everything its message stored.
      this.#clear(sent);
    }
  }

  /**
   * The turn that started at `started` ended, the last one open in its
   * session: the messages it answered can no longer fail.
   */
  answered(sessionId: bigint, started: bigint): void {
    this.#finish(
      (sent) =>
        sent.sessionId === sessionId &&
        sent.cursor !== null &&
        sent.cursor < started,
    );
  }

  /**
   * A node action was settled or waits for approval, as `event` tells; `own`
   * when this device did it. A decision another device was quicker with is
   * still to be refused.
   */
  acted({ kind, sessionId, approvalId }: Event, own: boolean): void {
    if (
      own &&
      kind !== "approval_requested" &&
      this.#decisions.delete(approvalId)
    ) {
      this.#clear(approvalId);
    }
    this.#finish(
      (sent) => sent.sessionId === sessionId && MAYBE_COMMAND.test(sent.text),
    );
  }

  /** The engine refused something this connection sent; `told` may follow. */
  refused(code: string, problem: ProblemKey): Refusal {
    const suspects = new Set<Suspect>(this.#decisions);
    for (const sent of this.#sends) {
      if (sent.live && sent.cursor === null) suspects.add(sent);
    }
    if (EARLY[code] !== true) {
      for (const sent of this.#running) suspects.add(sent);
    }
    const refusal = { suspects, problem, told: false };
    this.#latest = [...suspects].some((suspect) => typeof suspect !== "bigint")
      ? { refusal, lastId: this.#lastId }
      : null;
    this.#refusals.push(refusal);
    this.#attribute();
    return refusal;
  }

  /** The connection ended: nothing more is heard of what it carried. */
  closed(): void {
    for (const sent of this.#sends) sent.live = false;
    this.#running = [];
    this.#decisions.clear();
    this.#refusals = [];
    this.#latest = null;
  }

  /**
   * A new connection replayed what was missed. A message it did not hold is
   * lost, unless it may be a command waiting for the open reply to end.
   */
  replayed(
    replying: (sessionId: bigint) => boolean,
    problem: ProblemKey,
  ): void {
    for (const sent of this.#sends) {
      if (
        sent.state === "sending" &&
        sent.cursor === null &&
        !(MAYBE_COMMAND.test(sent.text) && replying(sent.sessionId))
      ) {
        this.fail(sent, problem);
      }
    }
  }

  /**
   * Messages of a chat were taken back at `cursor`. Those stored before can
   * no longer fail. Returns the ones still on their way: one the engine
   * stored and took back before this device read of it gets no event any
   * more, which nothing tells apart from one it has yet to store.
   */
  rewound(sessionId: bigint, cursor: bigint): readonly Outgoing[] {
    this.#finish(
      (sent) =>
        sent.sessionId === sessionId &&
        sent.cursor !== null &&
        sent.cursor < cursor,
    );
    return this.#sends.filter(
      (sent) =>
        sent.sessionId === sessionId &&
        sent.state === "sending" &&
        sent.cursor === null,
    );
  }

  /**
   * Gives up on those of `sends` that are still on their way since; whether
   * there was one. A late event still finds its message (`store`).
   */
  expire(
    sends: readonly { readonly sent: Outgoing; readonly sentAtMs: number }[],
    problem: ProblemKey,
  ): boolean {
    const lost = sends.filter(
      ({ sent, sentAtMs }) =>
        sent.state === "sending" &&
        sent.cursor === null &&
        sent.sentAtMs === sentAtMs &&
        this.#sends.includes(sent),
    );
    for (const { sent } of lost) this.fail(sent, problem);
    return lost.length > 0;
  }

  /** The log starts over: the cursors known so far mean nothing in it. */
  restart(): void {
    this.publish();
    this.#confirmed = new Map();
  }

  clear(): void {
    this.closed();
    this.#sends = [];
    this.#confirmed = new Map();
    this.#shown = null;
  }

  /** The events received so far now show, in place of their messages. */
  publish(): void {
    const stored = this.#sends.filter(({ cursor }) => cursor !== null);
    if (stored.length === 0) {
      return;
    }
    this.#confirmed = new Map([
      ...this.#confirmed,
      ...stored.map((sent) => [String(sent.cursor), String(sent.id)] as const),
    ]);
    this.#sends = this.#sends.filter(({ cursor }) => cursor === null);
    this.#shown = null;
  }

  /** The user went on past the latest refusal of a message. */
  #move(): void {
    if (this.#latest !== null) {
      this.#latest.refusal.told = true;
      this.#latest = null;
    }
  }

  #finish(done: (sent: Outgoing) => boolean): void {
    const finished = this.#running.filter(done);
    if (finished.length > 0) {
      this.#running = this.#running.filter((sent) => !finished.includes(sent));
      for (const sent of finished) this.#clear(sent);
    }
  }

  /** `suspect` went well after all: earlier refusals were of others. */
  #clear(suspect: Suspect): void {
    for (const { suspects } of this.#refusals) suspects.delete(suspect);
    this.#attribute();
  }

  /** Fails what is proven refused: as many refusals as there are suspects. */
  #attribute(): void {
    for (;;) {
      const proven = this.#refusals.find(
        (refusal) =>
          this.#refusals.filter((other) => within(other, refusal)).length >=
          refusal.suspects.size,
      );
      if (proven === undefined) {
        return;
      }
      const messages = [...proven.suspects].filter(
        (suspect) => typeof suspect !== "bigint",
      );
      // Each of them shows it, unless a decision or a stored one is to blame.
      const shown =
        proven.suspects.size > 0 &&
        messages.length === proven.suspects.size &&
        messages.every(({ cursor }) => cursor === null);
      for (const refusal of this.#refusals) {
        if (!within(refusal, proven)) continue;
        refusal.told ||= shown;
        if (messages.length === 0 && this.#latest?.refusal === refusal) {
          this.#latest = null;
        }
      }
      this.#refusals = this.#refusals.filter((other) => !within(other, proven));
      for (const suspect of proven.suspects) {
        for (const { suspects } of this.#refusals) suspects.delete(suspect);
        if (typeof suspect === "bigint") {
          this.#decisions.delete(suspect);
        } else if (suspect.cursor === null) {
          this.fail(suspect, proven.problem);
        } else {
          this.#running = this.#running.filter((sent) => sent !== suspect);
        }
      }
    }
  }
}
