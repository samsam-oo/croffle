import type { ReactNode } from "react";

import { cn } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";

/**
 * Who a chat talks to, as a 24px mark, or 32px when `large`: its bot's
 * avatar, or a group's first two overlapping. Decorative: the names always
 * follow as text.
 */
export function ChatAvatar({
  names,
  botIds,
  large = false,
}: {
  /** The bots' names, the lead first. */
  readonly names: readonly string[];
  /** Local bot IDs in the same order; absent for other people's bots. */
  readonly botIds?: readonly (number | undefined)[] | undefined;
  readonly large?: boolean | undefined;
}) {
  const [first = "", second] = names;
  const size = large && second === undefined ? "md" : "sm";
  return (
    <AvatarStack
      large={large}
      first={<BotAvatar name={first} botId={botIds?.[0]} size={size} />}
      second={
        second === undefined ? undefined : (
          <BotAvatar name={second} botId={botIds?.[1]} size={size} />
        )
      }
    />
  );
}

export function AvatarStack({
  large,
  first,
  second,
}: {
  readonly large: boolean;
  readonly first: ReactNode;
  readonly second?: ReactNode;
}) {
  return (
    <span
      aria-hidden="true"
      className={cn(
        "relative flex shrink-0 items-center justify-center",
        large ? "h-8 w-8" : "h-6 w-6",
      )}
    >
      {second === undefined ? (
        first
      ) : (
        <>
          <span
            className={cn(
              "absolute top-0 left-0 origin-top-left",
              !large && "scale-80",
            )}
          >
            {first}
          </span>
          {/* The gap follows the avatar's own outline, whatever its shape. */}
          <span
            className={cn(
              "absolute right-0 bottom-0 origin-bottom-right avatar-cut",
              !large && "scale-80",
            )}
          >
            {second}
          </span>
        </>
      )}
    </span>
  );
}
