import { Users } from "lucide-react";
import {
  useLayoutEffect,
  useRef,
  type KeyboardEvent,
  type ReactNode,
} from "react";

import { cn } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import type { MentionTarget } from "./mention";

interface SuggestionProps<T> {
  readonly id: string;
  /** ID of the message field. */
  readonly controls: string;
  readonly options: readonly T[];
  /** Index of the active option. */
  readonly active: number;
  readonly optionId: (target: T) => string;
  readonly labelOf: (target: T) => string;
  readonly onActive: (index: number) => void;
  readonly onPick: (target: T) => void;
  /** Escape in the list: close it until the next edit. */
  readonly onDismiss: () => void;
  /** Focus left the list for somewhere other than the field. */
  readonly onClose: () => void;
}

/** The participants a leading `@` can mention, each with its avatar. */
export function MentionSuggestions(props: SuggestionProps<MentionTarget>) {
  if (props.options.length === 0) {
    return (
      <p
        role="status"
        className="
          mb-2 max-w-full shrink-0 animate-fade-in rounded-xl bg-surface-raised
          px-3 py-1 text-xs text-muted-foreground shadow-sm
        "
      >
        No matching participants
      </p>
    );
  }
  return (
    <Suggestions
      {...props}
      name="Participants"
      iconOf={(target) =>
        target === "all" ? (
          <span
            aria-hidden="true"
            className="
              flex h-8 w-8 shrink-0 items-center justify-center rounded-full
              bg-muted text-muted-foreground
            "
          >
            <Users className="size-4" />
          </span>
        ) : (
          <BotAvatar
            name={target.name}
            botId={target.id > 0 ? target.id : target.botId}
          />
        )
      }
    />
  );
}

/**
 * Suggestions floating just above the message field `controls`.
 * Focus stays in the field while typing, which points at the active option
 * (`aria-activedescendant`, the option ID `optionId` gives); a press picks
 * an option without taking focus from it, and the list scrolls itself,
 * never the page, to keep the active option in view. The list can also
 * take focus itself, so a long list can be scrolled from the keyboard: the
 * arrow keys, Home, and End then choose, Enter or Space picks, and Escape
 * closes it and returns to the field; focus leaving both closes it.
 */
export function Suggestions<T>({
  id,
  name,
  iconOf,
  descriptionOf,
  controls,
  options,
  active,
  optionId,
  labelOf,
  onActive,
  onPick,
  onDismiss,
  onClose,
}: SuggestionProps<T> & {
  readonly name: string;
  readonly iconOf?: (target: T) => ReactNode;
  readonly descriptionOf?: (target: T) => string;
}) {
  const list = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const box = list.current;
    const option = box?.children[active];
    if (box === null || !(option instanceof HTMLElement)) {
      return;
    }
    const view = box.getBoundingClientRect();
    const item = option.getBoundingClientRect();
    if (item.top < view.top) {
      box.scrollTop -= view.top - item.top;
    } else if (item.bottom > view.bottom) {
      box.scrollTop += item.bottom - view.bottom;
    }
  }, [active, options]);

  const chosen = options[active];
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      document.getElementById(controls)?.focus({ preventScroll: true });
      onDismiss();
      return;
    }
    if ((event.key === "Enter" || event.key === " ") && chosen !== undefined) {
      event.preventDefault();
      if (!event.repeat) {
        onPick(chosen);
      }
      return;
    }
    const last = options.length - 1;
    const moves: Record<string, number> = {
      ArrowDown: active >= last ? 0 : active + 1,
      ArrowUp: active <= 0 ? last : active - 1,
      Home: 0,
      End: last,
    };
    const next = moves[event.key];
    if (next !== undefined) {
      event.preventDefault();
      onActive(next);
    }
  };

  // It rises rather than scales in: the effect above measures the options.
  return (
    <div
      ref={list}
      id={id}
      role="listbox"
      data-commands={descriptionOf === undefined ? undefined : ""}
      aria-label={name}
      aria-activedescendant={
        chosen === undefined ? undefined : optionId(chosen)
      }
      tabIndex={0}
      className="
        mb-2 flex mention-list w-max max-w-full min-w-24 shrink-0
        animate-rise-in flex-col overflow-y-auto overscroll-contain rounded-xl
        bg-surface-raised p-1 text-foreground shadow-md
        focus-visible:outline-2 focus-visible:outline-ring
      "
      onMouseDown={(event) => {
        // Keep focus, and with it the on-screen keyboard, in the field.
        event.preventDefault();
      }}
      onKeyDown={onKeyDown}
      onBlur={(event) => {
        const next = event.relatedTarget;
        if (next?.id !== controls) {
          onClose();
        }
      }}
    >
      {options.map((target, index) => (
        <div
          key={optionId(target)}
          id={optionId(target)}
          role="option"
          aria-selected={index === active}
          className="
            flex min-h-10 shrink-0 cursor-pointer items-center gap-3 rounded-lg
            py-1 pr-4 pl-2 text-sm whitespace-nowrap transition-colors
            duration-150 ease-standard select-none
            not-aria-selected:hover:bg-muted
            aria-selected:bg-accent
            pointer-coarse:min-h-11
          "
          onClick={() => {
            onPick(target);
          }}
        >
          {iconOf?.(target)}
          <span
            className={cn(
              descriptionOf === undefined ? "truncate" : "w-20 shrink-0",
            )}
          >
            {labelOf(target)}
          </span>
          {descriptionOf === undefined ? null : (
            <span className="truncate text-xs text-muted-foreground">
              {descriptionOf(target)}
            </span>
          )}
        </div>
      ))}
    </div>
  );
}
