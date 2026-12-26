import { CheckIcon } from "lucide-react";
import { useId, type ComponentProps, type ReactNode } from "react";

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
          rounded-md text-left text-sm text-foreground select-none
          focus-visible:outline-2 focus-visible:outline-offset-2
          focus-visible:outline-ring
          disabled:cursor-not-allowed disabled:opacity-50
          pointer-coarse:min-h-11
        `,
        className,
      )}
      {...props}
    >
      <CheckboxBox checked={checked} />
      <span className="min-w-0 wrap-break-word">{label}</span>
    </button>
  );
}

export type CheckboxRowProps = CheckboxProps & {
  /** A second, quieter line below the label; it describes the row. */
  detail?: string | undefined;
  /** Decorative leading media, such as an avatar. */
  media?: ReactNode;
};

/**
 * A checkbox as one list row: media, the label over an optional detail line,
 * and the box at the far end. The whole row is the control; it is named by
 * the label alone and described by the detail, and it turns the selected
 * tone while checked. For pick lists that scroll; keep `Checkbox` for forms.
 */
export function CheckboxRow({
  checked,
  onCheckedChange,
  label,
  detail,
  media,
  disabled = false,
  className,
  ...props
}: CheckboxRowProps) {
  const labelId = useId();
  const detailId = useId();
  return (
    <button
      data-slot="checkbox-row"
      type="button"
      role="checkbox"
      aria-checked={checked}
      aria-labelledby={labelId}
      aria-describedby={detail === undefined ? undefined : detailId}
      disabled={disabled}
      onClick={() => {
        onCheckedChange(!checked);
      }}
      className={cn(
        `
          group flex min-h-8 w-full min-w-0 cursor-pointer items-center gap-3
          rounded-lg px-2 py-1 text-left text-foreground transition-colors
          duration-150 ease-standard select-none
          hover:bg-muted
          focus-visible:outline-2 focus-visible:outline-offset-2
          focus-visible:outline-ring
          enabled:active:bg-secondary
          disabled:cursor-not-allowed disabled:opacity-50
          disabled:hover:bg-transparent
          aria-checked:bg-selected
          aria-checked:hover:bg-accent
          pointer-coarse:min-h-11
        `,
        className,
      )}
      {...props}
    >
      {media}
      <span className="flex min-w-0 flex-1 flex-col">
        <span id={labelId} className="text-sm font-medium wrap-break-word">
          {label}
        </span>
        {detail === undefined ? null : (
          <span
            id={detailId}
            className="truncate text-xs text-muted-foreground"
          >
            {detail}
          </span>
        )}
      </span>
      <CheckboxBox checked={checked} />
    </button>
  );
}

/** The box of a checkbox; it answers the hover and press of its `group`. */
export function CheckboxBox({ checked }: { readonly checked: boolean }) {
  return (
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
            border-primary bg-primary
            group-hover:border-primary/88 group-hover:bg-primary/88
            group-active:border-primary/80 group-active:bg-primary/80
          `
          : `
            border-muted-foreground bg-surface-raised
            group-hover:border-foreground
            group-active:bg-muted
          `,
      )}
    >
      {/* Always there, so it grows in and out only when the state changes. */}
      <CheckIcon
        className={cn(
          `
            size-4 text-primary-foreground transition-transform duration-150
            ease-standard
          `,
          checked ? "scale-100" : "scale-0",
        )}
      />
    </span>
  );
}
