import { Circle, CircleDot } from "lucide-react";
import { useId, type ComponentProps, type ReactNode } from "react";

import { CheckboxBox } from "./checkbox";
import { cn } from "./cn";

export type ChoiceProps = Omit<
  ComponentProps<"input">,
  "aria-labelledby" | "checked" | "children" | "onChange" | "type"
> & {
  /** One of several radios of the same `name`, or a choice of its own. */
  readonly type: "radio" | "checkbox";
  readonly checked: boolean;
  readonly onCheckedChange: (checked: boolean) => void;
  /** Visible text and accessible name. */
  readonly label: ReactNode;
  /**
   * Beside the label. With `detail`, and what `aria-describedby` names
   * elsewhere, it describes the choice.
   */
  readonly badge?: ReactNode;
  /** Below the label. */
  readonly detail?: ReactNode;
  /** Decorative leading media, such as an avatar. */
  readonly media?: ReactNode;
  /** Decorative media across the top, such as a picture. */
  readonly cover?: ReactNode;
  /** Controls of their own over the choice; they place themselves. */
  readonly overlay?: ReactNode;
};

/**
 * One option as a card: a native radio or checkbox that covers the whole of
 * it, so a press anywhere on it picks, and arrow keys and forms work as
 * usual. For options with more to them than a label; `Checkbox` and
 * `CheckboxRow` stay for plain forms and lists.
 */
export function Choice({
  type,
  checked,
  onCheckedChange,
  label,
  badge,
  detail,
  media,
  cover,
  overlay,
  className,
  "aria-describedby": elsewhere = "",
  ...props
}: ChoiceProps) {
  const id = useId();
  const labelId = `${id}-label`;
  const badgeId = `${id}-badge`;
  const detailId = `${id}-detail`;
  const described = [
    badge === undefined ? "" : badgeId,
    detail === undefined ? "" : detailId,
    elsewhere,
  ]
    .filter(Boolean)
    .join(" ");
  return (
    <div
      data-slot="choice"
      className={cn(
        `
          group relative flex min-h-10 min-w-0 flex-col justify-center
          rounded-lg bg-input text-left text-foreground transition-colors
          duration-150 ease-standard
          hover:bg-muted
          has-checked:bg-accent
          has-disabled:opacity-50
          pointer-coarse:min-h-11
        `,
        className,
      )}
    >
      {cover}
      <div className="flex min-w-0 items-start gap-3 px-3 py-2">
        {type === "checkbox" ? (
          <CheckboxBox checked={checked} />
        ) : checked ? (
          <CircleDot
            aria-hidden="true"
            className="size-5 shrink-0 text-primary"
          />
        ) : (
          <Circle
            aria-hidden="true"
            className="size-5 shrink-0 text-muted-foreground"
          />
        )}
        {media}
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
            <span
              id={labelId}
              className="min-w-0 text-base font-medium wrap-anywhere"
            >
              {label}
            </span>
            {badge === undefined ? null : <span id={badgeId}>{badge}</span>}
          </div>
          {detail === undefined ? null : (
            <div
              id={detailId}
              className="
                flex min-w-0 flex-col gap-1 text-sm wrap-anywhere
                text-muted-foreground
              "
            >
              {detail}
            </div>
          )}
        </div>
      </div>
      <input
        {...props}
        type={type}
        checked={checked}
        aria-labelledby={labelId}
        aria-describedby={described === "" ? undefined : described}
        onChange={(event) => {
          onCheckedChange(event.currentTarget.checked);
        }}
        className="
          absolute inset-0 h-full min-h-8 w-full cursor-pointer appearance-none
          rounded-lg
          focus-visible:outline-2 focus-visible:outline-offset-2
          focus-visible:outline-ring
          disabled:cursor-not-allowed
          pointer-coarse:min-h-11
        "
      />
      {overlay}
    </div>
  );
}
