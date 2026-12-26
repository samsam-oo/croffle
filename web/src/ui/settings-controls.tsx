import type { ReactNode } from "react";

import { cn } from "./cn";

/**
 * An on/off switch (`role="switch"`) that applies at once. The label is its
 * accessible name; the row beside it shows the visible text. Unchecked, the
 * thumb is dark on a light track; checked, light on the ink track, so the
 * state never rests on a faint tone.
 */
export function Switch({
  label,
  checked,
  disabled = false,
  onCheckedChange,
}: {
  readonly label: string;
  readonly checked: boolean;
  readonly disabled?: boolean | undefined;
  readonly onCheckedChange: (checked: boolean) => void;
}) {
  return (
    <button
      data-slot="switch"
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => {
        onCheckedChange(!checked);
      }}
      className="
        group inline-flex min-h-8 shrink-0 cursor-pointer items-center
        rounded-full
        focus-visible:outline-2 focus-visible:outline-offset-2
        focus-visible:outline-ring
        disabled:cursor-not-allowed disabled:opacity-50
        pointer-coarse:min-h-11
      "
    >
      <span
        aria-hidden="true"
        data-slot="switch-track"
        className={cn(
          `
            inline-flex h-6 w-10 items-center rounded-full p-0.5
            transition-colors duration-200 ease-standard
          `,
          checked
            ? `
              bg-primary
              group-hover:bg-primary/88
              group-active:bg-primary/80
            `
            : `
              bg-secondary
              group-hover:bg-accent
              group-active:bg-accent
            `,
        )}
      >
        <span
          data-slot="switch-thumb"
          className={cn(
            `
              h-5 w-5 rounded-full shadow-sm switch-thumb duration-200
              ease-standard
            `,
            checked
              ? "translate-x-4 bg-primary-foreground"
              : "translate-x-0 bg-muted-foreground",
          )}
        />
      </span>
    </button>
  );
}

/**
 * Re-scopes the light or dark tokens (and text color) for its contents,
 * whatever the page theme, for theme previews. It renders no box of its own
 * (`display: contents`), so it is valid inside buttons and phrasing content.
 */
export function ThemeScope({
  theme,
  children,
}: {
  readonly theme: "light" | "dark";
  readonly children: ReactNode;
}) {
  return (
    <span data-theme={theme} className="contents">
      {children}
    </span>
  );
}
