import { Globe } from "lucide-react";

import { cn } from "../../ui";
import type { BrowserTab } from "./session";
import { tabLetter, tabLook } from "./tabs";

/** Fills that `text-background` is readable on in both themes. */
const LOOKS = [
  "bg-success",
  "bg-idle",
  "bg-warning",
  "bg-working",
  "bg-thinking",
] as const;

/**
 * Stands for the icon of a site, which the app never fetches: the address of
 * one would tell that site who is watching.
 */
export function TabIcon({ tab }: { readonly tab: BrowserTab }) {
  const letter = tabLetter(tab);
  return letter === "" ? (
    <Globe
      aria-hidden="true"
      className="size-4 shrink-0 text-muted-foreground"
    />
  ) : (
    <span
      aria-hidden="true"
      className={cn(
        `
          flex h-4 w-4 shrink-0 items-center justify-center rounded-sm text-xs
          leading-tight font-semibold text-background
        `,
        LOOKS[tabLook(tab, LOOKS.length)],
      )}
    >
      {letter}
    </span>
  );
}
