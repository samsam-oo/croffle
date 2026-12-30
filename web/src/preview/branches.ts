import { create } from "@bufbuild/protobuf";

import { takenBack } from "../features/chat/takenBack";
import type {
  Branches,
  ChatEvent,
  ChatRoom,
  ChatRoot,
} from "../features/connection";
import { RequestError } from "../features/connection/http";
import { NEW_CHAT_TITLE, PRIMARY_TITLE } from "../features/connection/tree";
import { hasEnded, parseJobState } from "../features/jobs/jobs";
import { EventSchema } from "../generated/croffle/v1/envelope_pb";

/**
 * Design preview only: forks and messages taken back on the fixture log, as
 * the engine does them. The preview has no paged history, so what a fork
 * copied is in the log as well.
 */
export interface BranchLog {
  readonly chats: readonly ChatRoom[];
  readonly events: readonly ChatEvent[];
  readonly order: readonly ChatRoot[];
  /** What each rewind that can still be undone took, by its event's cursor. */
  readonly taken: ReadonlyMap<bigint, readonly ChatEvent[]>;
}

const invalid = () => new RequestError(400, "invalid");
const conflict = () => new RequestError(409, "conflict");

const ENDINGS: readonly string[] = ["assistant", "ai_cancelled", "ai_failed"];
const MESSAGES: readonly string[] = ["user", "assistant_images", ...ENDINGS];
const REWRITES: readonly string[] = ["chat_rewound", "chat_restored"];

/** Tells that a background command still runs, which only its own chat does. */
function runs({ kind, text }: ChatEvent): boolean {
  if (kind !== "job_state") return false;
  const job = parseJobState(text);
  return job === null || !hasEnded(job.state);
}

function add(
  events: readonly ChatEvent[],
  kind: string,
  chat: ChatRoom,
  text: string,
): ChatEvent {
  return create(EventSchema, {
    cursor: (events.at(-1)?.cursor ?? 0n) + 1n,
    kind,
    sessionId: BigInt(chat.id),
    botId: BigInt(chat.botId),
    actorId: 1n,
    createdAtMs: BigInt(Date.now()),
    text,
  });
}

/** Copies chat `sessionId` up to the message at `cursor`, or all of it for 0. */
export function fork(
  log: BranchLog,
  sessionId: bigint,
  cursor: bigint,
): { readonly log: BranchLog; readonly id: number } {
  const source = log.chats.find(({ id }) => BigInt(id) === sessionId);
  const own = log.events.filter((event) => event.sessionId === sessionId);
  const named = own.find((event) => event.cursor === cursor);
  if (source === undefined || (cursor !== 0n && named === undefined)) {
    throw invalid();
  }
  let through = own.at(-1)?.cursor ?? 0n;
  if (named?.kind === "user") {
    through = cursor;
  } else if (named !== undefined) {
    const ending = own.find(
      (event) =>
        event.cursor >= cursor &&
        event.botId === named.botId &&
        ENDINGS.includes(event.kind),
    );
    if (ending === undefined) throw conflict();
    through = ending.cursor;
  }
  // Turns that still run and approvals that nobody decided have no copy.
  const running = new Map<bigint, bigint>();
  const undecided = new Map<bigint, ChatEvent>();
  for (const event of own) {
    if (event.cursor > through) break;
    if (event.kind === "ai_started") running.set(event.botId, event.cursor);
    else if (ENDINGS.includes(event.kind)) running.delete(event.botId);
    else if (event.kind === "approval_requested")
      undecided.set(event.approvalId, event);
    else undecided.delete(event.approvalId);
  }
  const copied = own.filter(
    (event) =>
      event.cursor <= through &&
      !REWRITES.includes(event.kind) &&
      !runs(event) &&
      undecided.get(event.approvalId) !== event &&
      (event.kind === "user" ||
        event.cursor < (running.get(event.botId) ?? event.cursor + 1n)),
  );
  const last = copied.findLast(({ kind }) => MESSAGES.includes(kind));
  if (last === undefined) throw invalid();
  const id = Math.max(...log.chats.map((chat) => chat.id)) + 1;
  const newest = log.events.at(-1)?.cursor ?? 0n;
  const copies = new Map(
    copied.map((event, at) => [event.cursor, newest + BigInt(at) + 1n]),
  );
  const copyOf = (named: bigint) => copies.get(named) ?? named;
  const events = copied.map((event) =>
    create(EventSchema, {
      ...event,
      cursor: copyOf(event.cursor),
      sessionId: BigInt(id),
      callId: copyOf(event.callId),
      replyTo: copyOf(event.replyTo),
      text:
        event.kind === "ai_started" && event.text !== ""
          ? String(copyOf(BigInt(event.text)))
          : event.text,
    }),
  );
  const chat: ChatRoom = {
    ...source,
    id,
    title: source.title === PRIMARY_TITLE ? NEW_CHAT_TITLE : source.title,
    pinned: false,
    archived: false,
    hidden: false,
    fork: {
      chatId: source.id,
      cursor: last.cursor,
      end: newest + BigInt(copied.length),
    },
  };
  return {
    log: {
      ...log,
      chats: [...log.chats, chat],
      events: [...log.events, ...events],
      order: [{ kind: "chat", id }, ...log.order],
    },
    id,
  };
}

/** Takes back the message at `cursor` and what came after it. */
export function rewind(
  log: BranchLog,
  sessionId: bigint,
  cursor: bigint,
): { readonly log: BranchLog; readonly id: bigint; readonly images: number } {
  const chat = log.chats.find(({ id }) => BigInt(id) === sessionId);
  const message = log.events.find(
    (event) => event.sessionId === sessionId && event.cursor === cursor,
  );
  if (chat === undefined) throw invalid();
  if (message?.kind !== "user") throw conflict();
  const own = log.events.filter((event) => event.sessionId === sessionId);
  const { has, count } = takenBack(own, cursor);
  const gone = own.filter(
    ({ cursor: at, kind }) => has(String(at)) && !REWRITES.includes(kind),
  );
  const rewound = add(
    log.events,
    "chat_rewound",
    chat,
    `${String(cursor)}:${String(count)}`,
  );
  return {
    log: {
      ...log,
      events: [...log.events.filter((event) => !gone.includes(event)), rewound],
      taken: new Map(log.taken).set(rewound.cursor, gone),
    },
    id: rewound.cursor,
    images: message.imageCount,
  };
}

/** Brings back what rewind `id` took, unless something was said since. */
export function restore(
  log: BranchLog,
  sessionId: bigint,
  id: bigint,
): BranchLog {
  const chat = log.chats.find((known) => BigInt(known.id) === sessionId);
  const gone = log.taken.get(id);
  if (
    chat === undefined ||
    gone === undefined ||
    log.events.some(
      (event) =>
        event.sessionId === sessionId &&
        event.cursor > id &&
        event.kind !== "chat_restored" &&
        event.kind !== "job_state",
    )
  ) {
    throw conflict();
  }
  const taken = new Map(log.taken);
  taken.delete(id);
  const restored = add(log.events, "chat_restored", chat, String(id));
  return {
    ...log,
    events: [...log.events, ...gone, restored].sort((a, b) =>
      a.cursor < b.cursor ? -1 : 1,
    ),
    taken,
  };
}

/** `Engine.branches` on the log that `get` reads and `set` changes. */
export function branchesOf(
  get: () => BranchLog,
  set: (next: BranchLog) => void,
): Branches {
  // What a refusal throws rejects.
  return {
    fork: (sessionId, cursor) =>
      new Promise((resolve) => {
        const { log, id } = fork(get(), sessionId, cursor);
        set(log);
        resolve(BigInt(id));
      }),
    rewind: (sessionId, cursor) =>
      new Promise((resolve) => {
        const { log, id, images } = rewind(get(), sessionId, cursor);
        set(log);
        resolve({
          id,
          images: Array.from({ length: images }, (_, at) => ({
            id: `${String(id)}${String(at)}`.padStart(32, "0"),
          })),
          files: [],
        });
      }),
    restore: (sessionId, id) =>
      new Promise((resolve) => {
        set(restore(get(), sessionId, id));
        resolve();
      }),
  };
}
