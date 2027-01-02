import { ChevronRight } from "lucide-react";
import type { ReactNode } from "react";

import { Button, type ButtonProps } from "../../ui";

/**
 * A row of a `SettingsGroup` that opens a page with more of it, or a dialog as
 * its `DialogTrigger`, which then does without `onOpen`.
 */
export function OpenRow({
  label,
  description,
  value,
  onOpen,
  ...props
}: Omit<ButtonProps, "value" | "children" | "className"> & {
  readonly label: string;
  readonly description?: ReactNode;
  /** What is in there in short, such as how many. */
  readonly value?: ReactNode;
  readonly onOpen?: () => void;
}) {
  return (
    <Button
      {...props}
      {...(onOpen === undefined ? {} : { onClick: onOpen })}
      variant="ghost"
      className="
        settings-row w-full justify-start gap-4 rounded-2xl px-5 py-4 text-left
        font-normal whitespace-normal
      "
    >
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="text-sm font-medium text-foreground">{label}</span>
        {description === undefined ? null : (
          <span className="text-sm leading-normal text-muted-foreground">
            {description}
          </span>
        )}
      </span>
      {value === undefined ? null : (
        <span
          className="
            max-w-1/2 shrink-0 text-sm text-muted-foreground tabular-nums
          "
        >
          {value}
        </span>
      )}
      <ChevronRight
        aria-hidden="true"
        className="size-4 shrink-0 text-muted-foreground"
      />
    </Button>
  );
}
