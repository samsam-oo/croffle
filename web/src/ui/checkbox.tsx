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
          inline-flex min-h-8 cursor-pointer items-center gap-2 rounded-md
          text-left text-sm text-foreground select-none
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
            border shadow-sm transition-colors duration-150 ease-standard
          `,
          checked
            ? "border-primary bg-primary text-primary-foreground"
            : "border-input bg-card",
        )}
      >
        {checked ? <CheckIcon className="size-4" /> : null}
      </span>
      <span>{label}</span>
    </button>
  );
}
