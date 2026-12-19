import { CheckIcon } from "lucide-react";
import type { ComponentProps } from "react";

import { cn } from "./cn";

export type CheckboxProps = Omit<
  ComponentProps<"button">,
  "type" | "role" | "aria-checked" | "children" | "onClick" | "onChange"
> & {
  checked: boolean;
  onCheckedChange: (checked: boolean) => void;
  /** Visible text and accessible name. */
  label: string;
  disabled?: boolean;
};

/**
 * A labelled checkbox: the whole row (box and label) is one control with the
 * checkbox role, so it meets the desktop and touch target heights. It is
 * controlled; Space or a click asks for the opposite state through
 * `onCheckedChange`.
 */
export function Checkbox({
  checked,
  onCheckedChange,
  label,
  disabled = false,
  className,
  ...props
}: CheckboxProps) {
  return (
    <button
      data-slot="checkbox"
      type="button"
      role="checkbox"
      aria-checked={checked}
      disabled={disabled}
      onClick={() => {
        onCheckedChange(!checked);
      }}
      className={cn(
        `
          group inline-flex min-h-8 min-w-0 cursor-pointer items-center gap-3
          rounded-lg text-left text-sm text-foreground select-none
          focus-visible:outline-2 focus-visible:outline-offset-2
          focus-visible:outline-ring
          disabled:cursor-not-allowed disabled:opacity-50
          pointer-coarse:min-h-11
        `,
        className,
      )}
      {...props}
    >
      <span
        aria-hidden="true"
        data-slot="checkbox-box"
        className={cn(
          `
            inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-sm
            border transition-colors duration-150 ease-standard
          `,
          checked
            ? `
              border-primary bg-primary text-primary-foreground
              group-hover:border-primary/88 group-hover:bg-primary/88
            `
            : `
              border-muted-foreground bg-input
              group-hover:border-foreground
            `,
        )}
      >
        {checked ? <CheckIcon className="size-4" /> : null}
      </span>
      <span className="min-w-0 wrap-break-word">{label}</span>
    </button>
  );
}
