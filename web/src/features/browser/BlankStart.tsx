import { Globe } from "lucide-react";

import { cn } from "../../ui";

/**
 * What the browser shows in place of an empty page: a blank tab is a plain
 * white picture, which looks broken on the dark monitor. It covers the picture
 * it lies on and lets every press through to it. Whether the page is empty is
 * the caller's to know: `about:blank` alone does not say so, as a page that
 * opened it may have written to it.
 */
export function BlankStart({
  expanded,
  held,
}: {
  readonly expanded: boolean;
  /** The user has control, so the address field takes an address. */
  readonly held: boolean;
}) {
  return (
    <div
      className={cn(
        `
          pointer-events-none absolute inset-0 flex flex-col items-center
          justify-center bg-monitor text-center text-monitor-foreground
        `,
        // Large, it still fits the 128px that a phone's open keyboard leaves.
        // Small, the window's buttons lie over the top of the picture.
        expanded ? "gap-2 p-2" : "gap-1 px-2 pt-10",
      )}
    >
      <Globe
        aria-hidden="true"
        strokeWidth={1.5}
        className={cn("shrink-0", expanded ? "size-6" : "size-5")}
      />
      <div className="flex max-w-full flex-col gap-0.5">
        <p className={cn("font-medium", expanded ? "text-lg" : "text-xs")}>
          New tab
        </p>
        {expanded ? (
          <p className="text-sm text-balance text-monitor-foreground/70">
            {held
              ? "Enter an address to open a page."
              : "Pages the bot opens appear here."}
          </p>
        ) : null}
      </div>
    </div>
  );
}
