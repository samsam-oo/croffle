import type { ComponentProps } from "react";

import { cn } from "../../ui";
import { bubble } from "./bubble";
import { MessageText } from "./MessageText";
import { usePacedLength } from "./paced";

/** A character that shows on its own, not as white space or a block mark. */
const VISIBLE = /[^\s#>*+`~=_|-]/u;

/**
 * The words of a bot's reply as they flow in, or the dots before the first of
 * them, in every kind of chat. Apart from the rest of the reply, which no frame
 * of that renders again.
 */
export function ReplyWords({
  text,
  streaming,
  paced,
  fresh,
  end,
  className,
  ...message
}: {
  readonly text: string;
  /** More of it may still come. */
  readonly streaming: boolean;
  /** What comes in shows as a steady flow, not at once (see `paced.ts`). */
  readonly paced: boolean;
  /** Its first words flow in as well. */
  readonly fresh: boolean;
  /** Closes a group of the bot's consecutive messages. */
  readonly end: boolean;
} & Pick<
  ComponentProps<typeof MessageText>,
  | "participants"
  | "allMentions"
  | "foreign"
  | "quote"
  | "linked"
  | "className"
  | "onQuickActions"
>) {
  const shown = usePacedLength(text, paced, fresh, !streaming);
  // Until a character that is neither white space nor a block mark (a
  // heading's `#`, a list's `-`, a fence) shows, the bubble would be empty.
  // Marks alone wait while more may come, so the dots never return after a
  // bubble, and show once the reply is complete.
  const first = text.search(VISIBLE);
  const written = text.trim() !== "";
  const blank =
    first === -1
      ? streaming || !written || shown < text.length
      : shown <= first;
  if (!blank) {
    return (
      <MessageText
        {...message}
        text={text}
        length={shown}
        writing={streaming}
        className={cn(bubble(false, end), className)}
      />
    );
  }
  // Still waiting for words, or for the first of them to show; an ended
  // reply without any waits for nothing.
  return streaming || written ? (
    <span
      data-slot="reply-waiting"
      aria-hidden="true"
      className={cn(
        bubble(false, end),
        `
          flex h-10 items-center gap-1
          lg:h-8
        `,
      )}
    >
      {[0, 1, 2].map((dot) => (
        <span
          key={dot}
          className="
            h-2 w-2 typing-dot rounded-full bg-muted-foreground
            lg:h-1 lg:w-1
          "
        />
      ))}
    </span>
  ) : null;
}
