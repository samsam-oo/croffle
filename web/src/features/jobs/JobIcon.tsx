import {
  CircleAlert,
  CircleCheck,
  CircleQuestionMark,
  CircleStop,
  type LucideIcon,
} from "lucide-react";

import { cn } from "../../ui";
import type { JobState } from "./jobs";

const ENDED: Readonly<
  Record<
    Exclude<JobState, "running" | "stopping">,
    { readonly Icon: LucideIcon; readonly color: string }
  >
> = {
  succeeded: { Icon: CircleCheck, color: "text-done" },
  failed: { Icon: CircleAlert, color: "text-blocked" },
  stopped: { Icon: CircleStop, color: "text-muted-foreground" },
  lost: { Icon: CircleQuestionMark, color: "text-muted-foreground" },
};

/**
 * The state of a background command as a picture beside its words: a ring
 * that turns while it runs, and a mark in a circle once it ended.
 */
export function JobIcon({
  state,
  className,
}: {
  readonly state: JobState;
  readonly className?: string | undefined;
}) {
  if (state !== "running" && state !== "stopping") {
    const { Icon, color } = ENDED[state];
    return (
      <Icon
        aria-hidden="true"
        className={cn("size-4 shrink-0", color, className)}
      />
    );
  }
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="3"
      aria-hidden="true"
      className={cn("size-4 shrink-0 sign-in-spinner text-working", className)}
    >
      <circle cx="12" cy="12" r="9.5" opacity="0.25" />
      <path d="M12 2.5A9.5 9.5 0 1 1 2.5 12" />
      <circle cx="12" cy="12" r="3" fill="currentColor" stroke="none" />
    </svg>
  );
}
