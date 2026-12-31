import { ChevronDown, ChevronUp, MessagesSquare } from "lucide-react";
import { useMemo, useState } from "react";

import { t, tx } from "../../i18n";
import { Button } from "../../ui";
import { PlainText } from "../chat/PlainText";
import { Audience, Speaker, Waiting } from "./Conversation";
import { roomParticipants } from "./roomMentions";
import { threads } from "./roomRows";
import type { Local, Message, RoomBot, RoomProps } from "./types";

function askedBy(
  local: Local,
  question: Message,
  bot: RoomBot,
): question is Message & { target: string } {
  return (
    question.author === local.me &&
    question.via_bot &&
    question.author_bot === bot.id &&
    question.target !== null
  );
}

/** A reply belongs to its original question, even with several devices asking at once. */
function Responses({
  local,
  busy,
  run,
  bot,
}: Omit<RoomProps, "pending"> & { readonly bot: RoomBot }) {
  const { room } = local;
  const { questions, answered } = threads(room.messages);
  const cards = [];
  for (let i = room.messages.length - 1; i >= 0; i--) {
    const message = room.messages[i];
    if (!message || answered.has(message.id)) continue;
    const question = questions.get(message.id);
    if (!question || !askedBy(local, question, bot)) continue;
    cards.push(
      <article
        key={question.id}
        className="flex min-w-0 flex-col gap-2 rounded-xl bg-surface p-3"
      >
        <p className="text-sm font-medium wrap-anywhere">
          {tx("people.delegate.asked", {
            from: (
              <Speaker
                local={local}
                author={local.me}
                bot
                botId={question.author_bot}
              />
            ),
            to: (
              <Speaker
                local={local}
                author={question.target}
                bot
                botId={question.target_bot}
              />
            ),
          })}
        </p>
        <blockquote className="wrap-anywhere whitespace-pre-wrap">
          <PlainText text={question.text} strict />
        </blockquote>
        {message.reply_to !== null ? (
          <div className="rounded-lg bg-surface-raised p-2 wrap-anywhere">
            <p className="text-xs font-medium text-muted-foreground">
              <Speaker
                local={local}
                author={message.author}
                bot={message.via_bot}
                botId={message.author_bot}
              />
            </p>
            <p className="whitespace-pre-wrap">
              <PlainText text={message.text} strict />
            </p>
          </div>
        ) : null}
        {room.status === "active" ? (
          <Waiting
            local={local}
            message={message}
            question={question}
            busy={busy}
            run={run}
          />
        ) : null}
      </article>,
    );
  }
  return (
    <section className="flex min-w-0 flex-col gap-2">
      <p className="text-sm font-medium wrap-anywhere">
        <PlainText text={room.title} strict />
        {room.status === "closed" ? ` · ${t("people.delegate.closed")}` : null}
      </p>
      <Audience local={local} />
      {cards}
    </section>
  );
}

/**
 * What this bot asked friends' bots, with the decisions that wait for its
 * owner. Nothing until it asked: having a friend adds nothing to its chats.
 */
export function Delegation({
  botId,
  rooms,
  busy,
  run,
}: Pick<RoomProps, "busy" | "run"> & {
  readonly botId: number;
  readonly rooms: readonly Local[];
}) {
  const [open, setOpen] = useState(false);
  const history = useMemo(() => {
    const result = [];
    for (const local of rooms) {
      if (!local.local) continue;
      const bot = roomParticipants(local.room.members).find(
        (item) =>
          item.owner === local.me && (item.bot.id ?? local.bot_id) === botId,
      )?.bot;
      if (!bot || !local.room.messages.some((m) => askedBy(local, m, bot)))
        continue;
      result.push({ local, bot });
    }
    return result;
  }, [rooms, botId]);
  if (history.length === 0) return null;
  const Chevron = open ? ChevronUp : ChevronDown;
  return (
    <div className="flex min-w-0 flex-col items-start gap-2">
      <Button
        size="sm"
        variant="ghost"
        aria-expanded={open}
        onClick={() => {
          setOpen(!open);
        }}
      >
        <MessagesSquare aria-hidden="true" className="size-4" />
        {t("people.delegate.history")}
        <Chevron aria-hidden="true" className="size-4" />
      </Button>
      {open ? (
        <div className="flex w-full min-w-0 flex-col gap-3 p-1">
          {history.map(({ local, bot }) => (
            <Responses
              key={local.room.id}
              bot={bot}
              local={local}
              run={run}
              busy={busy}
            />
          ))}
        </div>
      ) : null}
    </div>
  );
}
