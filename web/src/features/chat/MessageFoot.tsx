import { Ellipsis, type LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

import { useLocale, useT } from "../../i18n";
import { Button, cn, Tooltip } from "../../ui";
import type { MessageMenuEvent } from "./MessageText";
import { clockTime, exactTime } from "./messageTime";

/** One thing to do with a message, in the bar below it and in its menu. */
export interface MessageAction {
  readonly id: string;
  readonly label: string;
  /** What its button says to a pointer on it, when that is more. */
  readonly hint?: string;
  readonly icon: LucideIcon;
  /** Has a button of its own in the bar; the others are under More. */
  readonly bar?: boolean;
  /** Why it cannot be done now, which is told instead of doing it. */
  readonly blocked?: string | undefined;
  readonly run: () => void;
}

/** What the bar below a message holds. */
export interface MessageBar {
  /** Those with a button of their own, in order. */
  readonly actions: readonly MessageAction[];
  /**
   * Opens a menu with the others under the button pressed, and calls `onClose`
   * once it is closed; without others there is none.
   */
  readonly onMore?:
    ((event: MessageMenuEvent, onClose: () => void) => void) | undefined;
}

/** When a message was sent, small, with the exact time for a pointer on it. */
export function MessageTime({
  time,
  mine,
}: {
  readonly time: number;
  readonly mine: boolean;
}) {
  useLocale();
  return (
    <Tooltip
      label={exactTime(time)}
      placement="under"
      align={mine ? "end" : "start"}
    >
      {() => (
        // The exact time is no name for it: that is in `dateTime`.
        <time
          dateTime={new Date(time).toISOString()}
          className="
            rounded-full px-2 text-xs whitespace-nowrap text-muted-foreground
            transition-colors
            hover:bg-muted
          "
        >
          {clockTime(time)}
        </time>
      )}
    </Tooltip>
  );
}

/**
 * The line under a message: its `state`, which is its time or what became of
 * sending it, and, while the pointer or the keyboard is on the message, the
 * `bar` with what can be done with it. Only the last of a person's or bot's
 * messages in a row has a `state`, whose line keeps its height whether the bar
 * shows or not. The bar of any other message floats over the gap below it, so
 * nothing moves.
 */
export function MessageFoot({
  mine,
  state,
  bar,
  onMenu,
}: {
  readonly mine: boolean;
  readonly state: ReactNode;
  /** Null while the message is not pointed at. */
  readonly bar: MessageBar | null;
  /** Told as the menu of More opens and closes. */
  readonly onMenu: (open: boolean) => void;
}) {
  const t = useT();
  const floats = state === null;
  const { actions = [], onMore } = bar ?? {};
  const buttons =
    actions.length === 0 && onMore === undefined ? null : (
      <span
        role="group"
        aria-label={t("chat.message.actions")}
        className="
          -my-2 flex
          pointer-coarse:-my-4
        "
      >
        {actions.map(({ id, label, hint, icon: Icon, run }) => (
          <Tooltip key={id} label={hint ?? label} placement="under">
            {(trigger) => (
              <Button
                {...trigger}
                {...(hint === undefined
                  ? {}
                  : { "aria-labelledby": undefined, "aria-label": label })}
                variant="ghost"
                size="icon"
                onClick={run}
              >
                <Icon aria-hidden="true" className="size-4" />
              </Button>
            )}
          </Tooltip>
        ))}
        {onMore === undefined ? null : (
          <Tooltip label={t("chat.message.more")} placement="under">
            {(trigger) => (
              <Button
                {...trigger}
                variant="ghost"
                size="icon"
                aria-haspopup="menu"
                onClick={(event) => {
                  onMenu(true);
                  onMore(event, () => {
                    onMenu(false);
                  });
                }}
              >
                <Ellipsis aria-hidden="true" className="size-4" />
              </Button>
            )}
          </Tooltip>
        )}
      </span>
    );
  if (floats && buttons === null) {
    return null;
  }
  return floats ? (
    <span
      className={cn(
        `
          absolute place-under z-sticky -mt-1 flex rounded-full
          bg-surface-raised py-2 shadow-sm
          pointer-coarse:py-4
        `,
        mine ? "right-0" : "left-0",
      )}
    >
      {buttons}
    </span>
  ) : (
    <span
      className={cn(
        "flex min-h-4 max-w-full items-center gap-1",
        mine ? "justify-end" : null,
      )}
    >
      {state}
      {buttons}
    </span>
  );
}
