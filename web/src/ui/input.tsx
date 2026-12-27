import { useRef, type ComponentProps } from "react";

import { cn } from "./cn";
import { composes } from "./shortcuts";

export type InputProps = ComponentProps<"input"> & {
  readonly compact?: boolean;
};

/**
 * A single-line text field on a soft neutral fill that deepens on hover and
 * lifts to the raised tone while focused. On touch devices the text grows to
 * 16px so that mobile browsers do not zoom in on focus.
 */
export function Input({
  className,
  compact,
  type = "text",
  ...props
}: InputProps) {
  return (
    <input
      data-slot="input"
      type={type}
      className={cn(
        `
          flex w-full min-w-0 bg-input px-3 text-foreground transition-colors
          duration-150 ease-standard
          placeholder:text-muted-foreground
          hover:bg-muted
          focus-visible:bg-surface-raised focus-visible:outline-2
          focus-visible:outline-offset-2 focus-visible:outline-field-ring
          disabled:cursor-not-allowed disabled:opacity-50
          aria-invalid:inset-ring-2 aria-invalid:inset-ring-destructive
          pointer-coarse:min-h-11 pointer-coarse:text-lg
        `,
        compact
          ? "min-h-8 rounded-md py-0 text-sm"
          : "min-h-10 rounded-lg py-2 text-base",
        className,
      )}
      {...props}
    />
  );
}

/** An in-place filter. Search dismisses the phone keyboard, not the results. */
export function LiveSearchInput({
  className,
  ...props
}: Pick<
  InputProps,
  | "aria-label"
  | "aria-keyshortcuts"
  | "className"
  | "onChange"
  | "placeholder"
  | "ref"
  | "value"
>) {
  const composition = useRef({
    active: false,
    confirmed: false,
    endedAt: Number.NEGATIVE_INFINITY,
  });
  return (
    <Input
      {...props}
      type="search"
      autoComplete="off"
      autoCapitalize="none"
      autoCorrect="off"
      spellCheck={false}
      enterKeyHint="search"
      className={cn("max-lg:text-lg", className)}
      onCompositionStart={() => {
        composition.current.active = true;
        composition.current.confirmed = false;
      }}
      onCompositionEnd={(event) => {
        const ime = composition.current;
        ime.active = false;
        ime.endedAt = ime.confirmed
          ? Number.NEGATIVE_INFINITY
          : event.timeStamp;
      }}
      onKeyDown={(event) => {
        const ime = composition.current;
        // WebKit can send the confirming Enter just after compositionend.
        const confirming = event.timeStamp - ime.endedAt < 100;
        ime.endedAt = Number.NEGATIVE_INFINITY;
        if (ime.active || composes(event.nativeEvent)) {
          ime.confirmed = event.key === "Enter";
          return;
        }
        if (
          event.key === "Enter" &&
          !confirming &&
          !event.repeat &&
          !event.metaKey &&
          !event.ctrlKey &&
          !event.altKey &&
          !event.shiftKey &&
          document.documentElement.hasAttribute("data-keyboard-open") &&
          !window.matchMedia("(min-width: 64rem)").matches
        ) {
          event.preventDefault();
          event.currentTarget.blur();
        }
      }}
    />
  );
}
