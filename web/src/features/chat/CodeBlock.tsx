import { createContext, use, type ReactNode } from "react";

import { codeSource } from "../../ui";
import { copyText } from "../../copyText";
import { CornerCopyButton } from "./CornerCopyButton";

/** Whether more of the message around may still come, or is still to show. */
export const Writing = createContext(false);

/**
 * A code block of a message, `children` as its code, with a button in its top
 * right corner that copies `text`. The code scrolls sideways beside the
 * button, whose room is kept free from the start, so nothing moves once it
 * shows. `text` is null while only a part of the block shows; one that is not
 * `closed` could still grow, so it has no button while the message is written.
 */
export function CodeBlock({
  text,
  closed,
  children,
}: {
  readonly text: string | null;
  readonly closed: boolean;
  readonly children: ReactNode;
}) {
  return (
    <div
      className="
        relative flex max-w-full items-center rounded-lg bg-current/10 pr-10
        pointer-coarse:min-h-12 pointer-coarse:pr-12
      "
    >
      <pre
        ref={codeSource(text)}
        className="
          min-w-0 flex-1 overflow-x-auto py-2 pr-1 pl-3 font-mono text-base
          whitespace-pre
          lg:text-xs lg:leading-normal
          pointer-coarse:py-3
        "
      >
        <code>{children}</code>
      </pre>
      {text !== null && text !== "" && (closed || !use(Writing)) ? (
        <CornerCopyButton label="chat.copy.code" copy={() => copyText(text)} />
      ) : null}
    </div>
  );
}
