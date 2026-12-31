import {
  Activity,
  Fragment,
  memo,
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { flushSync } from "react-dom";

import { t, tx, useLocale, useT } from "../../i18n";
import { Badge, Button, cn, useWorkspaceShortcut } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { bubble } from "../chat/bubble";
import { LogEdges } from "../chat/ChatHeader";
import { DayDivider } from "../chat/DayDivider";
import { dayKey } from "../chat/days";
import { Kept } from "../chat/kept";
import { whileMarked } from "../chat/linked";
import { FieldBox, FieldDock } from "../chat/MessageField";
import { MessageTime, type MessageBar } from "../chat/MessageFoot";
import {
  EmptyLog,
  JumpToLatest,
  LogArea,
  LogFoot,
  MessageLog,
} from "../chat/MessageLog";
import { MessageRow, Sender } from "../chat/MessageRow";
import { MessageText, type MessageMenuEvent } from "../chat/MessageText";
import { PlainText } from "../chat/PlainText";
import { quoteText } from "../chat/quoteText";
import { ReplyQuote, type Quoted } from "../chat/ReplyQuote";
import { Sending } from "../chat/SendState";
import { reveal } from "../chat/text";
import { useLatestRows } from "../chat/useLatestRows";
import {
  useMessageActions,
  type MessageTarget,
} from "../chat/useMessageActions";
import { useMessageLog } from "../chat/useMessageLog";
import { useRouteParam } from "../shell/navigation";
import { useWide } from "../shell/useWide";
import { BriefField } from "./BriefField";
import { RoomDrafts } from "./drafts";
import { ProfileAvatar } from "./ProfileAvatar";
import { RoomField, type RoomFieldHandle } from "./RoomField";
import {
  chatParticipants,
  roomBotLabel,
  roomBotPhotoId,
  type RoomParticipant,
} from "./roomMentions";
import {
  isSilent,
  roomRows,
  type RoomRow,
  type SendAction,
  type Sent,
} from "./roomRows";
import type { SharedThread } from "./threads";
import {
  activeMembers,
  memberLabel,
  roomBots,
  type Local,
  type Message,
  type RoomProps,
} from "./types";

/** Also shown beside a private decision, before the owner releases a reply. */
export function Audience({ local }: { readonly local: Local }) {
  const { members } = local.room;
  if (local.room.direct) {
    const requester = members.find(({ id }) => id !== local.me);
    if (!requester) return null;
    const multiple = members.some((member) => member.bots !== undefined);
    return (
      <p className="text-xs wrap-anywhere text-muted-foreground">
        {tx(multiple ? "people.audience.replyTo" : "people.audience.only", {
          name: (
            <bdi>
              <PlainText text={memberLabel(requester, members)} strict />
            </bdi>
          ),
        })}
      </p>
    );
  }
  return (
    <p className="text-xs wrap-anywhere text-muted-foreground">
      <span className="font-medium text-foreground">
        {t("people.audience.everyone")}{" "}
      </span>
      {activeMembers(members).map((member, index) => (
        <span key={member.id}>
          {index === 0 ? null : " · "}
          <Speaker local={local} author={member.id} bot={false} />
          {roomBots(member).map((bot) => (
            <span key={bot.id ?? "single"}>
              {" "}
              {tx("people.audience.withBot", {
                bot: (
                  <bdi>
                    <PlainText
                      text={roomBotLabel(members, member.id, bot.id)}
                      strict
                    />
                  </bdi>
                ),
              })}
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
  const mine = author === local.me;
  if (!bot) return mine ? tx("people.speaker.you", { name: person }) : person;
  const tag = t("people.speaker.tag");
  return tx(mine ? "people.speaker.ownBot" : "people.speaker.bot", {
    tag: badge ? <Badge variant="secondary">{tag}</Badge> : tag,
    bot: (
      <bdi>
        <PlainText text={roomBotLabel(members, author, botId)} strict />
      </bdi>
    ),
    owner: person,
  });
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
        {tx(local.room.direct ? "people.offer.direct" : "people.offer.room", {
          who: <Speaker local={local} author={offer.author} bot={false} />,
        })}
      </p>
      <Button
        disabled={busy || sent}
        onClick={() => {
          choose("confirm");
        }}
      >
        {t("people.offer.confirm")}
      </Button>
      <Button
        variant="outline"
        disabled={busy || sent}
        onClick={() => {
          choose("cancel");
        }}
      >
        {t("people.offer.cancel")}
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
      {message.kind === "offer"
        ? tx("people.waiting.decision", {
            who: <Speaker local={local} author={question.author} bot={false} />,
          })
        : tx("people.waiting.reply", {
            who: (
              <Speaker
                local={local}
                author={question.target}
                bot={message.kind === "message"}
                botId={question.target_bot}
              />
            ),
          })}
    </p>
  );
}

/** The post that another one answers by name; null for one that is gone. */
function quotedPost(
  { me, room: { members } }: Local,
  post: Message | null,
  say = t,
): Quoted {
  if (post === null) return { state: "gone" };
  const { author, author_bot: bot, via_bot: viaBot, text } = post;
  const owner = members.find(({ id }) => id === author);
  return {
    state: "shown",
    name: viaBot
      ? roomBotLabel(members, author, bot, say)
      : author === me
        ? null
        : owner === undefined
          ? ""
          : memberLabel(owner, members),
    text: quoteText(text),
  };
}

/** What a room's rows get besides their own, the same for all. */
interface PostContext extends Controls {
  readonly peers: SharedThread["authors"];
  /** Opens the menu of a post. */
  readonly onActions: (event: MessageMenuEvent, target: MessageTarget) => void;
  /** The bar below a post. */
  readonly barOf: (target: MessageTarget) => MessageBar;
  /** Answers a post by name; undefined while none can be. */
  readonly onReply: ((target: MessageTarget) => void) | undefined;
  /** Addresses the draft to a bot; null while nothing can. */
  readonly onMention: ((bot: RoomParticipant) => void) | null;
}

/** Whose post it is, at its side. */
function PostAvatar({
  local,
  busy,
  peers,
  onMention,
  message,
}: Pick<PostContext, "local" | "busy" | "peers" | "onMention"> & {
  readonly message: Message;
}) {
  const { members } = local.room;
  const owner = members.find(({ id }) => id === message.author);
  if (!message.via_bot)
    return (
      <ProfileAvatar
        size="thread"
        name={owner === undefined ? "" : memberLabel(owner, members)}
        avatar={peers?.find(({ id }) => id === message.author)?.avatar ?? ""}
      />
    );
  const bot = chatParticipants(local).find(
    (item) =>
      item.owner === message.author && item.bot.id === message.author_bot,
  );
  const name =
    bot?.label ?? roomBotLabel(members, message.author, message.author_bot);
  const avatar = (
    <BotAvatar
      name={name}
      botId={
        owner?.left_after !== undefined
          ? roomBotPhotoId(local, owner.id, message.author_bot)
          : bot?.botId
      }
      size="thread"
    />
  );
  return onMention &&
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
      aria-label={t("people.post.mention", { name: label(name) })}
      disabled={busy}
      onMouseDown={(event) => {
        event.preventDefault();
      }}
      onClick={() => {
        onMention(bot);
      }}
    >
      {avatar}
    </Button>
  ) : (
    avatar
  );
}

/**
 * One entry of the room's log: a post, with whom it is from and to, the post
 * or question it answers, when it came, and what it waits for. Its text comes
 * from another person or their bot, also from another server, and shows as any
 * message does (MessageText), which runs and loads nothing. Memoized: scrolling and
 * rows that join above render the log, not each post.
 */
const Post = memo(function Post({
  local,
  run,
  busy,
  peers,
  onActions,
  barOf,
  onReply,
  onMention,
  onOpen,
  row: { posts, start, end, at, quoted, question, askedAt, adjacent, answered },
  sending,
  arriving,
  sought,
  linked,
  onSendMount,
}: PostContext & {
  readonly row: RoomRow;
  /** The room does not have it yet. */
  readonly sending: boolean;
  /** Goes to the post with that ID. */
  readonly onOpen: (post: string) => void;
  /** How it arrives in sight, if it does. */
  readonly arriving: "send" | "rise" | "fade" | null;
  /** The post a link asked for, and whether it is marked still. */
  readonly sought: boolean;
  readonly linked: boolean;
  readonly onSendMount: (entry: HTMLLIElement | null) => void;
}) {
  useLocale();
  const { members, status, direct } = local.room;
  const [message] = posts;
  const participants = chatParticipants(local);
  const oneToOne =
    direct &&
    members.reduce((count, member) => count + roomBots(member).length, 0) === 1;
  const mentionable = oneToOne
    ? undefined
    : local.local
      ? participants
      : participants.filter((bot) => bot.owner !== local.me);
  const mine = message.author === local.me && !message.via_bot;
  const directReply = direct && message.via_bot && message.kind === "reply";
  const showSender = oneToOne
    ? !mine && !directReply
    : !mine || message.target !== null;
  const owner = mine
    ? undefined
    : members.find(({ id }) => id === message.author);
  const name = owner === undefined ? "" : memberLabel(owner, members);
  const target: MessageTarget = {
    // Without an ID of the room's own, nothing can answer it yet.
    ...(sending ? {} : { key: message.id }),
    text: message.text,
    at,
  };
  const targets = posts.map((item, position) =>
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
  );
  // A post that was there, or came in out of sight, never arrives.
  const [fresh, setFresh] = useState(
    () => arriving !== null && !document.hidden,
  );
  if (fresh && arriving === null) setFresh(false);
  return (
    <MessageRow
      ref={fresh && arriving === "send" ? onSendMount : undefined}
      mine={mine}
      start={start}
      named={!oneToOne}
      avatar={
        <PostAvatar
          local={local}
          busy={busy}
          peers={peers}
          onMention={onMention}
          message={message}
        />
      }
      arriving={fresh}
      effect={arriving ?? "fade"}
      label={
        mine
          ? t("people.you")
          : message.via_bot
            ? t("people.speaker.bot", {
                tag: t("people.speaker.tag"),
                bot: label(
                  roomBotLabel(members, message.author, message.author_bot),
                ),
                owner: label(name),
              })
            : label(name)
      }
      sought={sought}
      state={
        !end || at === undefined ? null : sending ? (
          <Sending since={at} />
        ) : (
          <MessageTime time={at} mine={mine} />
        )
      }
      note={
        status === "active" && question !== undefined
          ? posts.map((item) =>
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
          : null
      }
      barOf={() => barOf(target)}
      onSwipe={
        onReply === undefined || sending
          ? undefined
          : () => {
              onReply(target);
            }
      }
    >
      {start && showSender ? (
        <Sender mine={mine}>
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
              <PlainText text={name} strict />
            </bdi>
          )}
          {oneToOne || message.target === null ? null : mine ? (
            tx("people.post.to", { names: targets })
          ) : (
            <> → {targets}</>
          )}
        </Sender>
      ) : null}
      {question !== undefined &&
      message.reply_to !== null &&
      !(directReply && adjacent) ? (
        <blockquote
          className="
            max-w-full rounded-lg bg-surface-raised px-2 py-1 text-sm
            wrap-anywhere text-muted-foreground
          "
        >
          {tx("people.post.asked", {
            who: (
              <Speaker
                local={local}
                author={question.author}
                bot={question.via_bot}
                botId={question.author_bot}
              />
            ),
          })}
          <MessageText
            text={question.text}
            onQuickActions={(event) => {
              onActions(event, {
                key: question.id,
                text: question.text,
                at: askedAt,
              });
            }}
            className="rounded-sm wrap-break-word whitespace-pre-wrap"
          />
        </blockquote>
      ) : null}
      <MessageText
        text={message.text}
        participants={mentionable}
        allMentions={local.local === true}
        quote={
          quoted === undefined ? undefined : (
            <ReplyQuote
              quoted={quotedPost(local, quoted)}
              onOpen={
                quoted === null
                  ? undefined
                  : () => {
                      onOpen(quoted.id);
                    }
              }
            />
          )
        }
        linked={linked}
        onQuickActions={(event) => {
          onActions(event, target);
        }}
        className={cn(bubble(mine, end))}
      />
    </MessageRow>
  );
});

/** The posts of a room, on the log every chat has (useMessageLog). */
function RoomLog({
  sent,
  target,
  onCopy,
  ...context
}: PostContext & {
  readonly sent: readonly Sent[];
  /** The post a link asks for. */
  readonly target: string | null;
  /** Copies a text, as its Quick actions do. */
  readonly onCopy: (text: string) => void;
}) {
  const { local } = context;
  const { id, status, direct } = local.room;
  const rows = useMemo(() => roomRows(local, sent), [local, sent]);
  // A phone keeps the room mounted behind the chat list.
  const wide = useWide();
  const listOpen = useRouteParam("chat") === "list";
  const settings = useRouteParam("settings");
  const visible = (wide || !listOpen) && settings === null;
  const reply = useMemo(
    () =>
      local.room.messages.findLast(
        (message) =>
          message.via_bot && message.kind === "reply" && !isSilent(message),
      ),
    [local],
  );
  useWorkspaceShortcut(
    "copyReply",
    visible && reply !== undefined
      ? () => {
          onCopy(reply.text);
        }
      : null,
  );
  // The first ones are just there; the others come in.
  const [opened] = useState(rows.length);

  // A quote pressed goes to its post as a link does, until another link does.
  // Each press is a goal of its own, so the same post is gone to again.
  const [jump, setJump] = useState({
    post: null as string | null,
    turn: 0,
    under: target,
  });
  if (jump.under !== target) setJump({ ...jump, post: null, under: target });
  const onOpen = useCallback((post: string) => {
    setJump((last) => ({ ...last, post, turn: last.turn + 1 }));
  }, []);
  const asked = jump.post ?? target;
  const goal =
    jump.post === null ? target : `${jump.post}:${String(jump.turn)}`;

  // The goal gone to, once its post is no longer marked.
  const [seen, setSeen] = useState<string | null>(null);
  if (goal === null && seen !== null) setSeen(null);
  const found =
    asked === null
      ? undefined
      : rows.find(({ posts }) => posts.some((post) => post.id === asked));
  const marked = found !== undefined && goal !== seen;
  useEffect(
    () =>
      marked
        ? whileMarked(() => {
            setSeen(goal);
          })
        : undefined,
    [marked, goal],
  );

  const { shown, earlier, showEarlier } = useLatestRows(
    rows,
    id,
    goal !== null,
  );
  const [kept] = useState(() => new Kept<readonly string[]>());
  const keys = useMemo(
    () =>
      kept.of(
        shown.flatMap((row) =>
          row.day === undefined ? [row.id] : [dayKey(row.id), row.id],
        ),
      ),
    [kept, shown],
  );
  const blank = rows.length === 0;
  const log = useMessageLog({
    chat: id,
    keys,
    blank,
    pin: !blank,
    goal,
    linkedKey: marked ? found.id : null,
    glides: true,
    joining: earlier,
    showEarlier,
  });
  const { onSendMount, short, away } = log;
  const skipped = rows.length - shown.length;
  return (
    <LogArea>
      <MessageLog
        log={log}
        label={t(direct ? "people.chat.log" : "people.room.log")}
        blank={blank}
        empty={status === "active" ? <EmptyLog /> : null}
      >
        {shown.map((row, index) => {
          const own = sent.find(({ key }) => key === row.id);
          const [{ id: post, author, via_bot: bot }] = row.posts;
          return (
            <Fragment key={row.id}>
              {row.day === undefined ? null : <DayDivider time={row.day} />}
              <Post
                {...context}
                row={row}
                // The room's own post has an ID of its own.
                sending={own?.key === post}
                arriving={
                  !visible || skipped + index < opened
                    ? null
                    : own !== undefined
                      ? "send"
                      : author === local.me && !bot
                        ? "rise"
                        : "fade"
                }
                sought={row === found}
                linked={marked && row === found}
                onOpen={onOpen}
                onSendMount={onSendMount}
              />
            </Fragment>
          );
        })}
      </MessageLog>
      <LogEdges />
      {away ? (
        <LogFoot short={short}>
          <JumpToLatest log={log} arriving={visible} />
        </LogFoot>
      ) : null}
    </LogArea>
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
    <div className="mx-auto w-full thread-width">
      <FieldBox>
        <div className="flex w-full items-center gap-2">
          <p id={route} className="min-w-0 flex-1 text-sm wrap-anywhere">
            {tx("people.brief.route", {
              from: (
                <bdi>
                  <PlainText text={sender.label} strict />
                </bdi>
              ),
              to: (
                <bdi>
                  <PlainText text={recipient.label} strict />
                </bdi>
              ),
            })}
          </p>
          <Button
            size="sm"
            variant="ghost"
            aria-label={t("people.brief.cancel")}
            disabled={busy}
            onClick={cancel}
          >
            {t("people.cancel")}
          </Button>
        </div>
        <BriefField
          autoFocus
          busy={busy}
          describedBy={route}
          confirmation={
            <>
              <p className="text-sm font-medium wrap-anywhere">
                {tx("people.brief.willAsk", {
                  from: (
                    <Speaker
                      local={local}
                      author={local.me}
                      bot
                      botId={sender.bot.id}
                    />
                  ),
                  to: (
                    <Speaker
                      local={local}
                      author={recipient.owner}
                      bot
                      botId={recipient.bot.id}
                    />
                  ),
                })}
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
      </FieldBox>
    </div>
  );
}

interface Brief {
  readonly recipient: string;
  readonly sender: string;
  readonly botId: number | null;
}

function Messages({
  local,
  run,
  busy,
  target,
  peers,
  drafts,
}: Controls & {
  readonly target: string | null;
  readonly peers: SharedThread["authors"];
  readonly drafts: RoomDrafts;
}) {
  const { id, direct, status } = local.room;
  const participants = chatParticipants(local);
  // A multi-bot Ask must not become literal one-to-one mode when a bot
  // leaves: that would silently send a stale reference to a different bot.
  const soleBot =
    direct &&
    local.room.members.reduce(
      (count, member) => count + roomBots(member).length,
      0,
    ) === 1
      ? participants[0]
      : undefined;
  const field = useRef<RoomFieldHandle>(null);
  const [brief, setBrief] = useState<Brief | null>(null);
  const posted = useRef(0);
  const [outbox, setOutbox] = useState<readonly Sent[]>([]);
  async function publish(action: SendAction) {
    posted.current += 1;
    const entry = {
      key: `sent:${String(posted.current)}`,
      action,
      after: local.room.messages.length,
      atMs: Date.now(),
    };
    setOutbox((current) => [...current, entry]);
    try {
      await run(action);
    } catch (error) {
      setOutbox((current) => current.filter((other) => other !== entry));
      throw error;
    }
  }
  // Only a public message answers a post, and only while one can be written.
  const writing = status === "active" && !brief;
  const answers = local.replies === true;
  const reply = useCallback(
    ({ key }: MessageTarget) => {
      drafts.set(id, {
        text: "",
        bots: undefined,
        ...drafts.get(id),
        quote: key,
      });
      field.current?.focus();
    },
    [drafts, id],
  );
  const onReply = writing && answers ? reply : undefined;
  const say = useT();
  const quotedOf = useCallback(
    (post: string) =>
      quotedPost(
        local,
        local.room.messages.find((message) => message.id === post) ?? null,
        say,
      ),
    [local, say],
  );
  const mention = useCallback((bot: RoomParticipant) => {
    field.current?.mention(bot);
  }, []);
  const {
    open: onActions,
    barOf,
    copy,
    overlays,
  } = useMessageActions({ onReply });
  const timeline = (
    <>
      <RoomLog
        local={local}
        peers={peers}
        busy={busy}
        run={run}
        target={target}
        sent={outbox}
        onCopy={copy}
        onActions={onActions}
        barOf={barOf}
        onReply={onReply}
        onMention={writing && !soleBot ? mention : null}
      />
      {overlays}
    </>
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
          {t(direct ? "people.chat.closed" : "people.room.closed")}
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
      <FieldDock scrolls={brief !== null}>
        {/* Keep the unsent public draft for Cancel, never as a brief. */}
        <Activity mode={brief ? "hidden" : "visible"}>
          <RoomField
            ref={field}
            room={id}
            drafts={drafts}
            busy={busy || brief !== null}
            mentions={
              !soleBot && (bots.length > 0 || direct)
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
                ? t("people.field.toOne", { name: label(soleBot.label) })
                : direct
                  ? t("people.field.toAllBots", { count: bots.length })
                  : t("people.field.toEveryone")
            }
            quotedOf={answers ? quotedOf : undefined}
            send={(text, targets, quote) => {
              const answered = quote === undefined ? {} : { quote };
              if (targets.length > 1) {
                return publish({
                  op: "send",
                  room: id,
                  text,
                  target: null,
                  via_bot: false,
                  ...answered,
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
                ...answered,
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
              field.current?.focus();
            }}
            sent={() => {
              drafts.set(id, { text: "", bots: undefined });
              setBrief(null);
            }}
          />
        ) : null}
      </FieldDock>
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
  drafts,
}: RoomProps & {
  readonly children?: ReactNode;
  readonly peers?: SharedThread["authors"];
  readonly panelLabel?: string | undefined;
  readonly message?: string | null;
  /** Unsent messages by room, kept above the chat for this page only. */
  readonly drafts?: RoomDrafts | undefined;
}) {
  const [ownDrafts] = useState(() => new RoomDrafts());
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
        drafts={drafts ?? ownDrafts}
      />
    </div>
  );
}
