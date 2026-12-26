import { memo, useLayoutEffect, useRef, useState } from "react";

import {
  Button,
  Checkbox,
  cn,
  composes,
  SettingsSelect,
  Textarea,
} from "../../ui";
import { PlainText } from "../chat/PlainText";
import { reveal } from "../chat/text";
import {
  bytes,
  memberLabel,
  type Local,
  type Message,
  type RoomProps,
} from "./types";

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

function Waiting({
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
function Timeline({ local, run, busy }: Controls) {
  const { messages, status } = local.room;
  const log = useRef<HTMLDivElement>(null);
  const following = useRef(true);
  useLayoutEffect(() => {
    const list = log.current;
    if (list !== null && following.current) list.scrollTop = list.scrollHeight;
  }, [messages.length]);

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
          Send the first message to everyone.
        </p>
      ) : null}
      {messages.map((message) => {
        const mine = message.author === local.me && !message.via_bot;
        const question = questions.get(message.id);
        return (
          <article
            key={message.id}
            className={cn(
              "flex max-w-11/12 flex-col gap-1 wrap-anywhere",
              mine ? "items-end self-end" : "items-start self-start",
            )}
          >
            <p className="text-xs font-medium text-muted-foreground">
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
function label(name: string) {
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
  const [target, setTarget] = useState("");
  const [viaBot, setViaBot] = useState(false);
  // A private brief must never become a human post when switching senders.
  const [message, setMessage] = useState("");
  const [brief, setBrief] = useState("");
  const [sending, setSending] = useState(false);
  const compositionEnd = useRef(Number.NEGATIVE_INFINITY);
  const text = viaBot ? brief : message;
  const long = bytes(text) > 4096;
  const locked = busy || sending;
  const disabled = locked || long || text.trim() === "";
  const recipient = bots.find((member) => member.id === target);
  const field = viaBot
    ? "Private brief"
    : target === ""
      ? "Message everyone"
      : "Question for the bot";

  async function send() {
    if (disabled) return;
    setSending(true);
    try {
      await run({
        op: "send",
        room: id,
        text,
        target: target || null,
        via_bot: viaBot,
      });
      if (viaBot) setBrief("");
      else setMessage("");
    } catch {
      // The room shell shows the failure. Keep the text in its original field.
    } finally {
      setSending(false);
    }
  }

  return (
    <div className="flex max-h-2/3 shrink-0 flex-col gap-2 overflow-y-auto p-1">
      {bots.length === 0 ? null : (
        <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1">
          <SettingsSelect
            aria-label="Who should reply?"
            disabled={locked}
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
              setViaBot(false);
              setBrief("");
            }}
          />
          {own && recipient?.allow_bots ? (
            <Checkbox
              checked={viaBot}
              disabled={locked}
              label={`Ask through my bot, ${label(own)}`}
              onCheckedChange={setViaBot}
            />
          ) : null}
        </div>
      )}
      {recipient === undefined ? null : (
        <p className="text-xs text-muted-foreground">
          {viaBot
            ? "Your bot turns this brief into a question and posts it without review. It may reveal private details."
            : "Only the selected bot answers."}{" "}
          Everyone sees the question.
        </p>
      )}
      <div className="flex items-end gap-2">
        <Textarea
          key={field}
          autoComplete="off"
          // A truncated paste must still exceed the byte limit, not send a prefix.
          maxLength={4097}
          aria-label={field}
          placeholder={field}
          aria-invalid={long}
          value={text}
          readOnly={locked}
          enterKeyHint="send"
          onChange={(event) => {
            (viaBot ? setBrief : setMessage)(event.currentTarget.value);
          }}
          onCompositionEnd={(event) => {
            compositionEnd.current = event.timeStamp;
          }}
          onKeyDown={(event) => {
            if (
              event.key === "Enter" &&
              !event.shiftKey &&
              !composes(event.nativeEvent)
            ) {
              event.preventDefault();
              // Safari can finish composition just before its confirming Enter.
              if (
                !event.repeat &&
                event.timeStamp - compositionEnd.current > 100
              )
                void send();
            }
          }}
        />
        <Button
          disabled={disabled}
          onMouseDown={(event) => {
            event.preventDefault();
          }}
          onClick={() => {
            void send();
          }}
        >
          {sending ? "Sending…" : viaBot ? "Ask via bot" : "Send"}
        </Button>
      </div>
      {long ? (
        <p role="alert" className="text-sm text-destructive">
          Shorten this to 4,096 bytes or less.
        </p>
      ) : null}
    </div>
  );
}

export function Conversation({ local, busy, run }: RoomProps) {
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
      <div className="max-h-1/4 overflow-y-auto p-1">
        <Audience local={local} />
      </div>
      <Timeline local={local} busy={busy} run={run} />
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
