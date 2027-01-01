import { ArrowUp, Check, LoaderCircle, Square, Type } from "lucide-react";
import {
  useEffect,
  type MouseEvent,
  type ReactNode,
  type Ref,
  type TextareaHTMLAttributes,
} from "react";

import { t } from "../../i18n";
import { Button, cn, Textarea, useShortcuts, type ButtonProps } from "../../ui";
import { DraftBackdrop } from "./DraftBackdrop";
import { onLineBreak } from "./fieldEdit";
import { FormatTools } from "./FormatTools";
import type { Participant } from "./mention";
import type { MessageFieldView } from "./useMessageField";

/** On a phone, a button of the field sits level with its last line. */
const LEVEL = `
  max-lg:mb-1
  max-lg:pointer-coarse:mb-0
`;

/** Where the message field of an open chat is, below its log. */
export function FieldDock({
  scrolls = false,
  children,
}: {
  /** For what may not fit: it scrolls, and leaves the log some room. */
  readonly scrolls?: boolean;
  readonly children: ReactNode;
}) {
  return (
    <div
      className={cn(
        `
          flex shrink-0 flex-col px-3 pt-2
          sm:px-6
          lg:pt-0
        `,
        scrolls
          ? "max-h-2/3 scroll-bottom overflow-y-auto overscroll-contain"
          : "safe-bottom",
      )}
    >
      {children}
    </div>
  );
}

/** The rounded box around the text and its buttons. */
export function FieldBox({
  bare = true,
  compact = false,
  quote,
  children,
}: {
  /** No button stands before the text. */
  readonly bare?: boolean;
  /** One compact row, including in the desktop quick window's narrow viewport. */
  readonly compact?: boolean;
  /** The ReplyQuote of the message the draft answers, over the text. */
  readonly quote?: ReactNode;
  readonly children: ReactNode;
}) {
  return (
    <div
      className={cn(
        `
          rounded-2xl bg-input composer-focus
          has-aria-invalid:inset-ring-2 has-aria-invalid:inset-ring-destructive
          chat-flat:min-w-0 chat-flat:flex-1
        `,
        compact ? "rounded-full border border-border p-1 pl-3" : "composer-box",
        bare && !compact && "lg:pl-3",
        quote !== undefined && "composer-quoted",
      )}
    >
      {quote === undefined ? null : (
        // As far from the box's left edge as from its others.
        <div
          className={cn(
            `
              mb-1 -ml-1
              pointer-coarse:-ml-2
            `,
            bare ? "lg:-ml-2" : "lg:ml-0",
          )}
        >
          {quote}
        </div>
      )}
      {children}
    </div>
  );
}

/**
 * The text field of a message, which grows with its text, and its formatting
 * tools (see useMessageField). Its Markdown shows as such while it is written,
 * its marks included, and its references to `participants` show
 * highlighted. Both lie under the field, which stays a native one for typing
 * and input methods.
 */
export function FieldInput<T>({
  field: { input, inputProps, tools },
  text,
  mentions = text,
  participants,
  allMentions = true,
  literal = false,
  large = false,
  compact = false,
  className,
  children,
  ...props
}: Omit<TextareaHTMLAttributes<HTMLTextAreaElement>, "value"> & {
  readonly field: Pick<MessageFieldView<T>, "input" | "inputProps" | "tools">;
  readonly text: string;
  /** The part of the text whose mentions count: all of it. */
  readonly mentions?: string;
  readonly participants?: readonly Participant[] | undefined;
  /** False where @all is literal even though individual mentions apply. */
  readonly allMentions?: boolean;
  /** Shown as written, as the message will be. */
  readonly literal?: boolean;
  /** Room for a first message. */
  readonly large?: boolean;
  /** A single scrolling line, with the native field's own ink. */
  readonly compact?: boolean;
  /** Of the box around the field, for its place among the buttons. */
  readonly className?: string | undefined;
  /** Over the field. */
  readonly children?: ReactNode;
}) {
  // React's own onBeforeInput does not tell what the input is.
  useEffect(() => {
    const field = input.current;
    field?.addEventListener("beforeinput", onLineBreak);
    return () => {
      field?.removeEventListener("beforeinput", onLineBreak);
    };
  }, [input]);
  return (
    <div
      data-slot="message-field"
      className={cn("relative min-w-0 flex-1", className)}
    >
      {compact ? null : (
        <DraftBackdrop
          text={text}
          mentions={mentions}
          participants={participants}
          allMentions={allMentions}
          literal={literal}
          large={large}
          field={input}
        />
      )}
      <Textarea
        ref={input}
        className={cn(
          `
            relative w-full composer-placeholder bg-transparent px-1
            focus-visible:outline-none
            aria-invalid:inset-ring-transparent
            max-lg:text-lg
          `,
          compact
            ? "max-h-8 min-h-8 py-1 text-sm"
            : large
              ? "composer-field-first"
              : "composer-field",
        )}
        data-workspace-shortcuts=""
        data-chat-composer=""
        rows={large ? 3 : 1}
        enterKeyHint="send"
        value={text}
        {...inputProps}
        {...props}
      />
      {children}
      {tools === null ? null : <FormatTools {...tools} />}
    </div>
  );
}

/**
 * Opens the formatting tools on touch screens, which have no right-click; a
 * long-press keeps the system's selection controls.
 */
export function FormattingButton<T>({
  field: { tools, toggleTools },
}: {
  readonly field: Pick<MessageFieldView<T>, "tools" | "toggleTools">;
}) {
  return (
    <Button
      size="icon"
      variant="ghost"
      aria-label={t("composer.format")}
      aria-expanded={tools !== null}
      aria-controls={tools?.id}
      onMouseDown={(event) => {
        // Keep focus, and with it the selection, in the field.
        event.preventDefault();
      }}
      onClick={(event) => {
        toggleTools(event.detail === 0);
      }}
      className="
        hidden
        pointer-coarse:inline-flex
      "
    >
      <Type aria-hidden="true" className="size-4" />
    </Button>
  );
}

/** Send, or what stands in for it. */
export function SendButton({
  ref,
  compact = false,
  label = t("composer.send"),
  shows = "send",
  disabled,
  onClick,
  onBlur,
}: {
  readonly ref?: Ref<HTMLButtonElement>;
  readonly compact?: boolean;
  readonly label?: string;
  /**
   * `stop`, and `confirm`, which waits for its second press, do what
   * `onClick` does; the others submit the form.
   */
  readonly shows?: "send" | "sending" | "stop" | "confirm";
  readonly disabled: boolean;
  readonly onClick?:
    ((event: MouseEvent<HTMLButtonElement>) => void) | undefined;
  readonly onBlur?: ButtonProps["onBlur"];
}) {
  const stops = shows === "stop" || shows === "confirm";
  const shortcuts = useShortcuts();
  const stopKeys = shortcuts.label("stop");
  return (
    // Level with the last line. One element for all it shows, so it keeps its
    // place, and a keyboard's focus, as it changes. A press keeps focus, and
    // the on-screen keyboard, where it was.
    <Button
      ref={ref}
      type={stops ? "button" : "submit"}
      size="icon"
      aria-label={label}
      title={
        shows === "stop" && stopKeys !== undefined
          ? `${label} (${stopKeys})`
          : undefined
      }
      aria-keyshortcuts={shows === "stop" ? shortcuts.aria("stop") : undefined}
      disabled={disabled}
      onMouseDown={(event) => {
        event.preventDefault();
      }}
      onKeyDown={(event) => {
        // Enter held down on Send must not go on to press Stop.
        if (event.key === "Enter" && event.repeat) {
          event.preventDefault();
        }
      }}
      onClick={onClick}
      onBlur={onBlur}
      className={cn(
        `
          ml-auto
          disabled:bg-foreground/10 disabled:text-muted-foreground
          disabled:opacity-100
        `,
        !compact && LEVEL,
      )}
    >
      {shows === "stop" ? (
        <Square aria-hidden="true" className="size-4 fill-current" />
      ) : shows === "confirm" ? (
        <Check aria-hidden="true" className="size-4" />
      ) : shows === "sending" ? (
        <LoaderCircle aria-hidden="true" className="size-4 sign-in-spinner" />
      ) : (
        <ArrowUp
          aria-hidden="true"
          className="
            size-5
            lg:size-4
          "
        />
      )}
    </Button>
  );
}

/**
 * What the field says about its text. A `problem` shows, a `note` more
 * quietly, and `quiet` is for assistive technology only.
 */
export function FieldHint({
  id,
  tone,
  alert = false,
  inline = false,
  children,
}: {
  readonly id: string;
  readonly tone: "problem" | "note" | "quiet";
  /** Announced, as for where focus need not be in the field it describes. */
  readonly alert?: boolean;
  /** On a line of its own, not over the end of the log (FieldOverlay). */
  readonly inline?: boolean;
  readonly children: ReactNode;
}) {
  return (
    // An element of its own for an alert, or it would not be announced.
    <p
      key={alert ? "alert" : "hint"}
      id={id}
      role={alert ? "alert" : undefined}
      className={cn(
        `
          text-base wrap-anywhere
          lg:text-xs
        `,
        tone === "note" ? "text-muted-foreground" : "text-destructive",
        inline
          ? "w-full px-1"
          : "mb-2 max-w-full rounded-xl bg-surface-raised px-3 py-1 shadow-sm",
        tone === "quiet" && "sr-only",
      )}
    >
      {children}
    </p>
  );
}

/**
 * Hints and suggestions float just above the field, over the end of the log,
 * so the field never moves when one comes or goes: this zero-height strip at
 * the top of the form stacks them upward from there.
 */
export function FieldOverlay({ children }: { readonly children: ReactNode }) {
  return (
    <div
      className="
        absolute inset-x-0 top-0 z-sticky flex h-0 flex-col-reverse items-start
      "
    >
      {children}
    </div>
  );
}
