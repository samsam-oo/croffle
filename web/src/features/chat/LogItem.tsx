import { createContext, useContext, type ComponentProps } from "react";

import { cn } from "../../ui";

/**
 * Why the entries around are dimmed: `gone` ones are about to be taken back,
 * `copied` ones came along from the chat this one was forked from.
 */
export type Dim = "gone" | "copied" | null;

export const DimContext = createContext<Dim>(null);

/** One entry of a log. Copied ones show in full while in use. */
export function LogItem({ className, ...props }: ComponentProps<"li">) {
  const dim = useContext(DimContext);
  return (
    <li
      data-dim={dim ?? undefined}
      className={cn(
        "transition-opacity duration-150 ease-standard",
        dim === "gone" && "opacity-40",
        dim === "copied" &&
          `
            opacity-60
            focus-within:opacity-100
            hover:opacity-100
          `,
        className,
      )}
      {...props}
    />
  );
}
