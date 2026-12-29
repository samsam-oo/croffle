import {
  Fragment,
  useEffect,
  useLayoutEffect,
  useRef,
  type RefObject,
} from "react";

import { draftMentions, type Participant } from "./mention";

export interface MentionBackdropProps {
  /** The draft, as the field shows it. */
  readonly text: string;
  readonly participants: readonly Participant[];
  /** The message field the backdrop lies under. */
  readonly field: RefObject<HTMLTextAreaElement | null>;
}

/**
 * The tint under each of a draft's leading mentions, drawn behind
 * the message field so the field keeps its own text, caret, selection, and
 * input method. It fills the box of the field's wrapper (`relative`), under
 * the field (`relative`, later in the wrapper, transparent), and lays out
 * the draft up to the mentions as the field does: the field's padding and
 * text classes (`px-1 max-lg:text-lg composer-field` from MessageField.tsx,
 * `py-2 text-base pointer-coarse:text-lg` from Textarea), in transparent ink.
 * The rest of
 * the draft cannot move the mentions, so only that start is copied. It
 * follows the field's scroll position, and reserves a scrollbar's room
 * while the field shows one, so lines wrap alike.
 */
export function MentionBackdrop({
  text,
  participants,
  field,
}: MentionBackdropProps) {
  const own = useRef<HTMLDivElement>(null);
  const ranges = draftMentions(text, participants);

  // After every render: the draft may now scroll, or the mention be new.
  useLayoutEffect(() => {
    follow(field.current, own.current);
  });

  // Scrolling, and the field's own growth or narrowing.
  useEffect(() => {
    const input = field.current;
    if (input === null) {
      return;
    }
    const sync = () => {
      follow(input, own.current);
    };
    input.addEventListener("scroll", sync, { passive: true });
    const observer =
      typeof ResizeObserver === "undefined" ? null : new ResizeObserver(sync);
    observer?.observe(input);
    return () => {
      input.removeEventListener("scroll", sync);
      observer?.disconnect();
    };
  }, [field]);

  if (ranges.length === 0) {
    return null;
  }
  return (
    <div
      ref={own}
      aria-hidden="true"
      data-slot="mention-backdrop"
      className="
        pointer-events-none absolute inset-0 composer-field mention-backdrop
        overflow-hidden px-1 py-2 text-base wrap-break-word whitespace-pre-wrap
        text-transparent select-none
        max-lg:text-lg
        pointer-coarse:text-lg
      "
    >
      {ranges.map((range, index) => (
        <Fragment key={range.start}>
          {text.slice(ranges[index - 1]?.end ?? 0, range.start)}
          <span className="mention-highlight">
            {text.slice(range.start, range.end)}
          </span>
        </Fragment>
      ))}
      {/* Room to scroll as far as the field shows the mention. */}
      <span className="block h-full" />
    </div>
  );
}

/** Lines `mirror` up with the field: its scrollbar's room and its scroll. */
function follow(
  input: HTMLTextAreaElement | null,
  mirror: HTMLDivElement | null,
) {
  if (input === null || mirror === null) {
    return;
  }
  mirror.toggleAttribute(
    "data-overflow",
    input.scrollHeight > input.clientHeight,
  );
  mirror.scrollTop = input.scrollTop;
}
