/** What later entries of a friend or group chat make of its posts. */
import type { ChatEvent } from "./types";

/** The changes of posts told since the page loaded, by post, oldest first. */
export type PostChanges = ReadonlyMap<string, readonly ChatEvent[]>;

/** Whether `event` changes a post and is none itself. */
export function isPostChange({ kind }: Pick<ChatEvent, "kind">): boolean {
  return (
    kind === "post_edit" || kind === "post_delete" || kind === "post_react"
  );
}

type Post = NonNullable<ChatEvent["post"]>;

function reacted(
  reactions: Post["reactions"],
  { author, emoji, on }: Post,
): Post["reactions"] {
  const known = reactions.find((reaction) => reaction.emoji === emoji);
  if (known === undefined)
    return on
      ? [
          ...reactions,
          { $typeName: "croffle.v1.PostReaction", emoji, by: [author] },
        ]
      : reactions;
  const by = known.by.filter((user) => user !== author);
  if (on) by.push(author);
  return reactions.flatMap((reaction) =>
    reaction !== known ? [reaction] : by.length === 0 ? [] : [{ ...known, by }],
  );
}

function changed(event: ChatEvent, post: Post, change: ChatEvent): ChatEvent {
  const by = change.post;
  if (by === undefined) return event;
  switch (change.kind) {
    case "post_edit":
      return {
        ...event,
        text: change.text,
        post: { ...post, edited: true, changed: by.roomSeq },
      };
    case "post_react":
      return {
        ...event,
        post: {
          ...post,
          changed: by.roomSeq,
          reactions: reacted(post.reactions, by),
        },
      };
    default:
      return {
        ...event,
        text: "",
        imageCount: 0,
        fileCount: 0,
        post: {
          ...post,
          deleted: true,
          edited: false,
          changed: 0n,
          files: [],
          quote: "",
          reactions: [],
        },
      };
  }
}

/**
 * The `events` of a chat with its posts as they are by now, without what only
 * changed them. The engine sends a post as it was then, with the number of the
 * last change it has, so only later ones count. One message to several bots is
 * changed by its first entry.
 */
export function withChanges(
  events: readonly ChatEvent[],
  changes: PostChanges,
): readonly ChatEvent[] {
  const firsts = new Map<string, string>();
  const shown: ChatEvent[] = [];
  for (const event of events) {
    if (isPostChange(event)) continue;
    const { post } = event;
    if (post === undefined || changes.size === 0) {
      shown.push(event);
      continue;
    }
    let { id } = post;
    if (post.batch !== "") {
      id = firsts.get(post.batch) ?? id;
      firsts.set(post.batch, id);
    }
    let now = event;
    for (const change of changes.get(id) ?? []) {
      const at = now.post;
      if (at === undefined || at.deleted) break;
      if ((change.post?.roomSeq ?? 0n) > at.changed)
        now = changed(now, at, change);
    }
    shown.push(now);
  }
  return shown;
}
