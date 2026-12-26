import { ChevronDown } from "lucide-react";
import { useId, useState, type ReactNode } from "react";

import { Button, cn } from "../../ui";

/**
 * A settings row that opens to more rows below it, for a `SettingsGroup`.
 * Closed, `value` sums up what is inside. It starts closed, unless its
 * contents are `needed`; once shown for that, it stays until it is closed.
 */
export function Expander({
  id,
  label,
  value,
  needed = false,
  children,
}: {
  /** DOM id that Settings search can jump to. */
  readonly id?: string;
  readonly label: string;
  readonly value?: string | undefined;
  readonly needed?: boolean;
  readonly children: ReactNode;
}) {
  const contentId = useId();
  const valueId = useId();
  /** Null until it was opened or closed. */
  const [open, setOpen] = useState<boolean | null>(null);
  if (needed && open === null) setOpen(true);
  const shown = open === true;
  return (
    <div id={id} className="flex scroll-m-6 flex-col rounded-xl">
      <Button
        variant="ghost"
        aria-label={label}
        aria-describedby={value === undefined ? undefined : valueId}
        aria-expanded={shown}
        aria-controls={shown ? contentId : undefined}
        onClick={() => {
          setOpen(!shown);
        }}
        className="
          w-full justify-start gap-3 rounded-xl px-3 text-left text-base
          text-foreground
        "
      >
        <span className="shrink-0">{label}</span>
        <span
          id={valueId}
          className="
            ml-auto min-w-0 text-right text-sm font-normal text-muted-foreground
            max-sm:wrap-break-word max-sm:whitespace-normal
            sm:truncate
          "
        >
          {value}
        </span>
        <ChevronDown
          aria-hidden="true"
          className={cn(
            `
              size-4 shrink-0 text-muted-foreground transition-transform
              duration-150 ease-standard
            `,
            shown && "rotate-180",
          )}
        />
      </Button>
      {shown ? (
        <div
          id={contentId}
          role="group"
          aria-label={label}
          className="
            mx-3 mt-1 mb-2 flex flex-col rounded-lg bg-surface-sunken py-1
          "
        >
          {children}
        </div>
      ) : null}
    </div>
  );
}
