import { MessagesSquare, Users } from "lucide-react";
import {
  useLayoutEffect,
  useRef,
  type ComponentProps,
  type KeyboardEvent,
  type ReactNode,
} from "react";

import { t } from "../../i18n";
import { cn } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { ChatAvatar } from "../roster/ChatAvatar";
import { isLinkedChat, type LinkedChat } from "./chatLinks";
import { isGuest, type MentionTarget } from "./mention";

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

/**
 * Whom @ at the caret can mention, each with its avatar: chat bots first,
 * then other bots under a heading that distinguishes references from guests.
 */
export function MentionSuggestions({
  name = t("composer.mention.participants"),
  references = false,
  ...props
}: SuggestionProps<MentionTarget> & {
  readonly name?: string;
  /** In a private direct chat mentions are references, not invitations. */
  readonly references?: boolean;
}) {
  if (props.options.length === 0) {
    return (
      <p
        role="status"
        className="
          mb-2 max-w-full shrink-0 animate-fade-in rounded-xl bg-surface-raised
          px-3 py-1 text-xs text-muted-foreground shadow-sm
        "
      >
        {t("composer.mention.none")}
      </p>
    );
  }
  const guests = props.options.findIndex(isGuest);
  return (
    <Suggestions
      {...props}
      name={name}
      section={
        guests === -1
          ? undefined
          : {
              from: guests,
              heading: t(
                references
                  ? "composer.mention.references"
                  : "composer.mention.guests",
              ),
            }
      }
      iconOf={(target) =>
        target === "all" ? (
          <RoundIcon>
            <Users className="size-4" />
          </RoundIcon>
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

/** What stands for several people where a picture would. */
function RoundIcon({ children }: { readonly children: ReactNode }) {
  return (
    <span
      aria-hidden="true"
      className="
        flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-muted
        text-muted-foreground
      "
    >
      {children}
    </span>
  );
}

/** What a text can refer to: a bot with `@`, or a chat with `#`. */
export type Reference = MentionTarget | LinkedChat;

/** Tells a reference from the others that are offered. */
export function referenceName(target: Reference): string {
  return target === "all"
    ? target
    : isLinkedChat(target)
      ? `chat-${target.chat}`
      : String(target.id);
}

/** Those at the caret, which are all bots or all chats. */
export function ReferenceSuggestions({
  options,
  labelOf,
  name,
  references,
  ...props
}: Omit<
  ComponentProps<typeof MentionSuggestions>,
  "options" | "optionId" | "onPick"
> & {
  readonly options: readonly Reference[];
  readonly optionId: (target: Reference) => string;
  readonly onPick: (target: Reference) => void;
}) {
  const chats = options.filter(isLinkedChat);
  return chats.length > 0 ? (
    <ChatSuggestions {...props} options={chats} />
  ) : (
    <MentionSuggestions
      {...props}
      {...(name === undefined ? {} : { name })}
      {...(references === undefined ? {} : { references })}
      options={options.filter(
        (option): option is MentionTarget => !isLinkedChat(option),
      )}
      labelOf={labelOf}
    />
  );
}

/** Which chats # at the caret can name, each with the picture of its bots. */
export function ChatSuggestions(
  props: Omit<SuggestionProps<LinkedChat>, "labelOf">,
) {
  return (
    <Suggestions
      {...props}
      name={t("composer.mention.chats")}
      labelOf={({ title }) => title}
      iconOf={({ names, botIds }) =>
        names.length === 0 ? (
          <RoundIcon>
            <MessagesSquare className="size-4" />
          </RoundIcon>
        ) : (
          <ChatAvatar names={names} botIds={botIds} large />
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
 * closes it and returns to the field; focus leaving both closes it. The
 * options of a `section`, the last ones, stand under its heading.
 */
export function Suggestions<T>({
  id,
  name,
  iconOf,
  descriptionOf,
  section,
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
  readonly section?:
    { readonly from: number; readonly heading: string } | undefined;
}) {
  const list = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const box = list.current;
    const option = box?.querySelectorAll('[role="option"]')[active];
    if (box === null || option === undefined) {
      return;
    }
    const view = box.getBoundingClientRect();
    const item = option.getBoundingClientRect();
    // The first of the section brings its heading along.
    const before = option.previousElementSibling;
    const top =
      before === null || before.role === "option"
        ? item.top
        : before.getBoundingClientRect().top;
    if (top < view.top) {
      box.scrollTop -= view.top - top;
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

  const rowOf = (target: T, index: number) => (
    <div
      key={optionId(target)}
      id={optionId(target)}
      role="option"
      aria-selected={index === active}
      className="
        flex min-h-10 shrink-0 cursor-pointer items-center gap-3 rounded-lg py-1
        pr-4 pl-2 text-sm whitespace-nowrap transition-colors duration-150
        ease-standard select-none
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
  );
  const from = section?.from ?? options.length;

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
      {options.slice(0, from).map(rowOf)}
      {section === undefined ? null : (
        <div
          role="group"
          aria-labelledby={`${id}-section`}
          className="flex shrink-0 flex-col"
        >
          <span
            id={`${id}-section`}
            aria-hidden="true"
            className="
              px-2 pt-2 pb-1 text-xs whitespace-nowrap text-muted-foreground
              select-none
            "
          >
            {section.heading}
          </span>
          {options
            .slice(from)
            .map((target, index) => rowOf(target, from + index))}
        </div>
      )}
    </div>
  );
}
