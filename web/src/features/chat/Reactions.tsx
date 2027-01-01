import { Plus } from "lucide-react";
import { useEffect, useMemo, useSyncExternalStore } from "react";

import { listFormat, t, useLocale } from "../../i18n";
import { Button, cn, Tooltip, useMenuClose, type Anchor } from "../../ui";
import {
  givenBy,
  QUICK_REACTIONS,
  reactionLabel,
  withGiven,
  type AskedReactions,
  type Reaction,
} from "./reactionState";

const andList = listFormat();
const NONE: readonly Reaction[] = [];

/** What the messages of a chat share of their reactions; stays the same. */
export interface Reacting {
  readonly asked: AskedReactions;
  /** The user, as `Reaction.by` names them. */
  readonly me: string;
  /** Gives or takes back; undefined where nobody can. */
  readonly onReact:
    ((key: string, emoji: string, on: boolean) => void) | undefined;
}

/**
 * The reactions to the message `id`, below its bubble, one's own with a border.
 * A press takes one's own back or joins another's. With `counts`, as where
 * several people are, each tells how many gave it, and a pointer or the
 * keyboard on it always whose it is.
 */
export function ReactionChips({
  id,
  reactions = NONE,
  reacting: { asked, me, onReact },
  namesOf,
  counts = false,
  mine,
}: {
  readonly id: string;
  /** As the log has them. */
  readonly reactions: readonly Reaction[] | undefined;
  readonly reacting: Reacting;
  readonly namesOf: (by: readonly string[]) => readonly string[];
  readonly counts?: boolean;
  /** The message is the user's own, so at the right. */
  readonly mine: boolean;
}) {
  useLocale();
  const given = useSyncExternalStore(asked.subscribe, () => asked.of(id));
  useEffect(() => {
    asked.tell(id, givenBy(reactions, me));
  }, [asked, id, reactions, me]);
  useEffect(
    () => () => {
      asked.forget(id);
    },
    [asked, id],
  );
  const shown = useMemo(
    () => withGiven(reactions, given, me),
    [reactions, given, me],
  );
  return shown.length === 0 ? null : (
    <span
      role="group"
      aria-label={t("chat.react.group")}
      className={cn("flex max-w-full flex-wrap gap-1", mine && "justify-end")}
    >
      {shown.map(({ emoji, by }) => {
        const own = by.includes(me);
        const names = andList(namesOf(by));
        return (
          <Tooltip key={emoji} label={names} placement="under">
            {(trigger) => (
              <Button
                {...trigger}
                variant="ghost"
                size="sm"
                aria-labelledby={undefined}
                aria-label={
                  counts
                    ? t("chat.react.chip", {
                        emoji: reactionLabel(emoji),
                        count: by.length,
                        names,
                      })
                    : t("chat.react.by", { emoji: reactionLabel(emoji), names })
                }
                aria-pressed={own}
                aria-disabled={onReact === undefined || undefined}
                onClick={() => {
                  onReact?.(id, emoji, !own);
                }}
                // The pill is smaller than what a finger presses.
                className="
                  group/chip -my-0.5 min-w-0 px-0
                  hover:bg-transparent
                  active:bg-transparent
                  aria-pressed:bg-transparent
                  aria-pressed:hover:bg-transparent
                  aria-pressed:active:bg-transparent
                  pointer-coarse:-my-2
                "
              >
                <span
                  className={cn(
                    `
                      flex items-center gap-1 rounded-full border px-2 py-1
                      text-xs text-foreground tabular-nums shadow-sm
                      transition-colors duration-150 ease-standard
                    `,
                    own
                      ? "border-primary bg-accent text-accent-foreground"
                      : `
                        border-transparent bg-surface-raised
                        group-hover/chip:bg-muted
                      `,
                  )}
                >
                  <span aria-hidden="true" className="emoji-glyph text-base">
                    {emoji}
                  </span>
                  {counts ? by.length : null}
                </span>
              </Button>
            )}
          </Tooltip>
        );
      })}
    </span>
  );
}

/** What a press away is, in the menu of a message, and the way to the rest. */
export function ReactionStrip({
  own,
  onPick,
  onMore,
}: {
  /** What the user has given already, which a press takes back. */
  readonly own: ReadonlySet<string>;
  readonly onPick: (emoji: string, on: boolean) => void;
  /** Gets where the strip was. */
  readonly onMore: (strip: Anchor) => void;
}) {
  const close = useMenuClose();
  return (
    <>
      {QUICK_REACTIONS.map(({ emoji, name }) => (
        <Button
          key={emoji}
          role="menuitemcheckbox"
          aria-checked={own.has(emoji)}
          aria-label={t(name)}
          tabIndex={-1}
          variant="ghost"
          size="icon"
          className="
            emoji-button
            aria-checked:bg-accent
            aria-checked:hover:bg-accent
          "
          onClick={() => {
            close();
            onPick(emoji, !own.has(emoji));
          }}
        >
          <span
            aria-hidden="true"
            className="
              emoji-glyph text-lg
              pointer-coarse:text-2xl
            "
          >
            {emoji}
          </span>
        </Button>
      ))}
      <Button
        role="menuitem"
        aria-haspopup="dialog"
        aria-label={t("chat.react.more")}
        tabIndex={-1}
        variant="secondary"
        size="icon"
        className="emoji-button"
        onClick={({ currentTarget }) => {
          const { left, right, top, bottom } = (
            currentTarget.parentElement ?? currentTarget
          ).getBoundingClientRect();
          close();
          onMore({ left, right, top, bottom });
        }}
      >
        <Plus aria-hidden="true" className="size-4" />
      </Button>
    </>
  );
}
