import type { ReactNode } from "react";

import { cn } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { listSize } from "../bots/listSizes";
import type { Mood } from "../bots/mood";
import { JobIcon } from "../jobs/JobIcon";

/** Bots at work on a reply, or commands that run in the background. */
export type Work = "thinking" | "working";

const NO_MOODS: ReadonlyMap<number, Mood> = new Map();

/**
 * Who a chat talks to, as a 24px mark, or 32px when `large`: its bot's
 * avatar, or a group's first two overlapping. In the chat `list` it is 28px or
 * 36px. Decorative: the names always
 * follow as text.
 */
export function ChatAvatar({
  names,
  botIds,
  large = false,
  list = false,
  mood = "idle",
  moods = NO_MOODS,
  alive = false,
  work,
}: {
  /** The bots' names, the lead first. */
  readonly names: readonly string[];
  /** Local bot IDs in the same order; absent for other people's bots. */
  readonly botIds?: readonly (number | undefined)[] | undefined;
  readonly large?: boolean | undefined;
  readonly list?: boolean | undefined;
  /** What the bots show that `moods` says nothing else of. */
  readonly mood?: Mood;
  /** By bot ID, so that of a group only the ones it is about show it. */
  readonly moods?: ReadonlyMap<number, Mood>;
  /** Whether they move, or by bot ID which of them do. */
  readonly alive?: boolean | ReadonlySet<number>;
  /** What goes on in the chat, as a ring that turns. */
  readonly work?: Work | undefined;
}) {
  const [first = "", second] = names;
  const paired = second !== undefined;
  const size = list ? listSize(large, paired) : large && !paired ? "md" : "sm";
  const avatar = (name: string, id: number | undefined) => (
    <BotAvatar
      name={name}
      botId={id}
      size={size}
      mood={(id === undefined ? undefined : moods.get(id)) ?? mood}
      alive={
        typeof alive === "boolean" ? alive : id !== undefined && alive.has(id)
      }
    />
  );
  return (
    <AvatarStack
      large={large}
      list={list}
      first={avatar(first, botIds?.[0])}
      second={second === undefined ? undefined : avatar(second, botIds?.[1])}
      work={work}
    />
  );
}

export function AvatarStack({
  large,
  list = false,
  first,
  second,
  work,
}: {
  readonly large: boolean;
  /** In a row of the chat list, whose avatars come in the size they show. */
  readonly list?: boolean | undefined;
  readonly first: ReactNode;
  readonly second?: ReactNode;
  readonly work?: Work | undefined;
}) {
  return (
    <span
      aria-hidden="true"
      className={cn(
        "relative flex shrink-0 items-center justify-center",
        list
          ? large
            ? "avatar-list"
            : "avatar-list-slot"
          : large
            ? "h-8 w-8"
            : "h-6 w-6",
      )}
    >
      {second === undefined ? (
        first
      ) : (
        <>
          <span
            className={cn(
              "absolute top-0 left-0 origin-top-left",
              !large && !list && "scale-80",
            )}
          >
            {first}
          </span>
          {/* The gap follows the avatar's own outline, whatever its shape. */}
          <span
            className={cn(
              "absolute right-0 bottom-0 origin-bottom-right avatar-cut",
              !large && !list && "scale-80",
            )}
          >
            {second}
          </span>
        </>
      )}
      {work === undefined ? null : (
        <span
          className={cn(
            "absolute flex rounded-full cut-fill",
            large ? "avatar-ring" : "avatar-ring-small",
          )}
        >
          <JobIcon
            state="running"
            className={cn(
              "h-full w-full",
              work === "thinking" && "text-thinking",
            )}
          />
        </span>
      )}
    </span>
  );
}
