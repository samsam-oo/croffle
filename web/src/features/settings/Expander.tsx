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
          w-full justify-start gap-3 rounded-2xl px-5 py-4 text-left text-sm
          whitespace-normal text-foreground
        "
      >
        <span className="flex min-w-0 flex-1 flex-col gap-1">
          <span className="font-medium">{label}</span>
          {value === undefined ? null : (
            <span
              id={valueId}
              className="
                text-sm font-normal wrap-break-word text-muted-foreground
              "
            >
              {value}
            </span>
          )}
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
            mx-3 mb-3 flex min-w-0 flex-col rounded-xl bg-surface-sunken py-1
          "
        >
          {children}
        </div>
      ) : null}
    </div>
  );
}
