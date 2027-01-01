export type WorkStatus = "running" | "ok" | "error";

/**
 * What a friend or group chat shows while it happens and nobody stores. The
 * engine checked who may send it, and tells of an answer being written only to
 * the owner of that bot; a signal that is missed never comes again.
 */
export type RoomSignal =
  | { readonly kind: "typing"; readonly room: string; readonly author: string }
  /** Text of the answer to post `question` from its byte `at` on. */
  | {
      readonly kind: "part";
      readonly room: string;
      readonly question: string;
      readonly author: string;
      readonly bot: number;
      readonly at: number;
      readonly text: string;
    }
  /**
   * Step `call` of that answer, counted from 1: only the kind of tool, as in
   * "/web", and how it stands.
   */
  | {
      readonly kind: "work";
      readonly room: string;
      readonly question: string;
      readonly author: string;
      readonly bot: number;
      readonly call: number;
      readonly tool: string;
      readonly status: WorkStatus;
    }
  /** Nothing more of that answer comes, and what is shown goes. */
  | {
      readonly kind: "gone";
      readonly room: string;
      readonly question: string;
      readonly author: string;
      readonly bot: number;
    }
  /** `author` has read the entries of the room up to number `seq`. */
  | {
      readonly kind: "read";
      readonly room: string;
      readonly author: string;
      readonly seq: number;
    };

const ID = /^[0-9a-f]{32}$/;

const isId = (value: unknown): value is string =>
  typeof value === "string" && ID.test(value);
const isCount = (value: unknown): value is number =>
  Number.isSafeInteger(value) && (value as number) >= 0;
const TOOL = /^\/[a-z]{1,32}$/;
const isStatus = (value: unknown): value is WorkStatus =>
  value === "running" || value === "ok" || value === "error";
/** -1 is an only bot whose number the engine never learned. */
const isBot = (value: unknown): value is number =>
  Number.isSafeInteger(value) && (value as number) >= -1;

/** The signal `json` holds; null for one of a kind this page does not know. */
export function parseRoomSignal(json: string): RoomSignal | null {
  let value: unknown;
  try {
    value = JSON.parse(json);
  } catch {
    return null;
  }
  if (typeof value !== "object" || value === null) return null;
  const signal = value as Record<string, unknown>;
  const { kind, room, author, question, bot, at, text, seq } = signal;
  if (!isId(room) || !isId(author)) return null;
  switch (kind) {
    case "typing":
      return { kind, room, author };
    case "read":
      return isCount(seq) ? { kind, room, author, seq } : null;
    case "part":
      return isId(question) &&
        isBot(bot) &&
        isCount(at) &&
        typeof text === "string"
        ? { kind, room, author, question, bot, at, text }
        : null;
    case "work": {
      const { call, tool, status } = signal;
      return isId(question) &&
        isBot(bot) &&
        isCount(call) &&
        call > 0 &&
        typeof tool === "string" &&
        TOOL.test(tool) &&
        isStatus(status)
        ? { kind, room, author, question, bot, call, tool, status }
        : null;
    }
    case "gone":
      return isId(question) && isBot(bot)
        ? { kind, room, author, question, bot }
        : null;
    default:
      return null;
  }
}

/** Hears each signal, and null when some may have been missed. */
export type RoomSignalListener = (signal: RoomSignal | null) => void;
