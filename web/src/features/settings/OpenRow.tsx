import { ChevronRight } from "lucide-react";
import type { ReactNode, Ref } from "react";

import { Button } from "../../ui";

/** A row of a `SettingsGroup` that opens a page with more of it. */
export function OpenRow({
  ref,
  label,
  description,
  value,
  disabled,
  onOpen,
}: {
  readonly ref?: Ref<HTMLButtonElement> | undefined;
  readonly label: string;
  readonly description?: ReactNode;
  /** What is in there in short, such as how many. */
  readonly value?: ReactNode;
  readonly disabled?: boolean;
  readonly onOpen: () => void;
}) {
  return (
    <Button
      ref={ref}
      variant="ghost"
      disabled={disabled}
      onClick={onOpen}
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
        <span className="shrink-0 text-sm text-muted-foreground tabular-nums">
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
