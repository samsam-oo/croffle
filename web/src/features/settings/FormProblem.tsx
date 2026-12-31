import { useLayoutEffect, useRef } from "react";

import { Problem } from "./Problem";

/**
 * A failure at the end of a form whose buttons stay below it: it scrolls into
 * view as it appears, since the form may be scrolled elsewhere.
 */
export function FormProblem({
  children,
}: {
  readonly children: string | null;
}) {
  const root = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const element = root.current;
    if (typeof element?.scrollIntoView === "function") {
      element.scrollIntoView({ block: "nearest" });
    }
  }, [children]);
  return children === null ? null : (
    <div ref={root}>
      <Problem>{children}</Problem>
    </div>
  );
}
