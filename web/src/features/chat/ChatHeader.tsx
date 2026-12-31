import { ChevronDown } from "lucide-react";
import type { ReactNode, Ref } from "react";

import { Button, cn, menuTrigger, type MenuEvent } from "../../ui";

/**
 * The top row of a chat, of any kind. On a narrow screen it is a bar over the
 * log. From `lg` up its parts float over the log, which fades out under them
 * (LogEdges): Back and Forward of the workspace at the left, which this keeps
 * room for, the heading in the middle, and the model and `actions` at the
 * right. Between them the log takes the pointer. In a narrow pane
 * (`chat-narrow`) the model has a line of its own.
 */
export function ChatHeader({
  navigation,
  model,
  actions,
  children,
}: {
  /** Shown first, such as a way back to the bot list. */
  readonly navigation?: ReactNode;
  /** The chat's model choice from `lg` up, or the way to set one up. */
  readonly model?: ReactNode;
  /** Shown last, such as the screen of this chat. */
  readonly actions?: ReactNode;
  /** The heading. */
  readonly children: ReactNode;
}) {
  return (
    <header
      data-tauri-drag-region="deep"
      className="
        flex shrink-0 items-center
        max-lg:pane-header
        lg:pointer-events-none lg:window-drag lg:absolute lg:inset-x-0 lg:top-0
        lg:z-overlay lg:grid lg:header-columns lg:gap-2 lg:px-2 lg:pt-2
      "
    >
      <div
        className="
          max-lg:contents
          lg:flex lg:pane-lead
        "
      >
        <div
          className="
            max-lg:contents
            lg:pointer-events-auto
          "
        >
          {navigation}
        </div>
      </div>
      {children}
      <div
        className="
          max-lg:contents
          lg:flex lg:items-center lg:justify-end lg:gap-2
        "
      >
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
            max-lg:contents
            lg:pointer-events-auto lg:flex lg:gap-2
          "
        >
          {actions}
        </div>
      </div>
    </header>
  );
}

/**
 * The heading of a chat from `lg` up, as a pill: who or what it is, more
 * about it while there is room, and what is going on. With `onClick` it opens
 * something, with `menu` a menu under it, else it is only text.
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
          className="
            min-w-0 truncate border-l border-border pl-2 text-xs font-normal
            text-muted-foreground
            chat-narrow:hidden
          "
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
  `);
  const start = lead === undefined ? "pl-1" : "pl-3";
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
 * What lies over the edges of a chat's log from `lg` up: it fades out under
 * the header and above the message field. Right after the log, which is a
 * `peer`, so that the ring of its focus shows whole, over the fades. None of
 * it takes the pointer.
 */
export function LogEdges() {
  return (
    <>
      <div
        aria-hidden="true"
        className="
          pointer-events-none absolute inset-x-0 top-0 z-sticky h-20
          floating-fade
          max-lg:hidden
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
          max-lg:hidden
        "
      />
    </>
  );
}
