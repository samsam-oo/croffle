import { ChevronsUpDownIcon } from "lucide-react";
import type { ComponentProps, ReactNode } from "react";

import { cn } from "./cn";

export type SettingsSelectProps = Omit<ComponentProps<"select">, "className">;

/**
 * A compact native select for a settings row, on the same soft fill as
 * `Input`. Native, so it gets the platform picker on touch. Give it an
 * `aria-label` when the row label is its only visible name. The chevron is
 * absolutely positioned in a flex box, so it is centered without offsets.
 *
 * It is as wide as the chosen option (`field-sizing: content`), not the
 * longest one, and never wider than its box: a long choice truncates.
 * Browsers without `field-sizing` keep the native width, still capped by the
 * box. Spacing is in rem, so the padding and chevron follow text zoom.
 */
export function SettingsSelect(props: SettingsSelectProps) {
  return (
    <span className="relative inline-flex max-w-full min-w-0 items-center">
      <select
        data-slot="settings-select"
        className="
          field-sizing-content min-h-8 max-w-full min-w-0 cursor-pointer
          appearance-none truncate rounded-lg bg-input py-1 pr-6 pl-3 text-base
          text-foreground transition-colors duration-150 ease-standard
          hover:bg-muted
          focus-visible:outline-2 focus-visible:outline-offset-2
          focus-visible:outline-ring
          disabled:cursor-not-allowed disabled:opacity-50
          aria-invalid:inset-ring-2 aria-invalid:inset-ring-destructive
          pointer-coarse:min-h-11 pointer-coarse:text-lg
        "
        {...props}
      />
      <ChevronsUpDownIcon
        aria-hidden="true"
        className="
          pointer-events-none absolute right-2 size-4 text-muted-foreground
        "
      />
    </span>
  );
}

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
            transition-colors duration-150 ease-standard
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
              h-5 w-5 rounded-full shadow-sm transition duration-200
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
