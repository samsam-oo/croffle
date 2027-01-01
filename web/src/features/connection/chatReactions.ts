/** Private reaction state is metadata, never a message or a bot turn. */
import type {
  Event,
  PostReaction,
} from "../../generated/croffle/v1/envelope_pb";

export const MAX_EMOJI_BYTES = 64;
const MAX_CURSOR = (1n << 63n) - 1n;
const encoder = new TextEncoder();
const TARGETS: Readonly<Record<string, true>> = {
  user: true,
  assistant_images: true,
  import_user: true,
  import_assistant: true,
  ai_started: true,
  ai_boundary: true,
  ai_delta: true,
  ai_steered: true,
  ai_fallback: true,
  assistant_part: true,
  assistant: true,
  ai_cancelled: true,
  ai_failed: true,
};

export interface ChatReaction {
  readonly of: bigint;
  readonly emoji: string;
  readonly on: boolean;
  readonly by: "user" | "bot";
}

/** Unicode membership is checked by the engine; accept future emoji too. */
export function isReactionEmoji(emoji: string): boolean {
  return emoji !== "" && encoder.encode(emoji).length <= MAX_EMOJI_BYTES;
}

/** A delta's target stays exact even above JavaScript's safe integer limit. */
export function chatReaction(
  event: Pick<Event, "kind" | "text" | "cursor">,
): ChatReaction | null {
  if (event.kind !== "chat_react") return null;
  try {
    const value: unknown = JSON.parse(
      event.text,
      (_key: string, value: unknown, context?: { source?: string }) => {
        if (typeof value !== "number") return value;
        if (context?.source !== undefined) {
          if (!/^[1-9][0-9]*$/u.test(context.source))
            throw new Error("invalid cursor");
          return BigInt(context.source);
        }
        return Number.isSafeInteger(value) ? BigInt(value) : null;
      },
    );
    if (value === null || typeof value !== "object" || Array.isArray(value))
      return null;
    const fields = value as Record<string, unknown>;
    const { of, emoji, on, by } = fields;
    return Object.keys(fields).length === 4 &&
      typeof of === "bigint" &&
      of > 0n &&
      of < event.cursor &&
      of <= MAX_CURSOR &&
      typeof emoji === "string" &&
      isReactionEmoji(emoji) &&
      typeof on === "boolean" &&
      (by === "user" || by === "bot")
      ? { of, emoji, on, by }
      : null;
  } catch {
    return null;
  }
}

/** Structural bounds shared by history and the live binary log. */
export function validChatReactions(event: Event): boolean {
  const state = event.chatReactions;
  if (
    event.kind === "chat_react" &&
    (event.botId <= 0n || event.sessionId <= 0n || chatReaction(event) === null)
  )
    return false;
  if (state === undefined) return true;
  if (
    TARGETS[event.kind] !== true ||
    event.post !== undefined ||
    event.botId <= 0n ||
    event.sessionId <= 0n ||
    state.changed <= event.cursor ||
    state.changed > MAX_CURSOR ||
    state.reactions.length > 16
  )
    return false;
  const emojis = new Set<string>();
  const counts = { user: 0, bot: 0 };
  for (const { emoji, by } of state.reactions) {
    if (
      !isReactionEmoji(emoji) ||
      emojis.has(emoji) ||
      by.length === 0 ||
      new Set(by).size !== by.length
    )
      return false;
    emojis.add(emoji);
    for (const actor of by) {
      if (actor !== "user" && actor !== "bot") return false;
      if (++counts[actor] > 8) return false;
    }
  }
  return true;
}

/** Private deltas, oldest first, indexed by globally unique canonical target cursor. */
export type ChatReactionChanges = ReadonlyMap<bigint, readonly Event[]>;

/** Preserve bucket and actor order, including idempotent duplicate adds. */
export function reacted(
  reactions: PostReaction[],
  emoji: string,
  actor: string,
  on: boolean,
): PostReaction[] {
  const known = reactions.find((reaction) => reaction.emoji === emoji);
  if (known === undefined)
    return on
      ? [
          ...reactions,
          { $typeName: "croffle.v1.PostReaction", emoji, by: [actor] },
        ]
      : reactions;
  if (on && known.by.includes(actor)) return reactions;
  const by = on ? [...known.by, actor] : known.by.filter((id) => id !== actor);
  return reactions.flatMap((reaction) =>
    reaction !== known ? [reaction] : by.length === 0 ? [] : [{ ...known, by }],
  );
}

/** What came of an event last, for the same changes: rows compare it. */
const overlaid = new WeakMap<
  Event,
  { readonly changes: readonly Event[]; readonly now: Event }
>();

/** Overlay newer deltas even when a target is in a separately paged window. */
export function withChatReactions(
  events: readonly Event[],
  changes: ChatReactionChanges,
): readonly Event[] {
  let shown: Event[] | undefined;
  for (let index = 0; index < events.length; index += 1) {
    const event = events[index];
    if (event === undefined) continue;
    if (event.kind === "chat_react") {
      shown ??= events.slice(0, index);
      continue;
    }
    const own = changes.get(event.cursor);
    const known = overlaid.get(event);
    let now = known !== undefined && known.changes === own ? known.now : event;
    for (const change of now === event ? (own ?? []) : []) {
      if (
        change.sessionId !== event.sessionId ||
        change.cursor <= (now.chatReactions?.changed ?? event.cursor)
      )
        continue;
      const delta = chatReaction(change);
      if (delta === null) continue;
      now = {
        ...now,
        chatReactions: {
          $typeName: "croffle.v1.ChatReactions",
          changed: change.cursor,
          reactions: reacted(
            now.chatReactions?.reactions ?? [],
            delta.emoji,
            delta.by,
            delta.on,
          ),
        },
      };
    }
    if (now !== event) {
      shown ??= events.slice(0, index);
      if (own !== undefined) overlaid.set(event, { changes: own, now });
    }
    shown?.push(now);
  }
  return shown ?? events;
}
