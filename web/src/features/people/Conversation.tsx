import { memo, useLayoutEffect, useRef, useState, type ReactNode } from "react";

import { Button, Checkbox, cn, SettingsSelect } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { PlainText } from "../chat/PlainText";
import { reveal } from "../chat/text";
import { MessageField } from "./MessageField";
import { memberLabel, type Local, type Message, type RoomProps } from "./types";

// Polling replaces the snapshot, not the text of existing posts.
const PostText = memo(PlainText);

/** Also shown beside a private decision, before the owner releases a reply. */
export function Audience({ local }: { readonly local: Local }) {
  const { members } = local.room;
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
          {member.bot === null ? null : (
            <>
              {" "}
              + bot{" "}
              <bdi>
                <PlainText text={member.bot} strict />
              </bdi>
            </>
          )}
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
}: {
  readonly local: Local;
  readonly author: string;
  readonly bot: boolean;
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
      Bot{" "}
      <bdi>
        <PlainText text={owner.bot ?? ""} strict />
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
        Ask <Speaker local={local} author={offer.author} bot={false} />{" "}
        privately? Everyone will see the reply.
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

function Timeline({
  local,
  run,
  busy,
  target,
}: Controls & { readonly target: string | null }) {
  const { messages, status } = local.room;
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
      aria-label="Room messages"
      tabIndex={0}
      className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto px-1 py-3"
      onScroll={({ currentTarget }) => {
        following.current =
          currentTarget.scrollHeight -
            currentTarget.scrollTop -
            currentTarget.clientHeight <
          24;
      }}
    >
      {messages.length === 0 && status === "active" ? (
        <p className="m-auto text-center text-sm text-muted-foreground">
          {local.room.members.some(
            (member) => member.id !== local.me && member.bot !== null,
          )
            ? "Message everyone or ask a bot. Everyone sees the conversation."
            : "Send the first message to everyone."}
        </p>
      ) : null}
      {messages.map((message) => {
        const mine = message.author === local.me && !message.via_bot;
        const question = questions.get(message.id);
        const bot = message.via_bot
          ? local.room.members.find(({ id }) => id === message.author)?.bot
          : null;
        return (
          <article
            key={message.id}
            ref={target === message.id ? post : undefined}
            tabIndex={target === message.id ? -1 : undefined}
            className={cn(
              `
                flex max-w-11/12 flex-col gap-1 wrap-anywhere
                focus:rounded-lg focus:outline-2 focus:outline-ring
              `,
              mine ? "items-end self-end" : "items-start self-start",
            )}
          >
            <div
              className="
                flex items-center gap-2 text-xs font-medium
                text-muted-foreground
              "
            >
              {bot ? <BotAvatar name={bot} size="sm" /> : null}
              <p>
                {message.via_bot ? null : "Person · "}
                <Speaker
                  local={local}
                  author={message.author}
                  bot={message.via_bot}
                />
                {message.target === null ? null : (
                  <>
                    {" "}
                    → <Speaker local={local} author={message.target} bot />
                  </>
                )}
              </p>
            </div>
            {question !== undefined && message.reply_to !== null ? (
              <blockquote
                className="
                  rounded-lg bg-surface-raised px-2 py-1 text-sm
                  whitespace-pre-wrap text-muted-foreground
                "
              >
                <Speaker
                  local={local}
                  author={question.author}
                  bot={question.via_bot}
                />{" "}
                asked: <PostText text={question.text} />
              </blockquote>
            ) : null}
            <p
              className={cn(
                `
                  rounded-2xl px-4 py-2 text-lg whitespace-pre-wrap
                  sm:text-base
                `,
                mine
                  ? "bg-bubble-self text-bubble-self-foreground"
                  : "bg-bubble-other",
              )}
            >
              <PostText text={message.text} />
            </p>
            {status === "active" &&
            question !== undefined &&
            !answered.has(message.id) ? (
              <Waiting
                local={local}
                run={run}
                busy={busy}
                message={message}
                question={question}
              />
            ) : null}
          </article>
        );
      })}
    </div>
  );
}

/** Labels in the select and checkbox are strings, not React nodes. */
export function label(name: string) {
  return reveal(name, true)
    .map((part) => (part.hidden ? part.code : part.text))
    .join("");
}

function Composer({ local, run, busy }: Controls) {
  const { members, id } = local.room;
  const own = members.find((member) => member.id === local.me)?.bot;
  const bots = members.filter(
    (member) => member.id !== local.me && member.bot !== null,
  );
  // A same-engine chat opened with a friend's bot is already addressed to it.
  // In a multi-bot group no single recipient is implied.
  const initial = local.local && bots.length === 1 ? bots[0] : undefined;
  const [target, setTarget] = useState(initial?.id ?? "");
  const [delegate, setDelegate] = useState(Boolean(own && initial?.allow_bots));
  const recipient = bots.find((member) => member.id === target);
  const viaBot = delegate && Boolean(own && recipient?.allow_bots);
  const field = viaBot
    ? "Private brief"
    : target === ""
      ? "Message everyone"
      : "Question for the bot";

  return (
    <div className="flex max-h-2/3 shrink-0 flex-col gap-2 overflow-y-auto p-1">
      {bots.length === 0 ? null : (
        <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1">
          <SettingsSelect
            aria-label="Who should reply?"
            disabled={busy}
            value={target}
            options={[
              { value: "", label: "Everyone (no bot reply)" },
              ...bots.map((bot) => ({
                value: bot.id,
                label: `Ask ${label(bot.bot ?? "")} (${label(memberLabel(bot, members))})`,
              })),
            ]}
            onValueChange={(next) => {
              setTarget(next);
              setDelegate(false);
            }}
          />
          {own && recipient?.allow_bots ? (
            <Checkbox
              checked={viaBot}
              disabled={busy}
              label={`Ask through my bot, ${label(own)}`}
              onCheckedChange={setDelegate}
            />
          ) : null}
        </div>
      )}
      {recipient === undefined ? null : (
        <p className="text-xs text-muted-foreground">
          {viaBot
            ? "Give your bot a private brief. Everyone sees the question it writes."
            : "Only this bot answers. Everyone sees the question and reply."}
        </p>
      )}
      <MessageField
        key={viaBot ? `brief:${target}` : "public"}
        chatComposer
        busy={busy}
        label={field}
        confirmation={
          viaBot ? (
            <>
              <p className="text-sm font-medium wrap-anywhere">
                <Speaker local={local} author={local.me} bot /> will ask{" "}
                <Speaker local={local} author={target} bot />.
              </p>
              <Audience local={local} />
            </>
          ) : undefined
        }
        send={(text) =>
          run({
            op: "send",
            room: id,
            text,
            target: target || null,
            via_bot: viaBot,
          })
        }
      />
    </div>
  );
}

export function Conversation({
  local,
  busy,
  run,
  children,
  message = null,
}: RoomProps & {
  readonly children?: ReactNode;
  readonly message?: string | null;
}) {
  const { id, status } = local.room;
  if (status === "open") return null;
  return (
    <div
      key={id}
      className="
        flex min-h-0 min-w-0 flex-1 flex-col px-3 pb-2
        sm:px-4
      "
    >
      <div className="max-h-1/2 overflow-y-auto p-1">
        <Audience local={local} />
        {children}
      </div>
      <Timeline local={local} busy={busy} run={run} target={message} />
      {status === "active" ? (
        <Composer local={local} busy={busy} run={run} />
      ) : (
        <p
          role="status"
          className="py-3 text-center text-sm text-muted-foreground"
        >
          Room closed. No one can send new messages.
        </p>
      )}
    </div>
  );
}
