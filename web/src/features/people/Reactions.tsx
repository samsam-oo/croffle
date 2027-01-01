import { useState } from "react";

import { listFormat, t, useLocale } from "../../i18n";
import {
  Button,
  cn,
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  Tooltip,
} from "../../ui";
import { PlainText } from "../chat/PlainText";
import { quoteText } from "../chat/quoteText";
import { REACTIONS } from "./roomLog";
import { memberLabel, type Member, type Message } from "./types";

const andList = listFormat();

/** Gives the focus back to what had it when the dialog opened. */
export function useOpener(): (event: Event) => void {
  const [opener] = useState(() => document.activeElement);
  return (event) => {
    event.preventDefault();
    if (opener instanceof HTMLElement) opener.focus({ preventScroll: true });
  };
}

function nameOf(emoji: string): string {
  const known = REACTIONS.find((reaction) => reaction.emoji === emoji);
  return known === undefined ? emoji : t(known.name);
}

function peopleOf(
  by: readonly string[],
  me: string,
  members: readonly Member[],
): string[] {
  return by.flatMap((user) => {
    if (user === me) return [t("people.you")];
    const member = members.find(({ id }) => id === user);
    return member === undefined ? [] : [memberLabel(member, members)];
  });
}

interface Reacting {
  readonly me: string;
  readonly members: readonly Member[];
}

/**
 * The emoji people added to `post`, each with how many did, and for a pointer
 * or the keyboard on it who. A press adds one's own or takes it back.
 */
export function ReactionChips({
  post: { reactions = [] },
  me,
  members,
  mine,
  onReact,
}: Reacting & {
  readonly post: Message;
  /** The post is the user's own, so at the right. */
  readonly mine: boolean;
  /** Undefined while nobody can. */
  readonly onReact: ((emoji: string, on: boolean) => void) | undefined;
}) {
  useLocale();
  return reactions.length === 0 ? null : (
    <span
      role="group"
      aria-label={t("people.react.group")}
      className={cn("flex max-w-full flex-wrap gap-1", mine && "justify-end")}
    >
      {reactions.map(({ emoji, by }) => {
        const own = by.includes(me);
        const names = andList(peopleOf(by, me, members));
        return (
          <Tooltip key={emoji} label={names} placement="under">
            {(trigger) => (
              <Button
                {...trigger}
                variant="ghost"
                size="sm"
                aria-labelledby={undefined}
                aria-label={t("people.react.chip", {
                  emoji: nameOf(emoji),
                  count: by.length,
                  names,
                })}
                aria-pressed={own}
                aria-disabled={onReact === undefined || undefined}
                onClick={() => {
                  onReact?.(emoji, !own);
                }}
                className={cn(
                  `
                    min-w-0 rounded-full border bg-surface-raised px-2 text-xs
                    text-foreground tabular-nums shadow-sm
                    aria-pressed:bg-accent aria-pressed:text-accent-foreground
                    aria-pressed:hover:bg-accent
                    aria-pressed:hover:text-accent-foreground
                    aria-pressed:active:bg-accent
                  `,
                  own ? "border-primary" : "border-transparent",
                )}
              >
                <span aria-hidden="true" className="text-sm">
                  {emoji}
                </span>
                {by.length}
              </Button>
            )}
          </Tooltip>
        );
      })}
    </span>
  );
}

/** All the emoji there are for `post`, of which a press takes one. */
export function ReactionPicker({
  post,
  me,
  onReact,
  onClose,
}: {
  readonly post: Message;
  readonly me: string;
  readonly onReact: (emoji: string, on: boolean) => void;
  readonly onClose: () => void;
}) {
  useLocale();
  const restore = useOpener();
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogContent onCloseAutoFocus={restore}>
        <DialogHeader>
          <DialogTitle>{t("people.react")}</DialogTitle>
          <DialogDescription className="truncate">
            <PlainText text={quoteText(post.text)} strict />
          </DialogDescription>
        </DialogHeader>
        <DialogBody>
          <div
            role="group"
            aria-label={t("people.react")}
            className="grid grid-cols-4 gap-2"
          >
            {REACTIONS.map(({ emoji, name }) => {
              const own =
                post.reactions
                  ?.find((reaction) => reaction.emoji === emoji)
                  ?.by.includes(me) === true;
              return (
                <Button
                  key={emoji}
                  variant="secondary"
                  aria-label={t(name)}
                  aria-pressed={own}
                  className={cn(
                    `
                      border text-xl
                      aria-pressed:bg-accent
                      aria-pressed:hover:bg-accent
                      aria-pressed:active:bg-accent
                    `,
                    own ? "border-primary" : "border-transparent",
                  )}
                  onClick={() => {
                    onReact(emoji, !own);
                    onClose();
                  }}
                >
                  <span aria-hidden="true">{emoji}</span>
                </Button>
              );
            })}
          </div>
        </DialogBody>
      </DialogContent>
    </Dialog>
  );
}

/** Who reacted to `post`, and with what. */
export function ReactedBy({
  post,
  me,
  members,
  onClose,
}: Reacting & {
  readonly post: Message;
  readonly onClose: () => void;
}) {
  useLocale();
  const restore = useOpener();
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogContent onCloseAutoFocus={restore}>
        <DialogHeader>
          <DialogTitle>{t("people.react.who")}</DialogTitle>
          <DialogDescription className="truncate">
            <PlainText text={quoteText(post.text)} strict />
          </DialogDescription>
        </DialogHeader>
        <DialogBody>
          <dl className="flex flex-col gap-3">
            {(post.reactions ?? []).map(({ emoji, by }) => (
              <div key={emoji} className="flex items-baseline gap-3">
                <dt className="shrink-0 text-lg">
                  <span aria-hidden="true">{emoji}</span>
                  <span className="sr-only">{nameOf(emoji)}</span>
                </dt>
                <dd className="min-w-0 text-base wrap-anywhere">
                  <PlainText text={andList(peopleOf(by, me, members))} strict />
                </dd>
              </div>
            ))}
          </dl>
        </DialogBody>
      </DialogContent>
    </Dialog>
  );
}
