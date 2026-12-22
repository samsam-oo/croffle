import { BotAvatar } from "../bots/BotAvatar";

/**
 * Who a chat talks to, as a 24px mark: its bot's avatar, or a group's first
 * two overlapping. Decorative: the names always follow as text.
 */
export function ChatAvatar({
  names,
}: {
  /** The bots' names, the lead first. */
  readonly names: readonly string[];
}) {
  const [first = "", second] = names;
  return (
    <span
      aria-hidden="true"
      className="relative flex h-6 w-6 shrink-0 items-center justify-center"
    >
      {second === undefined ? (
        <BotAvatar name={first} size="sm" />
      ) : (
        <>
          <span className="absolute top-0 left-0 origin-top-left scale-75">
            <BotAvatar name={first} size="sm" />
          </span>
          <span
            className="
              absolute right-0 bottom-0 origin-bottom-right scale-75
              rounded-full ring-2 ring-sidebar
            "
          >
            <BotAvatar name={second} size="sm" />
          </span>
        </>
      )}
    </span>
  );
}
