import {
  Activity,
  memo,
  useCallback,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import { flushSync } from "react-dom";

import { Badge, Button, cn } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { bubble } from "../chat/bubble";
import { LogEdges } from "../chat/ChatHeader";
import { EndFollower, endOf, nearEnd, pendingScroll } from "../chat/followEnd";
import { Lane } from "../chat/Lane";
import { PlainText } from "../chat/PlainText";
import { reveal } from "../chat/text";
import { useRouteParam } from "../shell/navigation";
import { useWide } from "../shell/useWide";
import { MessageField, type MentionHandle } from "./MessageField";
import { ProfileAvatar } from "./ProfileAvatar";
import {
  chatParticipants,
  roomBotLabel,
  roomBotPhotoId,
  type RoomParticipant,
} from "./roomMentions";
import type { SharedThread } from "./threads";
import {
  activeMembers,
  memberLabel,
  roomBots,
  type Action,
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
      </p>
    );
  }
  return (
    <p className="text-xs wrap-anywhere text-muted-foreground">
      <span className="font-medium text-foreground">Visible to everyone: </span>
      {activeMembers(members).map((member, index) => (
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
          ? "? This shares your name and this question."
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
  if (
    local.room.members.some(
      (member) =>
        member.left_after !== undefined &&
        (member.id === question.author || member.id === question.target),
    )
  )
    return null;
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

type MessagesProps = Controls & {
  readonly target: string | null;
  readonly peers: SharedThread["authors"];
};

const SEND_IN = "max-lg:animate-send-in";

type SendAction = Extract<Action, { op: "send" }>;

/** A post of mine shown before the room has it. */
interface Sent {
  /** Names it in the list, also once it has an ID. */
  readonly key: string;
  readonly action: SendAction;
  /** How many posts the room had: its own comes after them. */
  readonly after: number;
}

/** Whether `message` is a post I wrote as `text`, not a reply or my bot's. */
function isMine(message: Message, me: string, text: string) {
  return (
    message.author === me &&
    !message.via_bot &&
    message.kind === "message" &&
    message.reply_to === null &&
    message.text === text
  );
}

/** What the room will hold for `sent`: a post, or a question to each target. */
function provisional({ key, action }: Sent, me: string): Message[] {
  const post = {
    id: key,
    author: me,
    kind: "message" as const,
    target: action.target,
    ...(action.target_bot === undefined
      ? {}
      : { target_bot: action.target_bot }),
    reply_to: null,
    text: action.text,
    via_bot: false,
  };
  return (
    action.targets?.map(({ user, bot_id: bot }, index) => ({
      ...post,
      id: index === 0 ? key : `${key}:${String(index)}`,
      batch: key,
      target: user,
      ...(bot === undefined ? {} : { target_bot: bot }),
    })) ?? [post]
  );
}

/**
 * The room's posts with those `sent` it does not have yet at the end. The
 * first post of mine with the same text after it was sent takes its place,
 * and its key, so it shows once and stays the same element.
 */
function withSent(
  messages: readonly Message[],
  sent: readonly Sent[],
  me: string,
) {
  const keys = new Map<string, string>();
  const shown = [...messages];
  for (const entry of sent) {
    const post = messages.find(
      (message, index) =>
        index >= entry.after &&
        !keys.has(message.id) &&
        isMine(message, me, entry.action.text),
    );
    if (post === undefined) {
      shown.push(...provisional(entry, me));
      continue;
    }
    keys.set(post.id, entry.key);
    // The rest of a question to several is part of the same post.
    if (post.batch !== undefined)
      for (const { id, batch } of messages)
        if (batch === post.batch && id !== post.id) keys.set(id, id);
  }
  return { messages: shown, keys };
}

// Clip the moving stack, not the scrollport: its translation must never add
// to scrollHeight. An empty room still fills the available height.
function Thread({ children }: { readonly children: ReactNode }) {
  return (
    <div
      data-slot="room-thread"
      className="
        mx-auto flex min-h-full w-full thread-width flex-none flex-col
        overflow-y-clip
      "
    >
      <div
        className="
          flex flex-1 flex-col gap-1 py-3
          sm:max-lg:py-6
          lg:log-clear-start lg:pb-8
        "
      >
        {children}
      </div>
    </div>
  );
}

function Timeline({
  local,
  run,
  busy,
  target,
  peers,
  sent: outbox,
  outgoingRef,
  mentionRef,
}: MessagesProps & {
  readonly sent: readonly Sent[];
  readonly outgoingRef: RefObject<string | null>;
  readonly mentionRef: RefObject<MentionHandle | null> | null;
}) {
  const { members, status, direct } = local.room;
  const { messages, keys } = withSent(local.room.messages, outbox, local.me);
  const participants = chatParticipants(local);
  const multiple = direct && participants.length > 1;
  const oneToOne = direct && !multiple;
  const log = useRef<HTMLDivElement>(null);
  const following = useRef(true);
  const [follower] = useState(() => new EndFollower());
  // The position, and where the end was, as last looked at.
  const lastTop = useRef(0);
  const lastEnd = useRef(0);
  const opened = useRef(false);
  const post = useRef<HTMLElement>(null);
  const reached = useRef<string | null>(null);
  const finishSend = useRef<(() => void) | null>(null);
  const wide = useWide();
  const listOpen = useRouteParam("chat") === "list";
  const settings = useRouteParam("settings");
  const visible =
    !wide &&
    !listOpen &&
    settings === null &&
    target === null &&
    status === "active";

  // A phone keeps the room mounted behind the chat list. Don't bring back a
  // send that started before leaving the pane or switching tabs.
  useLayoutEffect(() => {
    const clear = () => {
      outgoingRef.current = null;
      finishSend.current?.();
    };
    document.addEventListener("visibilitychange", clear);
    return () => {
      document.removeEventListener("visibilitychange", clear);
      clear();
    };
  }, [outgoingRef, visible]);

  useLayoutEffect(
    () => () => {
      follower.reset();
    },
    [follower],
  );

  // Where the reader went in what there was to see. What came in since has
  // yet to be followed.
  const heed = useCallback(
    (list: HTMLElement) => {
      const moved = pendingScroll(list, lastTop.current);
      const { turned } = follower;
      follower.forget();
      if (moved !== 0 || turned) {
        follower.giveWay(moved);
        following.current =
          !follower.turned &&
          nearEnd(list, lastEnd.current - lastTop.current - moved);
      }
      lastTop.current = list.scrollTop;
    },
    [follower],
  );
  // Goes to the end if the reader is there.
  const follow = useCallback(
    (list: HTMLElement, smooth: boolean, pushed = false) => {
      if (following.current) {
        follower.follow(
          list,
          list.querySelector("article")?.parentElement ?? null,
          smooth,
          { pushed },
        );
        lastTop.current = list.scrollTop;
      }
      lastEnd.current = endOf(list);
    },
    [follower],
  );

  useLayoutEffect(() => {
    const list = log.current;
    if (list === null) return;
    // The room snapshot may still be catching up with Inbox. Once the post
    // arrives, leave scrolling to the reader, even when another poll lands.
    if (target !== reached.current && post.current !== null) {
      reached.current = target;
      following.current = false;
      follower.reset();
      post.current.focus({ preventScroll: true });
      if (typeof post.current.scrollIntoView === "function")
        post.current.scrollIntoView({ block: "center" });
    } else {
      heed(list);
    }
    // A post that comes in moves the thread up to it. The first ones are
    // just there.
    follow(list, opened.current, outgoingRef.current !== null);
    opened.current = true;
  }, [messages.length, target, outgoingRef, follower, heed, follow]);

  // The end also moves as the message field or a keyboard takes room, or a
  // post changes its height.
  useLayoutEffect(() => {
    const list = log.current;
    const thread = list?.firstElementChild;
    if (!list || !thread || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
      heed(list);
      follow(list, follower.running);
    });
    observer.observe(list);
    observer.observe(thread);
    return () => {
      observer.disconnect();
    };
  }, [follower, heed, follow]);

  // Only as it first shows: neither its confirmation nor a later poll moves
  // it again.
  useLayoutEffect(() => {
    const sent = outgoingRef.current;
    if (sent === null) return;
    outgoingRef.current = null;
    const index = messages.findIndex(({ id }) => id === sent);
    if (
      index === -1 ||
      !visible ||
      document.hidden ||
      !following.current ||
      window.matchMedia("(prefers-reduced-motion: reduce)").matches
    )
      return;

    const bubble = log.current?.querySelector<HTMLParagraphElement>(
      `[data-post="${String(index)}"]`,
    );
    if (!bubble) return;
    // A resize or a change in motion preference can cancel the animation
    // without an animationend. Neither should leave it armed for replay.
    const finish = (event?: Event) => {
      if (event && event.target !== bubble) return;
      bubble.removeEventListener("animationend", finish);
      bubble.removeEventListener("animationcancel", finish);
      bubble.classList.remove(SEND_IN);
      if (finishSend.current === finish) finishSend.current = null;
    };
    finishSend.current = finish;
    bubble.addEventListener("animationend", finish);
    bubble.addEventListener("animationcancel", finish);
    bubble.classList.add(SEND_IN);
  });

  const { questions, answered } = threads(messages);
  return (
    <div className="relative flex min-h-0 flex-1 flex-col">
      <div
        ref={log}
        role="log"
        aria-label={direct ? "Direct messages" : "Room messages"}
        tabIndex={0}
        className="
          peer flex min-h-0 flex-1 log-clear flex-col overflow-y-auto
          overscroll-contain px-3
          focus-visible:outline-none
          max-lg:focus-visible:inset-ring-2 max-lg:focus-visible:inset-ring-ring
          sm:px-6
        "
        onScroll={({ currentTarget }) => {
          heed(currentTarget);
        }}
      >
        <Thread>
          {messages.length === 0 && status === "active" ? (
            <p className="m-auto text-center text-sm text-muted-foreground">
              No messages yet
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
            const bot = message.via_bot
              ? participants.find(
                  (item) =>
                    item.owner === message.author &&
                    item.bot.id === message.author_bot,
                )
              : undefined;
            const botName = message.via_bot
              ? (bot?.label ??
                roomBotLabel(members, message.author, message.author_bot))
              : "";
            const botId =
              message.via_bot && owner?.left_after !== undefined
                ? roomBotPhotoId(local, owner.id, message.author_bot)
                : bot?.botId;
            const sender = mine
              ? "You"
              : message.via_bot
                ? `Bot ${label(botName)} · ${label(name)}`
                : label(name);
            return (
              <article
                key={keys.get(message.id) ?? message.id}
                ref={linked ? post : undefined}
                tabIndex={linked ? -1 : undefined}
                aria-label={sender}
                className={cn(
                  `
                    flex gap-2 wrap-anywhere
                    focus:rounded-lg focus:outline-2 focus:outline-ring
                    sm:gap-3
                    lg:gap-2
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
                      lg:pr-10
                    `,
                )}
              >
                {mine ? null : (
                  <Lane
                    named={!oneToOne}
                    className="
                      pt-1
                      lg:pt-0
                    "
                  >
                    {!start ? null : !message.via_bot ? (
                      <ProfileAvatar
                        size="thread"
                        name={name}
                        avatar={
                          peers?.find(({ id }) => id === message.author)
                            ?.avatar ?? ""
                        }
                      />
                    ) : mentionRef &&
                      bot &&
                      message.kind !== "message" &&
                      (local.local || bot.owner !== local.me) ? (
                      <Button
                        size="icon"
                        variant="ghost"
                        className="
                          pointer-coarse:-m-2
                          lg:pointer-coarse:-m-3
                          lg:pointer-fine:-m-1
                        "
                        aria-label={`Mention ${label(botName)}`}
                        disabled={busy}
                        onMouseDown={(event) => {
                          event.preventDefault();
                        }}
                        onClick={() => {
                          mentionRef.current?.mention(bot);
                        }}
                      >
                        <BotAvatar name={botName} botId={botId} size="thread" />
                      </Button>
                    ) : (
                      <BotAvatar name={botName} botId={botId} size="thread" />
                    )}
                  </Lane>
                )}
                <div
                  className={cn(
                    "flex min-w-0 flex-1 flex-col gap-1",
                    mine ? "items-end" : "items-start",
                  )}
                >
                  {start && showSender ? (
                    <p
                      className="
                        max-w-full px-1 text-xs font-medium
                        text-muted-foreground
                      "
                    >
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
                        max-w-full rounded-lg bg-surface-raised px-2 py-1
                        text-sm whitespace-pre-wrap text-muted-foreground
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
                    data-post={mine ? index : undefined}
                    className={cn(bubble(mine, end))}
                  >
                    <PostText text={message.text} />
                  </p>
                  {outbox.some(({ key }) => key === message.id) ? (
                    <span className="sr-only">Sending</span>
                  ) : null}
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
        </Thread>
      </div>
      <LogEdges />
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

function Composer({ children }: { readonly children: ReactNode }) {
  return (
    <div className="relative flex max-h-2/3 shrink-0 flex-col">
      <div
        className="
          scroll-bottom overflow-y-auto overscroll-contain px-3 pt-2
          sm:px-6
          lg:pt-0
        "
      >
        <div
          className="
            mx-auto flex w-full thread-width flex-wrap items-center gap-x-2
            rounded-2xl bg-input composer-box composer-focus
            has-aria-invalid:inset-ring-2
            has-aria-invalid:inset-ring-destructive
            lg:pl-3
          "
        >
          {children}
        </div>
      </div>
    </div>
  );
}

function PrivateBrief({
  local,
  run,
  busy,
  sender,
  recipient,
  cancel,
  sent,
}: Controls & {
  readonly sender: RoomParticipant;
  readonly recipient: RoomParticipant;
  readonly cancel: () => void;
  readonly sent: () => void;
}) {
  const route = useId();
  return (
    <>
      <div className="flex w-full items-center gap-2">
        <p id={route} className="min-w-0 flex-1 text-sm wrap-anywhere">
          Private ·{" "}
          <bdi>
            <PlainText text={sender.label} strict />
          </bdi>{" "}
          →{" "}
          <bdi>
            <PlainText text={recipient.label} strict />
          </bdi>
        </p>
        <Button
          size="sm"
          variant="ghost"
          aria-label="Cancel private brief"
          disabled={busy}
          onClick={cancel}
        >
          Cancel
        </Button>
      </div>
      <MessageField
        chatComposer
        busy={busy}
        label="Private brief"
        describedBy={route}
        confirmation={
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
        }
        send={async (text) => {
          await run({
            op: "send",
            room: local.room.id,
            text,
            target: recipient.owner,
            via_bot: true,
            ...(recipient.bot.id === undefined
              ? {}
              : { target_bot: recipient.bot.id }),
            ...(sender.bot.id === undefined
              ? {}
              : { author_bot: sender.bot.id }),
          });
          sent();
        }}
      />
    </>
  );
}

interface Brief {
  readonly recipient: string;
  readonly sender: string;
  readonly botId: number | null;
}

function Messages({ local, run, busy, target, peers }: MessagesProps) {
  const { id, direct, status } = local.room;
  const participants = chatParticipants(local);
  const soleBot =
    direct && participants.length === 1 ? participants[0] : undefined;
  const mentionRef = useRef<MentionHandle>(null);
  const [brief, setBrief] = useState<Brief | null>(null);
  const [draftKey, setDraftKey] = useState(0);
  const outgoingRef = useRef<string | null>(null);
  const posted = useRef(0);
  const [outbox, setOutbox] = useState<readonly Sent[]>([]);
  async function publish(action: SendAction) {
    posted.current += 1;
    const key = `sent:${String(posted.current)}`;
    const entry = { key, action, after: local.room.messages.length };
    outgoingRef.current = key;
    setOutbox((current) => [...current, entry]);
    try {
      await run(action);
    } catch (error) {
      setOutbox((current) => current.filter((other) => other !== entry));
      throw error;
    }
  }
  const timeline = (
    <Timeline
      local={local}
      peers={peers}
      busy={busy}
      run={run}
      target={target}
      sent={outbox}
      outgoingRef={outgoingRef}
      mentionRef={status === "active" && !soleBot && !brief ? mentionRef : null}
    />
  );
  if (status !== "active") {
    if (brief) setBrief(null);
    return (
      <>
        {timeline}
        <p
          role="status"
          className="pt-3 safe-bottom text-center text-sm text-muted-foreground"
        >
          {direct ? "Conversation closed." : "Room closed."}
        </p>
      </>
    );
  }

  const bots = local.local
    ? participants
    : participants.filter((bot) => bot.owner !== local.me);
  const senders = direct
    ? []
    : participants.filter(
        (bot) =>
          bot.owner === local.me && (bot.bot.id ?? local.bot_id) !== null,
      );
  // Only invitation rooms freeze a separate choice for bot questions.
  function sendersFor(recipient: RoomParticipant) {
    return recipient.owner !== local.me &&
      (local.local || recipient.bot.allow_bots)
      ? senders
      : undefined;
  }
  // Resolve both ends again on every poll. A lone sender has no ID in the
  // public roster, so also bind the brief to its private workspace bot ID.
  const recipient = brief && bots.find((bot) => bot.key === brief.recipient);
  const sender =
    brief &&
    recipient &&
    sendersFor(recipient)?.find(
      (bot) =>
        bot.key === brief.sender &&
        (bot.bot.id ?? local.bot_id) === brief.botId,
    );
  if (brief && !sender) setBrief(null);

  return (
    <>
      {timeline}
      <Composer>
        {/* Keep the unsent public draft for Cancel, never as a brief. */}
        <Activity mode={brief ? "hidden" : "visible"} key={draftKey}>
          <MessageField
            chatComposer
            busy={busy || brief !== null}
            mentionRef={mentionRef}
            mentions={
              !soleBot && bots.length > 0
                ? {
                    bots,
                    title: botTitle,
                    direct: direct === true,
                    single: !local.local,
                    sendersFor,
                    onDelegate: (to, from) => {
                      setBrief({
                        recipient: to.key,
                        sender: from.key,
                        botId: from.bot.id ?? local.bot_id,
                      });
                    },
                  }
                : undefined
            }
            label={
              soleBot
                ? `Message ${label(soleBot.label)}`
                : direct
                  ? `Message all ${String(bots.length)} bots`
                  : "Message everyone"
            }
            send={(text, targets) => {
              if (targets.length > 1) {
                return publish({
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
              }
              const to = soleBot ?? targets[0];
              return publish({
                op: "send",
                room: id,
                text,
                target: to?.owner ?? null,
                via_bot: false,
                ...(to?.bot.id === undefined ? {} : { target_bot: to.bot.id }),
              });
            }}
          />
        </Activity>
        {sender ? (
          <PrivateBrief
            local={local}
            run={run}
            busy={busy}
            sender={sender}
            recipient={recipient}
            cancel={() => {
              flushSync(() => {
                setBrief(null);
              });
              mentionRef.current?.focus();
            }}
            sent={() => {
              setDraftKey((current) => current + 1);
              setBrief(null);
            }}
          />
        ) : null}
      </Composer>
    </>
  );
}

export function Conversation({
  local,
  peers,
  busy,
  run,
  children,
  panelLabel,
  message = null,
}: RoomProps & {
  readonly children?: ReactNode;
  readonly peers?: SharedThread["authors"];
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
      <Messages
        local={local}
        peers={local.local ? peers : undefined}
        busy={busy}
        run={run}
        target={message}
      />
    </div>
  );
}
