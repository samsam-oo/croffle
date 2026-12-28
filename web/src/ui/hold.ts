import { memo, type ReactNode } from "react";

/**
 * Keeps `children` as they were last while `still`, with their state, so that
 * what is on its way out neither changes nor costs a render.
 */
export const Hold = memo(
  function Hold({
    children,
  }: {
    readonly still: boolean;
    readonly children: ReactNode;
  }) {
    return children;
  },
  (_, next) => next.still,
);
