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

export type ActionVerb = "run" | "read" | "write" | "computer";

/** A node action as written in chat, parsed for display only. */
export interface Action {
  readonly verb: ActionVerb;
  /** Node chosen with `@<node-id>`, or null when the engine picks one. */
  readonly node: string | null;
  /** Command, path, or Computer Use object. */
  readonly target: string;
  /** File contents for `/write`, otherwise null. */
  readonly contents: string | null;
}

const VERBS: readonly ActionVerb[] = ["run", "read", "write", "computer"];

function isVerb(value: string): value is ActionVerb {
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

/** An incoming message from a linked room, as the engine logs it. */
export interface ChannelMessage {
  readonly platform: Platform;
  readonly message: string;
  /** Untrusted external text; may be empty. */
  readonly text: string;
}

/** Splits a `channel` event's `<platform> <message-id>\n<text>`; null if malformed. */
export function parseChannelEvent(text: string): ChannelMessage | null {
  const newline = text.indexOf("\n");
  const head = newline === -1 ? text : text.slice(0, newline);
  const [platform = "", message = "", ...extra] = head.split(" ");
  if (extra.length > 0 || !isPlatform(platform) || !MESSAGE_ID.test(message)) {
    return null;
  }
  return {
    platform,
    message,
    text: newline === -1 ? "" : text.slice(newline + 1),
  };
}

export const actionLabels: Readonly<Record<ActionVerb, string>> = {
  run: "Run command",
  read: "Read file",
  write: "Write file",
  computer: "Computer input",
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
      return "No account in this bot's order is signed in.";
    case "unavailable":
      return "The reply was interrupted before it finished.";
    case "interrupted":
      return "The reply stopped because the engine restarted.";
    default:
      return `Failed (${code}).`;
  }
}

/** Short, actionable copy for engine error codes; unknown codes stay visible. */
export function errorMessage(code: string, channel = false): string {
  if (channel) {
    switch (code) {
      case "unavailable":
        return "Not sent. No room is linked for this platform, or it could not be reached.";
      case "forbidden":
        return "Not allowed. The device that links this room is no longer active.";
      case "invalid":
        return "Rejected as invalid. Check the command format and use a message ID from the linked room.";
      case "limited":
        return "Too many messages to this room. Try again shortly.";
      case "conflict":
        return "Not sent. The linked room changed since the approval.";
    }
  }
  switch (code) {
    case "unavailable":
      return "Unavailable. No reply came back, or no online node has the needed scope.";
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
