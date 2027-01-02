import { Plus } from "lucide-react";
import type { ReactNode } from "react";

import { Button, type ButtonProps } from "../../ui";

/** Where the icon of a row stands, in every list of devices and nodes. */
export function RowIcon({ children }: { readonly children: ReactNode }) {
  return (
    <span
      aria-hidden="true"
      className="
        flex h-8 w-8 shrink-0 items-center justify-center text-muted-foreground
        sm:h-10 sm:w-10
      "
    >
      {children}
    </span>
  );
}

/** The last row of a `SettingsGroup` with a list, which adds to that list. */
export function AddRow({
  children,
  ...props
}: Omit<ButtonProps, "variant" | "size" | "className">) {
  return (
    <Button
      {...props}
      variant="ghost"
      className="
        settings-row w-full justify-start gap-3 rounded-2xl px-5 py-4 text-left
        whitespace-normal text-foreground
      "
    >
      <RowIcon>
        <Plus
          className="
            size-4 text-foreground
            sm:size-5
          "
        />
      </RowIcon>
      {children}
    </Button>
  );
}
