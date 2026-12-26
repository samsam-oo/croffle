import { X } from "lucide-react";
import {
  memo,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { Badge, Button, Checkbox, cn, SettingsSelect } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { PlainText } from "../chat/PlainText";
import { reveal } from "../chat/text";
import { MessageField } from "./MessageField";
import { ProfileAvatar } from "./ProfileAvatar";
import {
  roomBotLabel,
  roomParticipants,
  type RoomParticipant,
} from "./roomMentions";
import {
  memberLabel,
  roomBots,
  type Local,
  type Message,
  type RoomProps,
} from "./types";

// Polling replaces the snapshot, not the text of existing posts.
const PostText = memo(PlainText);

/** Also shown beside a private decision, before the owner releases a reply. */
export function Audience({ local }: { readonly local: Local }) {
  const { members } = local.room;
  if (local.room.direct) {
    const requester = members.find(({ id }) => id !== local.me);
    if (!requester) return null;
    const multiple = members.some((member) => member.bots !== undefined);
    return (
      <p className="text-xs wrap-anywhere text-muted-foreground">
        {multiple ? "Reply to " : "Reply visible only to "}
        <bdi>
          <PlainText text={memberLabel(requester, members)} strict />
        </bdi>
        .
        {multiple
          ? " Only the bot asked here may use your reply as context."
          : null}
      </p>
    );
  }
  return (
    <p className="text-xs wrap-anywhere text-muted-foreground">
      <span className="font-medium text-foreground">Visible to everyone: </span>
      {members.map((member, index) => (
        <span key={member.id}>
          {index === 0 ? null : " · "}
          <bdi>
            <PlainText text={memberLabel(member, members)} strict />
          </bdi>
          {member.id === local.me ? " (you)" : null}
          {roomBots(member).map((bot) => (
            <span key={bot.id ?? "single"}>
              {" "}
              + bot{" "}
              <bdi>
                <PlainText
                  text={roomBotLabel(members, member.id, bot.id)}
                  strict
                />
              </bdi>
            </span>
          ))}
        </span>
      ))}
    </p>
  );
}

/** Authorship is room metadata, never inferred from the text or display name. */
export function Speaker({
  local,
  author,
  bot,
  botId,
  badge = false,
}: {
  readonly local: Local;
  readonly author: string;
  readonly bot: boolean;
  readonly botId?: number | undefined;
  readonly badge?: boolean;
}) {
  const { members } = local.room;
  const owner = members.find((member) => member.id === author);
  if (owner === undefined) return null;
  const person = (
    <bdi>
      <PlainText text={memberLabel(owner, members)} strict />
    </bdi>
  );
  return bot ? (
    <>
      {badge ? <Badge variant="secondary">Bot</Badge> : "Bot"}{" "}
      <bdi>
        <PlainText text={roomBotLabel(members, author, botId)} strict />
      </bdi>{" "}
      · {person}
      {author === local.me ? " (yours)" : null}
    </>
  ) : (
    <>
      {person}
      {author === local.me ? " (you)" : null}
    </>
  );
}

type Controls = Pick<RoomProps, "local" | "busy" | "run">;

function Offer({
  local,
  run,
  busy,
  offer,
}: Controls & { readonly offer: Message }) {
  const [sent, setSent] = useState(false);
  function choose(op: "confirm" | "cancel") {
    setSent(true);
    // The room shell reports failures. Leave the same offer available to retry.
    void run({ op, room: local.room.id, offer: offer.id }).catch(() => {
      setSent(false);
    });
  }
  return (
    <div className="flex flex-wrap items-center gap-2">
      <p className="w-full text-sm text-muted-foreground">
        Ask <Speaker local={local} author={offer.author} bot={false} />
        {local.room.direct
          ? "? Only this question will be shared for review, not your chat history."
          : " privately? Everyone will see the reply."}
      </p>
      <Button
        disabled={busy || sent}
        onClick={() => {
          choose("confirm");
        }}
      >
        Yes, ask
      </Button>
      <Button
        variant="outline"
        disabled={busy || sent}
        onClick={() => {
          choose("cancel");
        }}
      >
        No, cancel
      </Button>
    </div>
  );
}

export function Waiting({
  local,
  run,
  busy,
  message,
  question,
}: Controls & {
  readonly message: Message;
  readonly question: Message;
}) {
  if (message.kind === "offer" && question.author === local.me) {
    return <Offer local={local} run={run} busy={busy} offer={message} />;
  }
  if (
    question.target === null ||
    (message.kind !== "message" &&
      message.kind !== "offer" &&
      message.kind !== "confirm")
  )
    return null;
  return (
    <p className="text-xs wrap-anywhere text-muted-foreground">
      Waiting for{" "}
      {message.kind === "offer" ? (
        <>
          <Speaker local={local} author={question.author} bot={false} /> to
          decide
        </>
      ) : (
        <>
          <Speaker
            local={local}
            author={question.target}
            bot={message.kind === "message"}
            botId={question.target_bot}
          />{" "}
          to reply
        </>
      )}
    </p>
  );
}

/** Each chain has one question. Follow immutable reply links, not the latest offer. */
export function threads(messages: readonly Message[]) {
  const questions = new Map<string, Message>();
  const answered = new Set<string>();
  for (const message of messages) {
    if (message.reply_to !== null) {
      answered.add(message.reply_to);
      const question = questions.get(message.reply_to);
      if (question !== undefined) questions.set(message.id, question);
    } else if (message.target !== null) {
      questions.set(message.id, message);
    }
  }
  return { questions, answered };
}

/** A question, follow-up or decision always stands on its own. */
function sameRun(message: Message, other: Message | undefined) {
  return (
    message.kind === "message" &&
    message.target === null &&
    message.reply_to === null &&
    other?.kind === "message" &&
    other.target === null &&
    other.reply_to === null &&
    other.author === message.author &&
    other.via_bot === message.via_bot &&
    other.author_bot === message.author_bot
  );
}

function Timeline({
  local,
  run,
  busy,
  target,
}: Controls & { readonly target: string | null }) {
  const { messages, members, status, direct } = local.room;
  const multiple = direct && roomParticipants(members).length > 1;
  const oneToOne = direct && !multiple;
  const log = useRef<HTMLDivElement>(null);
  const following = useRef(true);
  const post = useRef<HTMLElement>(null);
  const reached = useRef<string | null>(null);
  useLayoutEffect(() => {
    const list = log.current;
    if (list === null) return;
    // The room snapshot may still be catching up with Inbox. Once the post
    // arrives, leave scrolling to the reader, even when another poll lands.
    if (target !== reached.current && post.current !== null) {
      reached.current = target;
      following.current = false;
      post.current.focus({ preventScroll: true });
      if (typeof post.current.scrollIntoView === "function")
        post.current.scrollIntoView({ block: "center" });
    } else if (following.current) list.scrollTop = list.scrollHeight;
  }, [messages.length, target]);

  const { questions, answered } = threads(messages);
  return (
    <div
      ref={log}
      role="log"
      aria-label={direct ? "Direct messages" : "Room messages"}
      tabIndex={0}
      className="
        flex min-h-0 flex-1 flex-col overflow-y-auto overscroll-contain px-3
        focus-visible:inset-ring-2 focus-visible:inset-ring-ring
        focus-visible:outline-none
        sm:px-6
      "
      onScroll={({ currentTarget }) => {
        following.current =
          currentTarget.scrollHeight -
            currentTarget.scrollTop -
            currentTarget.clientHeight <
          24;
      }}
    >
      <div
        className="
          mx-auto flex w-full thread-width flex-1 flex-col gap-1 py-3
          sm:py-6
        "
      >
        {messages.length === 0 && status === "active" ? (
          <p className="m-auto text-center text-sm text-muted-foreground">
            {multiple
              ? "These bots use their owner’s AI providers. The owner only sees questions you agree to share."
              : direct
                ? "This bot uses its owner’s AI provider. The owner only sees questions you agree to share."
                : "Send the first message to everyone."}
          </p>
        ) : null}
        {messages.map((message, index) => {
          // A batch is appended atomically. Group only its consecutive original
          // questions; their IDs still anchor separate replies and Inbox links.
          if (
            message.batch !== undefined &&
            messages[index - 1]?.batch === message.batch
          )
            return null;
          const group = [message];
          if (message.batch !== undefined) {
            for (let i = index + 1; i < messages.length; i++) {
              const next = messages[i];
              if (next?.batch !== message.batch) break;
              group.push(next);
            }
          }
          const linked =
            target !== null && group.some((item) => item.id === target);
          const mine = message.author === local.me && !message.via_bot;
          const start = !sameRun(message, messages[index - 1]);
          const end = !sameRun(message, messages[index + 1]);
          const question = questions.get(message.id);
          const directReply =
            direct && message.via_bot && message.kind === "reply";
          const showSender = oneToOne
            ? !mine && !directReply
            : !mine || message.target !== null;
          const owner = mine
            ? undefined
            : members.find(({ id }) => id === message.author);
          const name = owner === undefined ? "" : memberLabel(owner, members);
          const botName = message.via_bot
            ? roomBotLabel(members, message.author, message.author_bot)
            : "";
          const sender = mine
            ? "You"
            : message.via_bot
              ? `Bot ${label(botName)} · ${label(name)}`
              : label(name);
          return (
            <article
              key={message.id}
              ref={linked ? post : undefined}
              tabIndex={linked ? -1 : undefined}
              aria-label={sender}
              className={cn(
                `
                  flex gap-2 wrap-anywhere
                  focus:rounded-lg focus:outline-2 focus:outline-ring
                  sm:gap-3
                `,
                start && index > 0 && "mt-3",
                mine
                  ? `
                    pl-8
                    sm:pl-24
                  `
                  : `
                    pr-8
                    sm:pr-24
                  `,
              )}
            >
              {mine ? null : (
                <div className="w-8 shrink-0 pt-1">
                  {!start ? null : message.via_bot ? (
                    <BotAvatar name={botName} />
                  ) : (
                    <ProfileAvatar name={name} avatar="" />
                  )}
                </div>
              )}
              <div
                className={cn(
                  "flex min-w-0 flex-1 flex-col gap-1",
                  mine ? "items-end" : "items-start",
                )}
              >
                {start && showSender ? (
                  <p className="px-1 text-xs font-medium text-muted-foreground">
                    {mine ? null : message.via_bot ? (
                      <Speaker
                        local={local}
                        author={message.author}
                        bot
                        botId={message.author_bot}
                        badge
                      />
                    ) : (
                      <bdi>
                        <PostText text={name} strict />
                      </bdi>
                    )}
                    {oneToOne || message.target === null ? null : (
                      <>
                        {mine ? "To " : " → "}
                        {group.map((item, position) =>
                          item.target === null ? null : (
                            <span key={item.id}>
                              {position === 0 ? null : ", "}
                              <Speaker
                                local={local}
                                author={item.target}
                                bot
                                botId={item.target_bot}
                              />
                            </span>
                          ),
                        )}
                      </>
                    )}
                  </p>
                ) : null}
                {question !== undefined &&
                message.reply_to !== null &&
                !(directReply && question === messages[index - 1]) ? (
                  <blockquote
                    className="
                      max-w-full rounded-lg bg-surface-raised px-2 py-1 text-sm
                      whitespace-pre-wrap text-muted-foreground
                    "
                  >
                    <Speaker
                      local={local}
                      author={question.author}
                      bot={question.via_bot}
                      botId={question.author_bot}
                    />{" "}
                    asked: <PostText text={question.text} />
                  </blockquote>
                ) : null}
                <p
                  className={cn(
                    `
                      max-w-full rounded-2xl px-4 py-2 text-lg leading-normal
                      whitespace-pre-wrap
                      sm:text-base
                    `,
                    mine
                      ? "bg-bubble-self text-bubble-self-foreground"
                      : "bg-bubble-other",
                    !start && (mine ? "rounded-tr-md" : "rounded-tl-md"),
                    !end && (mine ? "rounded-br-md" : "rounded-bl-md"),
                  )}
                >
                  <PostText text={message.text} />
                </p>
                {status === "active" && question !== undefined
                  ? group.map((item) =>
                      answered.has(item.id) ? null : (
                        <Waiting
                          key={item.id}
                          local={local}
                          run={run}
                          busy={busy}
                          message={item}
                          question={item.reply_to === null ? item : question}
                        />
                      ),
                    )
                  : null}
              </div>
            </article>
          );
        })}
      </div>
    </div>
  );
}

/** Accessible names and options are strings, not React nodes. */
export function label(name: string) {
  return reveal(name, true)
    .map((part) => (part.hidden ? part.code : part.text))
    .join("");
}

function botTitle(bot: RoomParticipant) {
  return `${label(bot.label)} (${label(bot.ownerLabel)})`;
}

function askLabel(bot: RoomParticipant | undefined) {
  return bot ? `Ask ${botTitle(bot)}` : "Ask a bot";
}

function throughLabel(bot: RoomParticipant | undefined) {
  return bot ? `Ask through ${label(bot.label)}` : "Ask through my bot";
}

function Composer({ local, run, busy }: Controls) {
  const { members, id, direct } = local.room;
  const participants = roomParticipants(members);
  const soleBot =
    direct && participants.length === 1 ? participants[0] : undefined;
  const bots = local.local
    ? participants
    : participants.filter((bot) => bot.owner !== local.me);
  const [target, setTarget] = useState("");
  const [delegate, setDelegate] = useState("");
  const hint = useId();
  const selector = useRef<HTMLButtonElement>(null);
  const recipient = bots.find((bot) => bot.key === target);
  const senders =
    recipient?.bot.allow_bots && recipient.owner !== local.me
      ? participants.filter((bot) => bot.owner === local.me)
      : [];
  const onlySender = senders.length === 1 ? senders[0] : undefined;
  const sender = senders.find((bot) => bot.key === delegate);
  // An old selection must not spring back if access is later restored.
  if (delegate !== "" && !sender) setDelegate("");
  if (target !== "" && !recipient) setTarget("");

  function address(next: string) {
    setTarget(next);
    setDelegate("");
  }

  return (
    <div className="relative flex max-h-2/3 shrink-0 flex-col">
      <div
        className="
          overflow-y-auto overscroll-contain px-3 pt-2 safe-bottom
          sm:px-6
        "
      >
        <div
          className="
            mx-auto flex w-full thread-width flex-wrap items-center gap-x-2
            rounded-2xl bg-input py-2 pr-2 pl-3
            focus-within:outline-2 focus-within:outline-offset-2
            focus-within:outline-field-ring
            has-aria-invalid:inset-ring-2
            has-aria-invalid:inset-ring-destructive
            pointer-coarse:py-1 pointer-coarse:pr-1
          "
        >
          {direct || bots.length === 0 ? null : (
            <div
              className={cn(
                "flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1",
                recipient ? "mb-1 basis-full" : "max-sm:basis-full",
              )}
            >
              <div
                className="
                  flex max-w-full items-center rounded-full border border-border
                  px-1
                "
              >
                <SettingsSelect
                  ref={selector}
                  aria-label={askLabel(recipient)}
                  disabled={busy}
                  value={target}
                  options={[
                    {
                      value: "",
                      label: recipient
                        ? "Everyone (no bot reply)"
                        : "Ask a bot",
                      disabled: !recipient,
                    },
                    ...bots.map((bot) => ({
                      value: bot.key,
                      label: askLabel(bot),
                    })),
                  ]}
                  onValueChange={address}
                />
                {recipient ? (
                  <Button
                    size="icon"
                    variant="ghost"
                    aria-label="Message everyone"
                    disabled={busy}
                    onClick={() => {
                      address("");
                      selector.current?.focus();
                    }}
                  >
                    <X aria-hidden="true" className="size-4" />
                  </Button>
                ) : null}
              </div>
              {onlySender ? (
                <Checkbox
                  checked={sender !== undefined}
                  disabled={busy}
                  label={`Ask through my bot, ${label(onlySender.label)}`}
                  onCheckedChange={(checked) => {
                    setDelegate(checked ? onlySender.key : "");
                  }}
                />
              ) : senders.length > 1 ? (
                <SettingsSelect
                  aria-label={throughLabel(sender)}
                  disabled={busy}
                  value={delegate}
                  options={[
                    {
                      value: "",
                      label: sender ? "Ask as myself" : "Ask through my bot",
                      disabled: !sender,
                    },
                    ...senders.map((bot) => ({
                      value: bot.key,
                      label: throughLabel(bot),
                    })),
                  ]}
                  onValueChange={setDelegate}
                />
              ) : null}
              {recipient ? (
                <p
                  id={hint}
                  className="w-full px-1 text-xs text-muted-foreground"
                >
                  {sender
                    ? "Give your bot a private brief. Everyone sees the question it writes."
                    : "Everyone sees your question and the bot’s reply."}
                </p>
              ) : null}
            </div>
          )}
          <MessageField
            key={
              sender
                ? `brief:${String(local.bot_id)}:${sender.key}:${target}`
                : "public"
            }
            chatComposer
            busy={busy}
            mentions={
              local.local && !soleBot && !sender && bots.length > 0
                ? {
                    bots,
                    title: botTitle,
                    selected: target,
                    direct: direct === true,
                  }
                : undefined
            }
            label={
              soleBot
                ? `Message ${label(soleBot.label)}`
                : direct
                  ? `Message all ${String(bots.length)} bots`
                  : sender
                    ? "Private brief"
                    : recipient
                      ? "Question for the bot"
                      : "Message everyone"
            }
            describedBy={recipient ? hint : undefined}
            confirmation={
              sender && recipient ? (
                <>
                  <p className="text-sm font-medium wrap-anywhere">
                    <Speaker
                      local={local}
                      author={local.me}
                      bot
                      botId={sender.bot.id}
                    />{" "}
                    will ask{" "}
                    <Speaker
                      local={local}
                      author={recipient.owner}
                      bot
                      botId={recipient.bot.id}
                    />
                    .
                  </p>
                  <Audience local={local} />
                </>
              ) : undefined
            }
            send={async (text, targets) => {
              if (targets.length > 1) {
                await run({
                  op: "send",
                  room: id,
                  text,
                  target: null,
                  via_bot: false,
                  targets: targets.map(({ owner, bot }) =>
                    bot.id === undefined
                      ? { user: owner }
                      : { user: owner, bot_id: bot.id },
                  ),
                });
              } else {
                const to = soleBot ?? targets[0] ?? recipient;
                await run({
                  op: "send",
                  room: id,
                  text,
                  target: to?.owner ?? null,
                  via_bot: sender !== undefined,
                  ...(to?.bot.id === undefined
                    ? {}
                    : { target_bot: to.bot.id }),
                  ...(sender?.bot.id === undefined
                    ? {}
                    : { author_bot: sender.bot.id }),
                });
              }
              if (recipient) address("");
            }}
          />
        </div>
      </div>
    </div>
  );
}

export function Conversation({
  local,
  busy,
  run,
  children,
  panelLabel,
  message = null,
}: RoomProps & {
  readonly children?: ReactNode;
  readonly panelLabel?: string | undefined;
  readonly message?: string | null;
}) {
  const { id, status } = local.room;
  // A direct bot owner gets only the confirmed request in Inbox, never a chat.
  if (status === "open" || (local.room.direct && local.bot_id !== null))
    return null;
  return (
    <div
      key={`${id}:${local.me}`}
      className="flex min-h-0 min-w-0 flex-1 flex-col"
    >
      <div
        role="region"
        aria-label={panelLabel}
        hidden={panelLabel === undefined}
        tabIndex={panelLabel === undefined ? undefined : 0}
        className="
          max-h-1/2 overflow-y-auto overscroll-contain px-3
          focus-visible:inset-ring-2 focus-visible:inset-ring-ring
          focus-visible:outline-none
          sm:px-6
        "
      >
        <div className="mx-auto thread-width">{children}</div>
      </div>
      <Timeline local={local} busy={busy} run={run} target={message} />
      {status === "active" ? (
        <Composer local={local} busy={busy} run={run} />
      ) : (
        <p
          role="status"
          className="py-3 text-center text-sm text-muted-foreground"
        >
          {local.room.direct
            ? "Conversation closed."
            : "Room closed. No one can send new messages."}
        </p>
      )}
    </div>
  );
}
