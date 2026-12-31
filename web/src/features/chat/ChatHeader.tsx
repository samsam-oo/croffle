import { ChevronDown } from "lucide-react";
import type { ReactNode, Ref } from "react";

import { Button, cn, menuTrigger, type MenuEvent } from "../../ui";
import { AlertsOpenerContext, type AlertsOpener } from "../inbox/alertsOpener";

/**
 * The top row of a chat, of any kind. Its parts float over the log, which
 * fades out under them (LogEdges): Back at the left, the heading in the middle,
 * and the model and `actions` at the right. Between them the log takes the
 * pointer. From `lg` up the workspace has its Back and Forward at the left,
 * which this keeps room for, and in a narrow pane (`chat-narrow`) the model has
 * a line of its own.
 */
export function ChatHeader({
  navigation,
  model,
  actions,
  alerts = null,
  children,
}: {
  /** Shown first, such as a way back to the bot list. */
  readonly navigation?: ReactNode;
  /** The chat's model choice from `lg` up, or the way to set one up. */
  readonly model?: ReactNode;
  /** Shown last, such as the screen of this chat. */
  readonly actions?: ReactNode;
  /** Takes the notifications among the `actions` into the heading's menu. */
  readonly alerts?: AlertsOpener | null;
  /** The heading. */
  readonly children: ReactNode;
}) {
  return (
    <header
      data-tauri-drag-region="deep"
      className="
        pointer-events-none window-drag absolute inset-x-0 top-0 z-overlay grid
        header-columns items-center gap-2 px-3 pt-2
        lg:px-2
      "
    >
      <div
        className="
          flex
          lg:pane-lead
        "
      >
        <div
          className="
            pointer-events-auto
            max-lg:floating-buttons
          "
        >
          {navigation}
        </div>
      </div>
      {children}
      <div className="flex items-center justify-end gap-2">
        {model ? (
          <div
            data-slot="model-pill"
            className="
              pointer-events-auto relative flex rounded-full bg-input
              chat-narrow:absolute chat-narrow:top-12 chat-narrow:right-2
              chat-narrow:pointer-coarse:top-16
            "
          >
            {model}
          </div>
        ) : null}
        <div
          className="
            pointer-events-auto flex gap-2
            max-lg:floating-buttons
          "
        >
          <AlertsOpenerContext value={alerts}>{actions}</AlertsOpenerContext>
        </div>
      </div>
    </header>
  );
}

/**
 * The heading of a chat, as a pill: who or what it is, more about it while
 * there is room, and what is going on, which below `lg` takes the place of
 * more. With `onClick` it opens something, with `menu` a menu under it, else
 * it is only text.
 */
export function HeadingPill({
  ref,
  lead,
  avatar,
  title,
  detail,
  status,
  hint,
  opens,
  tooltip,
  popup,
  disabled = false,
  onClick,
  menu,
  onMenu,
}: {
  readonly ref?: Ref<HTMLButtonElement>;
  /** A word before the avatar. */
  readonly lead?: string;
  readonly avatar: ReactNode;
  readonly title: ReactNode;
  readonly detail?: ReactNode;
  readonly status?: ReactNode;
  /** What pressing it does, before and after its words, for assistive
   * technology only. */
  readonly hint?: string;
  readonly opens?: string;
  readonly tooltip?: string | undefined;
  /** It opens a dialog, not a page. */
  readonly popup?: boolean;
  readonly disabled?: boolean;
  readonly onClick?: ((opener: HTMLButtonElement) => void) | undefined;
  /** Opens the menu of the chat, instead of `onClick`; see `useChatMenu`. */
  readonly menu?: ((event: MenuEvent) => void) | undefined;
  /** Opens its quick actions; only with `onClick` or `menu`. */
  readonly onMenu?: (event: MenuEvent) => void;
}) {
  const content = (
    <>
      {lead === undefined ? null : (
        <span className="font-normal text-muted-foreground">{lead}</span>
      )}{" "}
      {avatar} <bdi className="min-w-0 truncate font-semibold">{title}</bdi>{" "}
      {detail ? (
        <span
          className={cn(
            `
              min-w-0 truncate border-l border-border pl-2 text-xs font-normal
              text-muted-foreground
              max-lg:pill-aside max-lg:text-sm
              phone-small:hidden
              chat-narrow:hidden
            `,
            status && "max-lg:hidden",
          )}
        >
          {detail}
        </span>
      ) : null}{" "}
      {status}
    </>
  );
  const look = cn(`
    max-w-full min-w-0 shrink gap-2 rounded-full bg-input pr-3 text-left text-sm
    text-foreground cut-input
    max-lg:floating-chip max-lg:text-lg
  `);
  const start =
    lead === undefined
      ? `
        pl-1
        max-lg:pl-1.5
      `
      : "pl-3";
  if (onClick === undefined && menu === undefined) {
    return (
      <span className={cn("flex min-h-8 items-center", look, start)}>
        {content}
      </span>
    );
  }
  return (
    <Button
      ref={ref}
      variant="ghost"
      size="sm"
      title={tooltip}
      aria-haspopup={menu !== undefined ? "menu" : popup ? "dialog" : undefined}
      disabled={disabled}
      onClick={(event) => {
        if (menu !== undefined) menu(event);
        else onClick?.(event.currentTarget);
      }}
      {...(onMenu && menuTrigger(onMenu))}
      className={cn(
        look,
        start,
        `
          hover:bg-secondary hover:cut-secondary
          disabled:opacity-100
          data-held:select-none
        `,
      )}
    >
      {hint === undefined ? null : <span className="sr-only">{hint}</span>}{" "}
      {content}{" "}
      {opens === undefined ? null : <span className="sr-only">{opens}</span>}
      <ChevronDown
        aria-hidden="true"
        className="
          -ml-1 size-4 shrink-0 text-muted-foreground
          chat-narrow:ml-0
        "
      />
    </Button>
  );
}

/**
 * What lies over the edges of a chat's log: it fades out under the header and,
 * from `lg` up, above the message field. Right after the log, which is a
 * `peer`, so that the ring of its focus shows whole, over the fades. None of
 * it takes the pointer.
 */
export function LogEdges() {
  return (
    <>
      <div
        aria-hidden="true"
        className="
          pointer-events-none absolute inset-x-0 top-0 z-sticky log-head
          floating-fade
        "
      />
      <div
        aria-hidden="true"
        className="
          pointer-events-none absolute inset-x-0 bottom-0 z-sticky h-8
          floating-fade-up
          max-lg:hidden
        "
      />
      <div
        aria-hidden="true"
        className="
          pointer-events-none absolute inset-0 z-sticky
          peer-focus-visible:inset-ring-2 peer-focus-visible:inset-ring-ring
        "
      />
    </>
  );
}
