import { use, type ReactNode } from "react";

import { Writing } from "./CodeBlock";
import { CornerCopyButton } from "./CornerCopyButton";

/**
 * A table of a message, `children` as its table element, with a button in its
 * top right corner that runs `copy`. Wide and tall tables scroll in their own
 * viewport beside the button instead of widening or filling the page. The
 * button's room is kept free from the start, so nothing moves once it shows:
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
      <div
        data-slot="markdown-table-scroll"
        tabIndex={0}
        className="
          markdown-table-scroll min-w-0 overflow-auto overscroll-x-contain
          focus-visible:outline-2 focus-visible:outline-offset-2
          focus-visible:outline-ring
        "
      >
        {children}
      </div>
      {closed || !use(Writing) ? (
        <CornerCopyButton label="chat.copy.table" copy={copy} />
      ) : null}
    </div>
  );
}
