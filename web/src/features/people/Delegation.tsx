import { ChevronDown, ChevronUp, MessagesSquare } from "lucide-react";
import { useMemo, useState } from "react";

import { t, tx } from "../../i18n";
import { Button, SettingsSelect } from "../../ui";
import { FieldBox } from "../chat/MessageField";
import { PlainText } from "../chat/PlainText";
import { botLabels } from "../labels";
import { handle } from "./address";
import { BriefField } from "./BriefField";
import { Audience, label, Speaker, Waiting } from "./Conversation";
import { roomParticipants } from "./roomMentions";
import { isSilent, threads } from "./roomRows";
import type { Contact, Local, Message, RoomBot, RoomProps } from "./types";

type Props = Pick<RoomProps, "busy" | "run"> & {
  readonly botId: number;
  readonly botName: string;
  readonly rooms: readonly Local[];
  readonly contacts: readonly Contact[];
  readonly chat: (user: string, bot: number, via: number) => Promise<string>;
};

function destinations(contacts: readonly Contact[], via: number) {
  return contacts.flatMap(({ id, username, relation, bots, sharing }) => {
    if (relation !== "friend" || !sharing.some(({ bot_id }) => bot_id === via))
      return [];
    const names = botLabels(bots);
    const address = handle(username);
    return bots.map((bot) => ({
      // Bot IDs are unique within a workspace, not across friends.
      value: `${id}:${String(bot.id)}`,
      label: `${label(names.get(bot.id) ?? bot.name)} (${address})`,
      user: id,
      address,
      bot: bot.id,
    }));
  });
}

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
    if (!message || answered.has(message.id) || isSilent(message)) continue;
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

/** Private drafts never enter the direct chat composer, event log or room timeline. */
export function Delegation(props: Props) {
  return <BotQuestions key={props.botId} {...props} />;
}

function BotQuestions({
  botId,
  botName,
  rooms,
  contacts,
  busy,
  run,
  chat,
}: Props) {
  const [open, setOpen] = useState(false);
  const [to, setTo] = useState("");
  const [sent, setSent] = useState("");
  const options = useMemo(
    () => destinations(contacts, botId),
    [contacts, botId],
  );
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
      if (local.room.id === sent) result.unshift({ local, bot });
      else result.push({ local, bot });
    }
    return result;
  }, [rooms, botId, sent]);
  const target = options.find(({ value }) => value === to);
  const eligible = options.length > 0;
  if (!eligible && history.length === 0) return null;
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
        {t(eligible ? "people.delegate" : "people.delegate.history")}
        <Chevron aria-hidden="true" className="size-4" />
      </Button>
      {open ? (
        <div className="flex w-full min-w-0 flex-col gap-3 p-1">
          {eligible ? (
            <SettingsSelect
              aria-label={t("people.delegate.bot")}
              options={[
                { value: "", label: t("people.delegate.choose") },
                ...options,
              ]}
              value={target?.value ?? ""}
              disabled={busy}
              onValueChange={(value) => {
                setTo(value);
                setSent("");
              }}
            />
          ) : null}
          {target ? (
            <FieldBox key={target.value}>
              <BriefField
                busy={busy}
                confirmation={
                  <p className="text-sm font-medium wrap-anywhere">
                    {tx("people.delegate.confirm", {
                      bot: <PlainText text={botName} strict />,
                      target: <bdi>{target.label}</bdi>,
                      address: target.address,
                    })}
                  </p>
                }
                send={async (text) => {
                  setSent("");
                  const room = await chat(target.user, target.bot, botId);
                  await run({
                    op: "send",
                    room,
                    target: target.user,
                    via_bot: true,
                    text,
                  });
                  setSent(room);
                }}
              />
            </FieldBox>
          ) : null}
          {sent ? (
            <p role="status" className="text-sm text-muted-foreground">
              {t("people.delegate.sent")}
            </p>
          ) : null}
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
