import type { ComponentProps } from "react";

import { cn } from "./cn";

export type SliderProps = Omit<ComponentProps<"input">, "type">;

/** A native range slider in the ink color; it needs an `aria-label`. */
export function Slider({ className, ...props }: SliderProps) {
  return (
    <input
      data-slot="slider"
      type="range"
      className={cn(
        `
          min-h-8 w-full min-w-0 cursor-pointer rounded-lg accent-primary
          focus-visible:outline-2 focus-visible:outline-offset-2
          focus-visible:outline-ring
          disabled:cursor-not-allowed disabled:opacity-50
          pointer-coarse:min-h-11
        `,
        className,
      )}
      {...props}
    />
  );
}
