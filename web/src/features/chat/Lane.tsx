import type { ReactNode } from "react";

import { cn } from "../../ui";
import { Arrival } from "./Arrival";

/**
 * The column of avatars before what a bot says or does, empty but for the
 * first of its messages in a row. From `lg` up a chat with one bot has none:
 * its header shows who that is. `named` is where several may speak.
 */
export function Lane({
  named,
  arriving = false,
  className,
  children,
}: {
  readonly named: boolean;
  readonly arriving?: boolean;
  readonly className?: string;
  readonly children?: ReactNode;
}) {
  return (
    <Arrival
      arriving={arriving}
      effect="fade"
      className={cn("w-8 shrink-0", named ? "lg:w-6" : "lg:hidden", className)}
    >
      {children}
    </Arrival>
  );
}
