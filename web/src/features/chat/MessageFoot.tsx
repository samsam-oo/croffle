import { Check, Ellipsis, SmilePlus, type LucideIcon } from "lucide-react";
import type { ComponentProps, ReactNode } from "react";

import { useLocale, useT } from "../../i18n";
import { Button, cn, Tooltip, useSecondPress } from "../../ui";
import type { MessageMenuEvent } from "./MessageText";
import { clockTime, exactTime } from "./messageTime";

/** How long the pointer rests on a button of the bar before its tooltip. */
const REST_MS = 300;

/** One thing to do with a message, in the bar below it and in its menu. */
export interface MessageAction {
  readonly id: string;
  readonly label: string;
  /** What its button says to a pointer on it, when that is more. */
  readonly hint?: string;
  readonly icon: LucideIcon;
  /** Has a button of its own in the bar; the others are under More. */
  readonly bar?: boolean;
  /** Cannot be undone: its button in the bar acts on the second press. */
  readonly final?: boolean;
  /** Why it cannot be done now, which is told instead of doing it. */
  readonly blocked?: string | undefined;
  readonly run: () => void;
}

/** What the bar below a message holds. */
export interface MessageBar {
  /** Opens the reactions under the button pressed, which comes first. */
  readonly onReact?:
    ((event: MessageMenuEvent, onClose: () => void) => void) | undefined;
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

/** A button of the bar: for a mouse small enough to clear the bubble above. */
function BarButton({
  label,
  icon: Icon,
  ...props
}: Omit<ComponentProps<typeof Button>, "variant" | "size" | "className"> & {
  /** Its tooltip. */
  readonly label: string;
  readonly icon: LucideIcon;
}) {
  return (
    <Tooltip label={label} placement="under" delay={REST_MS}>
      {(trigger) => (
        <Button
          {...trigger}
          {...props}
          variant="ghost"
          size="icon"
          className="
            hover:bg-secondary
            active:bg-accent
            pointer-fine:short-control pointer-fine:w-6 pointer-fine:rounded-md
          "
        >
          <Icon
            aria-hidden="true"
            className="
              size-3.5
              pointer-coarse:size-4
            "
          />
        </Button>
      )}
    </Tooltip>
  );
}

/** One that acts on the second press, and shows a check until then. */
function FinalButton({
  label,
  icon,
  run,
}: Pick<MessageAction, "label" | "icon" | "run">) {
  const t = useT();
  const { asking, props } = useSecondPress(run);
  return (
    <BarButton
      {...props}
      label={asking ? t("ui.secondPress.of", { action: label }) : label}
      icon={asking ? Check : icon}
    />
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
  const { onReact, actions = [], onMore } = bar ?? {};
  const buttons =
    actions.length === 0 &&
    onMore === undefined &&
    onReact === undefined ? null : (
      <span
        role="group"
        aria-label={t("chat.message.actions")}
        className={cn(
          `
            flex animate-rise-in gap-0.5
            pointer-coarse:gap-0
          `,
          floats
            ? `
              rounded-lg bg-surface-raised p-0.5 shadow-sm
              pointer-coarse:rounded-full pointer-coarse:p-0
            `
            : `
              -my-1
              pointer-coarse:-my-4
            `,
        )}
      >
        {onReact === undefined ? null : (
          <BarButton
            label={t("chat.react")}
            icon={SmilePlus}
            aria-haspopup="menu"
            onClick={(event) => {
              onMenu(true);
              onReact(event, () => {
                onMenu(false);
              });
            }}
          />
        )}
        {actions.map(({ id, label, hint, icon, final, run }) =>
          final === true ? (
            <FinalButton key={id} label={label} icon={icon} run={run} />
          ) : (
            <BarButton
              key={id}
              label={hint ?? label}
              {...(hint === undefined
                ? {}
                : { "aria-labelledby": undefined, "aria-label": label })}
              icon={icon}
              onClick={run}
            />
          ),
        )}
        {onMore === undefined ? null : (
          <BarButton
            label={t("chat.message.more")}
            icon={Ellipsis}
            aria-haspopup="menu"
            onClick={(event) => {
              onMenu(true);
              onMore(event, () => {
                onMenu(false);
              });
            }}
          />
        )}
      </span>
    );
  if (floats && buttons === null) {
    return null;
  }
  return floats ? (
    // Right below the bubble, also while the bar rises: the pointer never
    // leaves the message on its way there.
    <span
      className={cn(
        `
          absolute place-under z-sticky
          pointer-coarse:-mt-1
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
