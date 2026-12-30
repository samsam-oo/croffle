import { t } from "../../i18n";

/** Largest chat text the engine accepts, in bytes of UTF-8. */
export const MAX_MESSAGE_BYTES = 16384;

const encoder = new TextEncoder();

export function byteLength(text: string): number {
  return encoder.encode(text).length;
}

/** A run of ordinary text, or one character that would be invisible or reorder the text around it. */
export type Segment =
  | { readonly hidden: false; readonly text: string }
  | { readonly hidden: true; readonly code: string };

/**
 * Control characters except newline and tab, bidirectional controls, and
 * zero-width or format characters that can make text look different from
 * what a shell or a file receives, as inclusive code point ranges.
 */
const HIDDEN: readonly (readonly [number, number])[] = [
  [0x00, 0x08],
  [0x0b, 0x1f],
  [0x7f, 0x9f],
  [0xad, 0xad],
  [0x061c, 0x061c],
  [0x180e, 0x180e],
  [0x200b, 0x200b],
  [0x200e, 0x200f],
  [0x202a, 0x202e],
  [0x2060, 0x2064],
  [0x2066, 0x206f],
  [0xfeff, 0xfeff],
  [0xfff9, 0xfffb],
];

/** Joiners shape emoji and scripts in prose; inside an action they are suspicious. */
const JOINERS: readonly (readonly [number, number])[] = [[0x200c, 0x200d]];

function within(
  point: number,
  ranges: readonly (readonly [number, number])[],
): boolean {
  return ranges.some(([low, high]) => point >= low && point <= high);
}

/**
 * Splits `text` so that hidden characters can be shown as visible code
 * points. `strict` also reveals zero-width joiners, for approval actions.
 */
export function reveal(text: string, strict = false): readonly Segment[] {
  const segments: Segment[] = [];
  let run = "";
  for (const char of text) {
    const point = char.codePointAt(0) ?? 0;
    if (within(point, HIDDEN) || (strict && within(point, JOINERS))) {
      if (run !== "") {
        segments.push({ hidden: false, text: run });
        run = "";
      }
      segments.push({
        hidden: true,
        code: `U+${point.toString(16).toUpperCase().padStart(4, "0")}`,
      });
    } else {
      run += char;
    }
  }
  if (run !== "") {
    segments.push({ hidden: false, text: run });
  }
  return segments;
}

/** Node actions a person can type. */
type TypedVerb = "run" | "read" | "write" | "computer";
export type ActionVerb = TypedVerb | "browser";

/** A node action as written in chat, parsed for display only. */
export interface Action {
  readonly verb: ActionVerb;
  /**
   * Node chosen with `@<node-id>`; null when the engine picks one, or for
   * `browser`, when it is the default browser, which is on no node.
   */
  readonly node: string | null;
  /** Command, path, Computer Use object, or browser operation. */
  readonly target: string;
  /** File contents for `/write`, otherwise null. */
  readonly contents: string | null;
}

export const VERBS: readonly TypedVerb[] = ["run", "read", "write", "computer"];

function isVerb(value: string): value is TypedVerb {
  return (VERBS as readonly string[]).includes(value);
}

/**
 * Parses chat text the way the engine recognizes node actions (`/run`,
 * `/read`, `/write`, `/computer`, each optionally `@<node-id>`); null means
 * plain chat. The engine decides; this only labels what it shows.
 */
export function parseAction(text: string): Action | null {
  const trimmed = text.trimStart();
  if (!trimmed.startsWith("/")) {
    return null;
  }
  const rest = trimmed.slice(1);
  const space = rest.search(/\s/u);
  const head = space === -1 ? rest : rest.slice(0, space);
  const body = space === -1 ? "" : rest.slice(space);
  const at = head.indexOf("@");
  const verb = at === -1 ? head : head.slice(0, at);
  const node = at === -1 ? null : head.slice(at + 1);
  if (!isVerb(verb) || (node !== null && !/^0*[1-9]\d*$/u.test(node))) {
    return null;
  }
  const nodeId = node === null ? null : BigInt(node).toString();
  if (verb === "write") {
    const newline = body.indexOf("\n");
    const path = newline === -1 ? "" : body.slice(0, newline).trim();
    if (path === "") {
      return null;
    }
    return {
      verb,
      node: nodeId,
      target: path,
      contents: body.slice(newline + 1),
    };
  }
  const target = body.trim();
  if (
    target === "" ||
    (verb === "read" && target.includes("\n")) ||
    (verb === "computer" && !target.startsWith("{"))
  ) {
    return null;
  }
  return { verb, node: nodeId, target, contents: null };
}

/**
 * `/browser`, or `/browser@<node-id>` for the browser of a node, with the
 * operation's name, or its JSON to approve.
 */
const BROWSER_CALL = /^\/browser(?:@([1-9]\d*))? ([a-z_]+|\{.*\})$/su;

/**
 * Parses the text of an `ai_tool` or `approval_requested` event: a node
 * action, or one of the AI's browser, which the engine logs without what was
 * typed. In a person's message `/browser` is plain chat (`parseAction`).
 */
export function parseCall(text: string): Action | null {
  const [, node, target] = BROWSER_CALL.exec(text) ?? [];
  return target === undefined
    ? parseAction(text)
    : { verb: "browser", node: node ?? null, target, contents: null };
}

/**
 * The command an `approval_requested` text asks to run in the background, as
 * a node action with its time limit in hours, null in a request from before
 * those; null when it is something else. The text must read exactly as the
 * engine writes it, so that nothing in it goes unshown.
 */
export function parseJobStart(
  text: string,
): (Action & { readonly hours: number | null }) | null {
  const [, json] = /^\/job (\{.*\})$/su.exec(text) ?? [];
  if (json === undefined) {
    return null;
  }
  let value: unknown;
  try {
    value = JSON.parse(json);
  } catch {
    return null;
  }
  if (
    typeof value !== "object" ||
    value === null ||
    !("node" in value && "command" in value)
  ) {
    return null;
  }
  const { node, command } = value;
  const hours = "hours" in value ? value.hours : undefined;
  return Number.isSafeInteger(node) &&
    typeof command === "string" &&
    (hours === undefined || typeof hours === "number") &&
    JSON.stringify({ op: "start", node, command, hours }) === json
    ? {
        verb: "run",
        node: String(node),
        target: command,
        contents: null,
        hours: hours ?? null,
      }
    : null;
}

/** Whether `action` runs in the default browser, which is on no node. */
export function onDefaultBrowser(action: Action | null): boolean {
  return action?.verb === "browser" && action.node === null;
}

/** Chat platforms the engine can link one room each of. */
export const PLATFORMS = ["slack", "discord", "telegram"] as const;
export type Platform = (typeof PLATFORMS)[number];

export const platformNames: Readonly<Record<Platform, string>> = {
  slack: "Slack",
  discord: "Discord",
  telegram: "Telegram",
};

function isPlatform(value: string): value is Platform {
  return (PLATFORMS as readonly string[]).includes(value);
}

/** A message ID as the engine stores it for an incoming channel message. */
const MESSAGE_ID = /^[A-Za-z0-9._:-]{1,128}$/u;

/**
 * A channel action on the linked room of one platform. Only the AI calls
 * these, through its croffle tool; a device's chat text is never one.
 */
export type ChannelCommand =
  | { readonly verb: "say"; readonly platform: Platform; readonly text: string }
  | {
      readonly verb: "react";
      readonly platform: Platform;
      readonly message: string;
      readonly emoji: string;
    }
  | { readonly verb: "recent"; readonly platform: Platform };

/**
 * Parses the AI's `/say <platform> <text>`, `/react <platform> <message-id>
 * <emoji>`, and `/recent <platform>` the way the engine does; null means not
 * a channel action. The engine decides and binds the room; this only labels
 * what it shows.
 */
export function parseChannelCommand(text: string): ChannelCommand | null {
  const match = /^\/(say|react|recent)\s+(\S+)(?:\s+([\s\S]*))?$/u.exec(
    text.trimStart(),
  );
  if (match === null) {
    return null;
  }
  const [, verb, platform, rest = ""] = match;
  if (platform === undefined || !isPlatform(platform)) {
    return null;
  }
  const body = rest.trim();
  if (verb === "say") {
    return body === "" ? null : { verb, platform, text: body };
  }
  if (verb === "recent") {
    return body === "" ? { verb, platform } : null;
  }
  const args = body.split(/\s+/u);
  const [message = "", emoji = ""] = args;
  return args.length === 2 && MESSAGE_ID.test(message)
    ? { verb: "react", platform, message, emoji }
    : null;
}

/**
 * How the engine names the other bot at the start of a handoff's text, which
 * follows a line of its own when a restart cut the work off (`isResumed`).
 */
const HANDOFF: Readonly<Record<string, RegExp>> = {
  bot_message:
    /^((?:Resumed after a restart\.\n\n)?Message from bot )(.+) \(#([1-9]\d*)\)(?=:(?:\n|$))/u,
  assignment:
    /^((?:Resumed after a restart\.\n\n)?Assigned by bot )(.+) \(#([1-9]\d*)\)(?=; )/u,
  // One line per bot; what each answered is quoted below it, after `> `.
  report: /^(\d+\. )(.+) \(#([1-9]\d*)\)(?=: )/gmu,
};

/**
 * An automatic turn's `text` with the bots the engine names there, which it
 * writes as `Name (#ID)`, called by their label, or by that name once they
 * are gone. Briefs, answers, and every other kind stay as they are.
 */
export function handoffText(
  kind: string,
  text: string,
  labels: ReadonlyMap<number, string>,
): string {
  const named = HANDOFF[kind];
  return named === undefined
    ? text
    : text.replace(
        named,
        (_written, lead: string, name: string, id: string) =>
          `${lead}${labels.get(Number(id)) ?? name}`,
      );
}

/** What a notice between two chats says, and which chat is at its other end. */
export interface NoticeText {
  /** The other chat's bot. */
  readonly botId: number;
  /** What that bot was called when the notice was sent. */
  readonly botName: string;
  readonly chatId: number;
  /** What the other chat was called then; null for one without a title. */
  readonly chatTitle: string | null;
  /** The notice itself, written by a model: untrusted. */
  readonly text: string;
}

/**
 * The first line of a `notice` or `notice_sent` event. A name may hold
 * anything that looks like the rest of the line, so it takes as much of it as
 * it can; the title is a JSON string, whose quotes are escaped.
 */
const NOTICE =
  /^Notice (?:from|to) bot (.+) \(#([1-9]\d{0,14})\), chat(?: ("(?:[^"\\\p{Cc}]|\\(?:["\\/bfnrt]|u[\da-fA-F]{4}))*"))? \(#([1-9]\d{0,14})\)$/su;

/** Reads the text of a `notice` or `notice_sent` event; null if it is none. */
export function parseNotice(written: string): NoticeText | null {
  const end = written.indexOf(":\n\n");
  const match = end === -1 ? null : NOTICE.exec(written.slice(0, end));
  if (match === null) {
    return null;
  }
  const [, botName = "", botId, title, chatId] = match;
  return {
    botId: Number(botId),
    botName,
    chatId: Number(chatId),
    chatTitle: title === undefined ? null : (JSON.parse(title) as string),
    text: written.slice(end + 3),
  };
}

/**
 * Whether an automatic turn's `text` is of work between bots that an engine
 * restart cut off and that started once more. Every other kind may hold the
 * same words as the user's own.
 */
export function isResumed(kind: string, text: string): boolean {
  return (
    Object.hasOwn(HANDOFF, kind) &&
    /^Resumed after a restart\.(?:\n|$)/u.test(text)
  );
}

/** How many images a message has: "1 image", "3 images". */
export function imagesLabel(count: number): string {
  return t("chat.images", { count });
}

/** How many files a message has: "1 file", "3 files". */
export function filesLabel(count: number): string {
  return t("chat.files", { count });
}

/**
 * What a message has besides text: "2 images, 1 file"; empty for nothing.
 * What keeps it gives its own `say`, from `useT`.
 */
export function attachmentsLabel(
  images: number,
  files: number,
  say = t,
): string {
  return [
    ...(images > 0 ? [say("chat.images", { count: images })] : []),
    ...(files > 0 ? [say("chat.files", { count: files })] : []),
  ].join(", ");
}

/** The size of a file, rounded up: "12 KB", "3.4 MB". */
export function fileSize(bytes: number): string {
  if (bytes < 1024) return `${String(bytes)} bytes`;
  const kilobytes = Math.ceil(bytes / 1024);
  return kilobytes < 1024
    ? `${String(kilobytes)} KB`
    : `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

/** Which of a message's files the AI gets only in part; null for none. */
export function truncatedNote(
  files: readonly { readonly name: string; readonly truncated?: boolean }[],
): string | null {
  const cut = files.filter(({ truncated }) => truncated === true);
  const [first] = cut;
  if (first === undefined) return null;
  return files.length === 1
    ? t("chat.files.cut")
    : cut.length === 1
      ? t("chat.files.cutOne", { name: first.name })
      : t("chat.files.cutSome", { count: cut.length });
}

/** Images from the web to show in the chat, which waits for approval. */
const IMAGES_SEND = /^\/images send(?=\s|$)/u;

/** A bot's write through a connection in Settings that waits for approval. */
const CONNECTION_WRITE =
  /^\/(?:(discord|slack) (send|reply|react|unreact)|webhook send)(?=\s|$)/u;

const connectionLabels: Readonly<Record<string, string>> = {
  send: "Send message",
  reply: "Send reply",
  react: "Add reaction",
  unreact: "Remove reaction",
};

/**
 * What an `approval_requested` text asks to send through a connection, or as
 * images to this chat, and where; null when it is something else.
 */
export function parseConnectionWrite(
  text: string,
): { readonly label: string; readonly where: string } | null {
  if (IMAGES_SEND.test(text)) {
    return { label: "Get images from the web", where: "and send them here" };
  }
  const match = CONNECTION_WRITE.exec(text);
  if (match === null) {
    return null;
  }
  const [, platform, op = ""] = match;
  return platform === undefined
    ? { label: "Post data", where: "to an outgoing webhook" }
    : {
        label: connectionLabels[op] ?? op,
        where: `on ${platformNames[platform as Platform]}`,
      };
}

export const actionLabels: Readonly<Record<ActionVerb, string>> = {
  run: "Run command",
  read: "Read file",
  write: "Write file",
  computer: "Computer input",
  browser: "Browser action",
};

export const channelLabels: Readonly<Record<ChannelCommand["verb"], string>> = {
  say: "Send message",
  react: "Add reaction",
  recent: "Read recent messages",
};

export const providerNames: Readonly<Record<"codex" | "claude", string>> = {
  codex: "Codex",
  claude: "Claude",
};

/** Why an AI reply failed, from the `ai_failed` fault code. */
export function replyErrorMessage(code: string): string {
  switch (code) {
    case "":
      return "The reply ended unexpectedly.";
    case "limited":
      return "Every account in this bot's order is rate limited or out of quota.";
    case "unauthorized":
      return "No AI account could answer. Check AI Accounts in Settings.";
    case "unavailable":
      return "The reply was interrupted before it finished.";
    case "interrupted":
      return "The reply stopped because the engine restarted.";
    case "runaway":
      return "The reply was stopped because it called tools too many times.";
    default:
      return `Failed (${code}).`;
  }
}

/** Why an action in the default browser failed; no node has a part in it. */
export function browserErrorMessage(code: string): string {
  switch (code) {
    case "unavailable":
      return "The default browser is not running or did not answer.";
    case "forbidden":
      return "Not allowed.";
    case "limited":
      return "The default browser is busy. Try again shortly.";
    default:
      return errorMessage(code);
  }
}

/** Short, actionable copy for engine error codes; unknown codes stay visible. */
export function errorMessage(code: string, channel = false): string {
  if (channel) {
    switch (code) {
      case "unavailable":
        return "Not sent. No linked room could be reached.";
      case "forbidden":
        return "Not allowed. The device that links this room is no longer active.";
      case "invalid":
        return "Rejected as invalid. Check the command format and linked room.";
      case "limited":
        return "Too many messages to this room. Try again shortly.";
      case "conflict":
        return "Not sent. The linked room changed since the approval.";
    }
  }
  switch (code) {
    case "unavailable":
      return "Unavailable. No online node with the needed scope replied.";
    case "forbidden":
      return "Not allowed. The node does not grant the scope this action needs.";
    case "invalid":
      return "Rejected as invalid. Check the command format.";
    case "limited":
      return "Too many tasks on this node. Try again shortly.";
    case "conflict":
      return "Another turn or decision got there first.";
    case "unauthorized":
      return "This device is no longer authorized.";
    default:
      return `Failed (${code}).`;
  }
}
