import { useState } from "react";

import { listFormat, t, useLocale } from "../../i18n";
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "../../ui";
import { PlainText } from "../chat/PlainText";
import { quoteText } from "../chat/quoteText";
import { reactionLabel } from "../chat/reactionState";
import { rosterBot } from "./roomLog";
import { roomBotLabel } from "./roomMentions";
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

/** What those who reacted are called, people and bots, the user as "You". */
export function reactedNames(
  by: readonly string[],
  me: string,
  members: readonly Member[],
): string[] {
  return by.flatMap((actor) => {
    if (actor === me) return [t("people.you")];
    const [user = "", bot] = actor.split(":");
    if (bot !== undefined) {
      const known = rosterBot(members, user, Number(bot), null);
      return [roomBotLabel(members, user, known)];
    }
    const member = members.find(({ id }) => id === user);
    return member === undefined ? [] : [memberLabel(member, members)];
  });
}

/** Who reacted to `post`, and with what. */
export function ReactedBy({
  post,
  me,
  members,
  onClose,
}: {
  readonly post: Message;
  readonly me: string;
  readonly members: readonly Member[];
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
                  <span aria-hidden="true" className="emoji-glyph">
                    {emoji}
                  </span>
                  <span className="sr-only">{reactionLabel(emoji)}</span>
                </dt>
                <dd className="min-w-0 text-base wrap-anywhere">
                  <PlainText
                    text={andList(reactedNames(by, me, members))}
                    strict
                  />
                </dd>
              </div>
            ))}
          </dl>
        </DialogBody>
      </DialogContent>
    </Dialog>
  );
}
