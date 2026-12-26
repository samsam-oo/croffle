import { cn } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";

/**
 * Who a chat talks to, as a 24px mark, or 40px when `large`: its bot's
 * avatar, or a group's first two overlapping. Decorative: the names always
 * follow as text.
 */
export function ChatAvatar({
  names,
  large = false,
}: {
  /** The bots' names, the lead first. */
  readonly names: readonly string[];
  readonly large?: boolean | undefined;
}) {
  const [first = "", second] = names;
  const pairSize = large ? "md" : "sm";
  return (
    <span
      aria-hidden="true"
      className={cn(
        "relative flex shrink-0 items-center justify-center",
        large ? "h-10 w-10" : "h-6 w-6",
      )}
    >
      {second === undefined ? (
        <BotAvatar name={first} size={large ? "lg" : "sm"} />
      ) : (
        <>
          <span className="absolute top-0 left-0 origin-top-left scale-75">
            <BotAvatar name={first} size={pairSize} />
          </span>
          <span
            className="
              absolute right-0 bottom-0 origin-bottom-right scale-75
              rounded-full ring-2 ring-sidebar
            "
          >
            <BotAvatar name={second} size={pairSize} />
          </span>
        </>
      )}
    </span>
  );
}
