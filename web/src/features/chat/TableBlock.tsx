import { use, type ReactNode } from "react";

import { Writing } from "./CodeBlock";
import { CopyButton } from "./CopyButton";

/**
 * A table of a message, `children` as its table element, with a button in its
 * top right corner that runs `copy`. A wide table scrolls sideways beside the
 * button instead of widening the bubble. The button's room is kept free from
 * the start, so nothing moves once it shows, and centers it on the first row:
 * a table that is not `closed` could still grow, so it has no button while the
 * message is written.
 */
export function TableBlock({
  closed,
  copy,
  children,
}: {
  readonly closed: boolean;
  readonly copy: () => Promise<boolean>;
  readonly children: ReactNode;
}) {
  return (
    <div
      className="
        relative flex w-max max-w-full items-center py-1 pr-10
        pointer-coarse:min-h-12 pointer-coarse:pr-12
      "
    >
      <div className="min-w-0 overflow-x-auto">{children}</div>
      {closed || !use(Writing) ? (
        <CopyButton label="chat.copy.table" copy={copy} />
      ) : null}
    </div>
  );
}
