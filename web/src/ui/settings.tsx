import { useId, type ReactNode } from "react";

import { cn } from "./cn";

/**
 * Settings page layout. Every Settings screen is one `SettingsPage` holding
 * `SettingsSection`s, each holding `SettingsGroup`s of `SettingsRow`s (or a
 * bespoke list). The page owns the typography, spacing, and surfaces; screens
 * pass content only, so none of these take a `className`.
 */
export function SettingsPage({
  title,
  description,
  action,
  scope,
  children,
}: {
  readonly title: string;
  readonly description: string;
  /** One page-level action beside the title, such as "Add account". */
  readonly action?: ReactNode;
  /**
   * What the whole page edits, such as the bot whose settings it shows;
   * full width under the title.
   */
  readonly scope?: ReactNode;
  readonly children: ReactNode;
}) {
  const titleId = useId();
  return (
    <section
      data-slot="settings-page"
      aria-labelledby={titleId}
      className="flex flex-col gap-5"
    >
      <header className="flex flex-wrap items-start gap-x-4 gap-y-2">
        <div className="flex min-w-0 flex-1 basis-1/2 flex-col gap-1">
          <h3
            id={titleId}
            data-slot="settings-page-title"
            tabIndex={-1}
            className="
              text-2xl font-semibold wrap-break-word text-foreground
              focus:outline-none
            "
          >
            {title}
          </h3>
          <p className="text-base leading-normal text-muted-foreground">
            {description}
          </p>
        </div>
        {action === undefined ? null : (
          <div className="flex shrink-0 items-center gap-2">{action}</div>
        )}
        {scope === undefined ? null : (
          <div className="min-w-0 basis-full">{scope}</div>
        )}
      </header>
      <div className="flex flex-col gap-4">{children}</div>
    </section>
  );
}

/**
 * A titled part of a page. The description is a footnote under the groups,
 * as in macOS settings.
 */
export function SettingsSection({
  title,
  description,
  id,
  busy,
  children,
}: {
  readonly title?: string | undefined;
  readonly description?: ReactNode;
  /** DOM id that Settings search can jump to. */
  readonly id?: string | undefined;
  /**
   * Its controls are still loading: Settings search waits until it is not
   * busy before revealing and focusing it.
   */
  readonly busy?: boolean | undefined;
  readonly children: ReactNode;
}) {
  const titleId = useId();
  return (
    <section
      id={id}
      data-slot="settings-section"
      aria-labelledby={title === undefined ? undefined : titleId}
      aria-busy={busy === true ? true : undefined}
      className="flex scroll-m-6 flex-col gap-2 rounded-xl"
    >
      {title === undefined ? null : (
        <h4
          id={titleId}
          className="
            px-1 text-base font-semibold wrap-break-word text-foreground
          "
        >
          {title}
        </h4>
      )}
      <div className="flex flex-col gap-2">{children}</div>
      {description === undefined ? null : (
        <div className="px-1 text-sm leading-normal text-muted-foreground">
          {description}
        </div>
      )}
    </section>
  );
}

/**
 * A raised tonal surface holding rows. Rows are separated by spacing, never
 * by lines (ADR 0024). As a `list`, it draws no surface of its own: its
 * items are surfaces, stacked with the same gap as groups.
 */
export function SettingsGroup({
  children,
  id,
  layout,
}: {
  readonly children: ReactNode;
  /** DOM id that Settings search can jump to. */
  readonly id?: string | undefined;
  readonly layout?: "list" | undefined;
}) {
  return (
    <div
      id={id}
      data-slot="settings-group"
      className={cn(
        "flex scroll-m-6 flex-col rounded-xl",
        layout === "list" ? "gap-2" : "bg-surface-raised py-1",
      )}
    >
      {children}
    </div>
  );
}

/**
 * One setting: what it is on the left, its value and control on the right.
 * The label is plain content, not a `<label>`, so the control carries its
 * own accessible name. On narrow screens the control wraps under the label.
 */
export function SettingsRow({
  label,
  description,
  control,
  id,
}: {
  readonly label: ReactNode;
  readonly description?: ReactNode;
  readonly control: ReactNode;
  /** DOM id that Settings search can jump to. */
  readonly id?: string | undefined;
}) {
  return (
    <div
      id={id}
      data-slot="settings-row"
      className="
        flex settings-row scroll-m-6 flex-wrap items-center gap-x-4 gap-y-2
        rounded-xl px-3 py-1
      "
    >
      <div className="flex min-w-0 flex-1 basis-24 flex-col gap-0.5">
        <div className="text-base font-medium wrap-break-word text-foreground">
          {label}
        </div>
        {description === undefined ? null : (
          <div className="text-sm leading-normal text-muted-foreground">
            {description}
          </div>
        )}
      </div>
      <div className="ml-auto flex max-w-full min-w-0 items-center gap-2">
        {control}
      </div>
    </div>
  );
}
