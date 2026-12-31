import { Link2 } from "lucide-react";
import { useContext, useId, type ReactNode } from "react";

import { t } from "../i18n";
import { buttonVariants } from "./button";
import { cn } from "./cn";
import { SettingsJumpContext } from "./settings-target";
import { Tooltip } from "./tooltip";

/**
 * Settings page layout. Every Settings screen is one `SettingsPage` holding
 * `SettingsSection`s, each holding `SettingsGroup`s of `SettingsRow`s (or a
 * bespoke list). The page owns the typography, spacing, and surfaces; screens
 * pass content only, so none of these take a `className`.
 */
export function SettingsPage({
  title,
  picture,
  description,
  action,
  scope,
  tabs,
  wide = false,
  inOrder = false,
  children,
}: {
  readonly title: string;
  /** Before the title, such as the avatar of the bot the page is about. */
  readonly picture?: ReactNode;
  readonly description?: string | undefined;
  /** More room for pages with a list and a detail pane. */
  readonly wide?: boolean;
  /** One page-level action beside the title, such as "Add account". */
  readonly action?: ReactNode;
  /**
   * What the whole page edits, such as the bot whose settings it shows;
   * full width under the title.
   */
  readonly scope?: ReactNode;
  /**
   * The tabs that choose what the page shows, above its content; they stay
   * in view while it scrolls.
   */
  readonly tabs?: ReactNode;
  /**
   * Its sections load by themselves, and how tall each gets is not known
   * before: each shows once those above it are not `busy`, so that none
   * moves while the page loads.
   */
  readonly inOrder?: boolean;
  readonly children: ReactNode;
}) {
  const titleId = useId();
  return (
    <section
      data-slot="settings-page"
      aria-labelledby={titleId}
      className={cn(
        "mx-auto flex w-full min-w-0 flex-col gap-6",
        wide ? "settings-wide" : "settings-page",
      )}
    >
      {/* The shell supplies the visible page title on narrow screens. */}
      <header
        className={cn(
          `
            flex flex-wrap gap-x-4 gap-y-2
            max-sm:items-center max-sm:gap-y-1
          `,
          picture === undefined ? "items-start" : "items-center",
          // The title alone, not shown there, takes no room either.
          picture === undefined &&
            description === undefined &&
            action === undefined &&
            scope === undefined &&
            "max-md:sr-only",
        )}
      >
        {picture}
        <div
          className="
            flex min-w-0 flex-1 basis-1/2 flex-col gap-1
            max-sm:contents
          "
        >
          <h3
            id={titleId}
            data-slot="settings-page-title"
            tabIndex={-1}
            className="
              text-2xl font-semibold tracking-tight wrap-break-word
              text-foreground
              focus:outline-none
              max-md:sr-only
            "
          >
            {title}
          </h3>
          {description === undefined ? null : (
            <p
              className="
                text-sm leading-normal text-muted-foreground
                max-sm:order-1 max-sm:basis-full
              "
            >
              {description}
            </p>
          )}
        </div>
        {action === undefined ? null : (
          <div className="flex shrink-0 items-center gap-2">{action}</div>
        )}
        {scope === undefined ? null : (
          <div
            className="
              min-w-0 basis-full
              max-sm:order-1
            "
          >
            {scope}
          </div>
        )}
      </header>
      {/* Its height is in `settings-scroll`; the margins keep the room around
          it as it is and cover the focus outlines that scroll under it. */}
      {tabs === undefined ? null : (
        <div
          data-slot="settings-tabs"
          className="sticky -top-1 z-sticky -m-1 flex min-w-0 bg-background p-1"
        >
          {tabs}
        </div>
      )}
      <div
        className={cn(
          "flex min-w-0 flex-col gap-6",
          inOrder && "settings-in-order",
        )}
      >
        {children}
      </div>
    </section>
  );
}

/**
 * The link to one setting, beside its title. A press reveals the setting `id`
 * and puts it in the address; held with a key such as Ctrl, or copied from
 * the browser's menu, it is an ordinary link to `href`. A jump to the setting
 * focuses the control after it (`data-settings-link`).
 */
function SettingsLink({
  href,
  id,
  title,
}: {
  readonly href: string;
  readonly id: string;
  /** What the setting is called, for the link's name. */
  readonly title: string;
}) {
  const jumps = useContext(SettingsJumpContext);
  return (
    <Tooltip label={t("settings.linkTo", { setting: title })}>
      {(trigger) => (
        <a
          {...trigger}
          href={href}
          data-settings-link=""
          onClick={(event) => {
            if (
              jumps === null ||
              event.altKey ||
              event.ctrlKey ||
              event.metaKey ||
              event.shiftKey
            ) {
              return;
            }
            event.preventDefault();
            jumps.jump(id);
          }}
          className={cn(
            buttonVariants({ variant: "ghost", size: "icon" }),
            `
              -my-1
              pointer-coarse:-my-3
            `,
          )}
        >
          <Link2 aria-hidden="true" className="size-4" />
        </a>
      )}
    </Tooltip>
  );
}

/**
 * A titled part of a page. The description is a footnote under the groups,
 * as in macOS settings.
 */
export function SettingsSection({
  title,
  action,
  description,
  id,
  href,
  busy,
  children,
}: {
  readonly title?: string | undefined;
  /** An action for this section, beside the title when it fits. */
  readonly action?: ReactNode;
  readonly description?: ReactNode;
  /** DOM id that Settings search can jump to. */
  readonly id?: string | undefined;
  /** The address that opens it at `id`; shows a link beside the title. */
  readonly href?: string | undefined;
  /**
   * Its controls are still loading: Settings search waits until it is not
   * busy before revealing and focusing it.
   */
  readonly busy?: boolean | undefined;
  readonly children: ReactNode;
}) {
  const titleId = useId();
  const heading =
    title === undefined ? null : (
      <h4
        id={titleId}
        className="px-1 text-base font-semibold wrap-break-word text-foreground"
      >
        {title}
      </h4>
    );
  const label =
    title === undefined || href === undefined || id === undefined ? (
      heading
    ) : (
      <div className="flex min-w-0 items-center gap-1">
        {heading}
        <SettingsLink href={href} id={id} title={title} />
      </div>
    );
  return (
    <section
      id={id}
      data-slot="settings-section"
      aria-labelledby={title === undefined ? undefined : titleId}
      aria-busy={busy === true ? true : undefined}
      className={cn(
        "flex min-w-0 scroll-m-6 flex-col gap-3 rounded-2xl",
        action !== undefined && "md:not-first:mt-2",
      )}
    >
      {action === undefined ? (
        label
      ) : (
        <div className="flex flex-wrap items-center justify-between gap-2">
          {label}
          {action}
        </div>
      )}
      <div className="flex min-w-0 flex-col gap-3">{children}</div>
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
        "flex min-w-0 scroll-m-6 flex-col rounded-2xl",
        layout === "list" ? "gap-2" : "bg-surface-raised",
      )}
    >
      {children}
    </div>
  );
}

/**
 * One setting: what it is on the left, its value and control on the right.
 * The label is plain content, not a `<label>`, so the control carries its
 * own accessible name. On narrow screens a control too wide to stay beside
 * the label wraps under it (`settings-row-text`).
 */
export function SettingsRow({
  label,
  description,
  control,
  leading,
  id,
}: {
  readonly label: ReactNode;
  readonly description?: ReactNode;
  readonly control: ReactNode;
  /** Decorative icon before the text; controls stay independently aligned. */
  readonly leading?: ReactNode;
  /** DOM id that Settings search can jump to. */
  readonly id?: string | undefined;
}) {
  return (
    <div
      id={id}
      data-slot="settings-row"
      className="
        flex settings-row scroll-m-6 flex-wrap items-center gap-x-4 gap-y-2
        rounded-2xl px-5 py-4
      "
    >
      <div className="settings-row-text flex min-w-0 items-center gap-3">
        {leading === undefined ? null : (
          <span aria-hidden="true" className="contents text-muted-foreground">
            {leading}
          </span>
        )}
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <div className="text-sm font-medium wrap-break-word text-foreground">
            {label}
          </div>
          {description === undefined ? null : (
            <div className="text-sm leading-normal text-muted-foreground">
              {description}
            </div>
          )}
        </div>
      </div>
      <div
        className="
          ml-auto flex max-w-full min-w-0 items-center gap-2
          max-sm:empty:hidden
        "
      >
        {control}
      </div>
    </div>
  );
}
