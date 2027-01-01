import { Eye, Pencil, Trash2, Users } from "lucide-react";
import {
  Activity,
  Fragment,
  memo,
  use,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentProps,
  type ReactNode,
} from "react";
import { flushSync } from "react-dom";

import { listFormat, t, tx, useLocale, useT } from "../../i18n";
import {
  Badge,
  Button,
  cn,
  ConfirmButton,
  useWorkspaceShortcut,
  whileMarked,
} from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { ActivityRow } from "../chat/ActivityRow";
import { Arrival } from "../chat/Arrival";
import { AskingContext } from "../chat/asking/cards";
import { FriendCard } from "../chat/asking/FriendCard";
import { spend } from "../chat/attachments";
import { bubble } from "../chat/bubble";
import { LogEdges } from "../chat/ChatHeader";
import { DayDivider } from "../chat/DayDivider";
import { dayKey } from "../chat/days";
import { withChatTitles, withChosenChats } from "../chat/chatReferences";
import { DropOverlay } from "../chat/DropOverlay";
import { ImageGallery } from "../chat/ImageGallery";
import { Kept, KeptList } from "../chat/kept";
import { LoadFailed, LogNotice } from "../chat/LogNotice";
import { FieldBox, FieldDock } from "../chat/MessageField";
import { MessageFiles } from "../chat/MessageFiles";
import {
  MessageTime,
  type MessageAction,
  type MessageBar,
} from "../chat/MessageFoot";
import {
  EmptyLog,
  JumpToLatest,
  LogArea,
  LogFoot,
  MessageLog,
} from "../chat/MessageLog";
import { MessageRow, Sender } from "../chat/MessageRow";
import { MessageSkeleton } from "../chat/MessageSkeleton";
import {
  BubbleQuote,
  MessageText,
  type MessageMenuEvent,
} from "../chat/MessageText";
import { PlainText } from "../chat/PlainText";
import { quoteText } from "../chat/quoteText";
import { ReactionChips, type Reacting } from "../chat/Reactions";
import { OLD_REACTIONS } from "../chat/reactionState";
import { ReplyQuote, type Quoted } from "../chat/ReplyQuote";
import { ReplyWords } from "../chat/ReplyWords";
import { NotSent, Sending, SendProblem } from "../chat/SendState";
import { attachmentsLabel, reveal } from "../chat/text";
import { ToolCallGroup } from "../chat/ToolCall";
import type { ChatHistoryWindow } from "../chat/useChatHistory";
import { useLatestRows } from "../chat/useLatestRows";
import { useLogPages } from "../chat/useLogPages";
import {
  useMessageActions,
  type MessageTarget,
} from "../chat/useMessageActions";
import { useMessageLog } from "../chat/useMessageLog";
import { useChatDrop } from "../chat/useFileDrop";
import type { ReactionSource } from "../chat/useReacting";
import { pendingId, type Attachments, type Engine } from "../connection";
import { messageUrl, navigate, useRouteParam } from "../shell/navigation";
import { useWide } from "../shell/useWide";
import { problem } from "./api";
import { BriefField } from "./BriefField";
import { RoomDrafts } from "./drafts";
import { QUIET, type LiveStep, type RoomNow } from "./live";
import { DeletePost, PostEditor } from "./PostEditor";
import { ProfileAvatar } from "./ProfileAvatar";
import { ReactedBy, reactedNames } from "./Reactions";
import { ReadBy, UnreadCount } from "./ReadBy";
import { RoomField, type RoomFieldHandle } from "./RoomField";
import {
  canDelete,
  canEdit,
  editsBlocked,
  filesBlocked,
  outgoing,
  readersOf,
  shownText,
} from "./roomLog";
import {
  chatParticipants,
  roomBotLabel,
  roomBotPhotoId,
  type RoomParticipant,
} from "./roomMentions";
import { RoomNote } from "./RoomNote";
import {
  isLine,
  isSilent,
  liveRows,
  roomRows,
  type KnownPosts,
  type LogRow,
  type RoomRow,
  type SendAction,
  type Sent,
} from "./roomRows";
import type { SharedThread } from "./threads";
import {
  activeMembers,
  formerBot,
  memberLabel,
  roomBots,
  type Local,
  type Message,
  type PendingPost,
  type RoomProps,
} from "./types";
import {
  cursorKey,
  isAsked,
  useJump,
  useRoomLog,
  type Jump,
  type RoomLogWindow,
  type RoomStream,
} from "./useRoomLog";

const andList = listFormat();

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
  const asking = use(AskingContext);
  const [sent, setSent] = useState(false);
  function choose(op: "confirm" | "cancel") {
    setSent(true);
    // The room shell reports failures. Leave the same offer available to retry.
    void run({ op, room: local.room.id, offer: offer.id }).catch(() => {
      setSent(false);
    });
  }
  const card = asking?.cards.find((entry) => entry.offer === offer.id);
  if (card !== undefined) {
    if (card.session_id === String(local.chat)) {
      return <FriendCard key={card.request_id} ask={card} />;
    }
    return card.state !== "open" ? null : (
      <div className="flex flex-wrap items-center gap-2">
        <p className="text-xs text-muted-foreground">
          {t("chatAsking.friend.elsewhere")}
        </p>
        <Button
          size="sm"
          variant="outline"
          onClick={() => {
            navigate("chat", card.session_id);
          }}
        >
          {t("chatAsking.friend.open")}
        </Button>
      </div>
    );
  }
  // The card of a new offer is about to come. One from before cards has these.
  if (asking !== null && !asking.settled) return null;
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
  if (message.kind === "cancel" && question.author === local.me) {
    return (
      <p className="text-xs text-muted-foreground">
        {t("chatAsking.friend.notAsked")}
      </p>
    );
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

/** The text of `post` on a line, or what it came with alone. */
function wording({ text, attached, deleted }: Message, say = t): string {
  if (deleted === true) return say("chat.reply.gone");
  return (
    shownText(text, say) ||
    attachmentsLabel(attached?.images ?? 0, attached?.files.length ?? 0, say)
  );
}

/** The post that another one answers by name; null for one that is gone. */
function quotedPost(
  { me, room: { members } }: Local,
  post: Message | "loading" | null,
  say = t,
): Quoted {
  if (post === null) return { state: "gone" };
  if (post !== "loading" && post.deleted === true) return { state: "gone" };
  if (post === "loading") return { state: "loading" };
  const { author, author_bot: bot, via_bot: viaBot } = post;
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
    text: quoteText(wording(post, say)),
  };
}

/** What to do with a post that was not sent. */
interface Unsent {
  readonly online: boolean;
  readonly retry: (entry: Sent) => void;
  readonly edit: (entry: Sent) => void;
  readonly discard: (entry: Sent) => void;
}

/** What changes the posts that are there. */
interface Changing {
  /** By post, an edit or deletion that another server has yet to take. */
  readonly pending: ReadonlyMap<string, PendingPost>;
  /** Sends such a one again, or lets go of it. */
  readonly settle: (op: "resend" | "discard", id: string) => void;
}

/** An edit or deletion of a post on its way, or what became of it. */
function PendingChange({
  change: { id, kind, state },
  busy,
  onSettle,
}: {
  readonly change: PendingPost;
  readonly busy: boolean;
  readonly onSettle: Changing["settle"];
}) {
  const deletes = kind === "delete";
  const look = {
    variant: "ghost",
    size: "sm",
    className: "px-1 font-semibold text-foreground",
    disabled: busy,
  } as const;
  if (state === "sending")
    return (
      <p role="status" className="px-2 text-xs text-muted-foreground">
        {t(deletes ? "people.change.deleting" : "people.change.saving")}
      </p>
    );
  return (
    <div className="flex max-w-full flex-wrap items-center gap-1 px-2">
      <p role="alert" className="text-xs wrap-anywhere text-destructive">
        {t(deletes ? "people.change.notDeleted" : "people.change.notEdited")}
      </p>
      <Button
        {...look}
        onClick={() => {
          onSettle("resend", id);
        }}
      >
        {t("chat.send.retry")}
      </Button>
      <ConfirmButton
        {...look}
        onConfirm={() => {
          onSettle("discard", id);
        }}
      >
        {t("people.change.discard")}
      </ConfirmButton>
    </div>
  );
}

/** What a room's rows get besides their own, the same for all. */
interface PostContext extends Controls {
  readonly unsent: Unsent;
  readonly changing: Changing;
  readonly reacting: Reacting;
  /** Where images and files are read; undefined where no post has any. */
  readonly source: Pick<Engine, "key" | "log"> | undefined;
  /** Asks for those that have not come once more. */
  readonly onFetch: (() => void) | undefined;
  /** Tells who has read a post. */
  readonly onReaders: (post: string) => void;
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
        owner !== undefined &&
        (owner.left_after !== undefined ||
          formerBot(owner, message.author_bot) !== undefined)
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
  unsent,
  changing,
  reacting,
  source,
  onFetch,
  onReaders,
  row: { posts, start, end, at, quoted, question, adjacent, waits, live },
  sending,
  uploaded,
  unread,
  arriving,
  sought,
  linked,
  outlined,
  onSendMount,
}: PostContext & {
  readonly row: RoomRow;
  /** What the room does not have yet. */
  readonly sending: Sent | undefined;
  /** This page's own copies of its images and files. */
  readonly uploaded: Attachments | undefined;
  /** How many have yet to read it, where the row says so. */
  readonly unread: number;
  /** Goes to the post with that ID. */
  readonly onOpen: (post: string) => void;
  /** How it arrives in sight, if it does. */
  readonly arriving: "send" | "rise" | "fade" | null;
  /** The post a link asked for, and whether it is marked still. */
  readonly sought: boolean;
  readonly linked: boolean;
  /** It is edited in the message field. */
  readonly outlined: boolean;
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
  const botReply = message.via_bot && message.kind === "reply";
  const showSender = oneToOne
    ? !mine && !botReply
    : !mine || message.target !== null;
  const owner = mine
    ? undefined
    : members.find(({ id }) => id === message.author);
  const name = owner === undefined ? "" : memberLabel(owner, members);
  const text = shownText(message.text);
  const { cursor, attached, edited = false, deleted = false } = message;
  const change = deleted ? undefined : changing.pending.get(message.id);
  const refused = sending?.pending?.state === "not_sent" ? sending : undefined;
  const target: MessageTarget = {
    // Without an ID of the room's own, nothing can answer it yet.
    ...(sending === undefined ? { key: message.id } : {}),
    text: withChatTitles(text),
    at,
    unsent: refused && {
      edit:
        attached !== undefined && uploaded === undefined
          ? undefined
          : () => {
              unsent.edit(refused);
            },
      discard: () => {
        unsent.discard(refused);
      },
    },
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
  const quote =
    quoted === undefined ? undefined : (
      <ReplyQuote
        quoted={quotedPost(local, quoted)}
        onOpen={
          quoted === null || quoted === "loading"
            ? undefined
            : () => {
                onOpen(quoted.id);
              }
        }
      />
    );
  const wordless = text === "" && attached !== undefined;
  // One that waits since before this page has no event to read them from.
  const shows =
    source === undefined || cursor === undefined || attached === undefined
      ? undefined
      : { source, cursor, ...attached };
  const openActions = wordless
    ? (event: MessageMenuEvent) => {
        onActions(event, target);
      }
    : undefined;
  // A post that was there, or came in out of sight, never arrives.
  const [fresh, setFresh] = useState(
    () => arriving !== null && !document.hidden,
  );
  if (fresh && arriving === null) setFresh(false);
  const time = at === undefined ? null : <MessageTime time={at} mine={mine} />;
  const count =
    unread === 0 || deleted ? null : (
      <UnreadCount
        count={unread}
        onOpen={() => {
          onReaders(message.id);
        }}
      />
    );
  let state: ReactNode = null;
  if (refused !== undefined) {
    state = (
      <NotSent
        problem={t("people.notSent.why")}
        online={unsent.online}
        onRetry={() => {
          unsent.retry(refused);
        }}
      />
    );
  } else if (sending !== undefined) {
    state = end ? <Sending since={at ?? 0} /> : null;
  } else if (count !== null || edited || (end && time !== null)) {
    const mark = edited ? (
      <span className="px-1 text-xs text-muted-foreground">
        {t("people.edited")}
      </span>
    ) : null;
    state = (
      <>
        {mine ? count : null}
        {mine ? mark : null}
        {end ? time : null}
        {mine ? null : mark}
        {mine ? null : count}
      </>
    );
  }
  return (
    <MessageRow
      ref={fresh && arriving === "send" ? onSendMount : undefined}
      mine={mine}
      start={start}
      prompted={live !== undefined && live.steps.length > 0}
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
      state={state}
      note={
        refused !== undefined ? (
          <SendProblem text={t("people.notSent.why")} />
        ) : change !== undefined ? (
          <PendingChange
            change={change}
            busy={busy}
            onSettle={changing.settle}
          />
        ) : status === "active" && question !== undefined ? (
          waits.map((item) => (
            <Waiting
              key={item.id}
              local={local}
              run={run}
              busy={busy}
              message={item}
              question={item.reply_to === null ? item : question}
            />
          ))
        ) : null
      }
      reactions={
        sending === undefined && live === undefined && !deleted ? (
          <ReactionChips
            id={message.id}
            reactions={message.reactions}
            reacting={reacting}
            namesOf={(by) => reactedNames(by, local.me, members)}
            counts={direct ? !oneToOne : activeMembers(members).length > 2}
            mine={mine}
          />
        ) : undefined
      }
      barOf={live === undefined && !deleted ? () => barOf(target) : undefined}
      onSwipe={
        onReply === undefined ||
        sending !== undefined ||
        live !== undefined ||
        deleted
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
          {live === undefined ? null : (
            <span className="sr-only"> · {t("chat.reply.writing")}</span>
          )}
        </Sender>
      ) : null}
      {question !== undefined &&
      message.reply_to !== null &&
      question.deleted !== true &&
      !adjacent ? (
        <Button
          variant="ghost"
          size="sm"
          data-slot="question"
          className="
            max-w-full min-w-0 justify-start rounded-lg bg-surface-raised px-2
            py-1 text-sm font-normal text-muted-foreground
          "
          onClick={() => {
            onOpen(question.id);
          }}
        >
          <span className="truncate">
            {tx("people.post.asked", {
              who: (
                <Speaker
                  local={local}
                  author={question.author}
                  bot={question.via_bot}
                  botId={question.author_bot}
                />
              ),
            })}{" "}
            <PlainText text={quoteText(wording(question))} strict />
          </span>
        </Button>
      ) : null}
      {wordless && quote !== undefined ? (
        <div data-slot="bubble" className={cn(bubble(mine, false))}>
          <BubbleQuote>{quote}</BubbleQuote>
        </div>
      ) : null}
      {shows === undefined || shows.images === 0 ? null : (
        <ImageGallery
          engine={shows.source}
          cursor={shows.cursor}
          count={shows.images}
          previews={uploaded?.images}
          linked={linked && wordless}
          onRetry={onFetch}
          onQuickActions={openActions}
        />
      )}
      {shows === undefined || shows.files.length === 0 ? null : (
        <MessageFiles
          engine={shows.source}
          cursor={shows.cursor}
          count={shows.files.length}
          sent={uploaded?.files}
          listed={shows.files}
          mine={mine}
          linked={linked && wordless && shows.images === 0}
          onRetry={onFetch}
          onQuickActions={openActions}
        />
      )}
      {wordless && shows === undefined ? (
        <p className={cn(bubble(mine, end), "text-muted-foreground")}>
          {wording(message)}
        </p>
      ) : null}
      {deleted ? (
        <p
          tabIndex={sought ? -1 : undefined}
          className={cn(bubble(mine, end), "text-muted-foreground")}
        >
          {t("chat.reply.gone")}
        </p>
      ) : wordless ? null : botReply ? (
        // The same one from its dots to the post, which flows on from what
        // showed of it.
        <ReplyWords
          text={text}
          streaming={live !== undefined}
          paced
          fresh={live !== undefined}
          end={end}
          participants={mentionable}
          allMentions={local.local === true}
          foreign
          quote={quote}
          linked={linked}
          onQuickActions={(event) => {
            if (live === undefined) onActions(event, target);
          }}
        />
      ) : (
        <MessageText
          text={text}
          participants={mentionable}
          allMentions={local.local === true}
          foreign={!mine}
          quote={quote}
          linked={linked}
          onQuickActions={(event) => {
            onActions(event, target);
          }}
          className={cn(bubble(mine, end), outlined && "message-editor")}
        />
      )}
    </MessageRow>
  );
});

const NO_KEYS: ReadonlySet<string> = new Set();
const NO_SHOTS: ComponentProps<typeof ToolCallGroup>["shots"] = new Map();

/**
 * What the user's own bot does for an answer it writes, as in the bot's own
 * chat. It goes once the answer is posted: nobody keeps it, and the others in
 * the room are never told.
 */
const LiveWork = memo(function LiveWork({
  steps,
  bot,
}: {
  readonly steps: readonly LiveStep[];
  readonly bot: string;
}) {
  useLocale();
  const [fresh] = useState(() => !document.hidden);
  return (
    <ActivityRow data-slot="tool-calls" above={false} below={false} opens>
      <Arrival arriving={fresh} effect="fade">
        <ToolCallGroup
          tools={steps.map(({ call, tool, status }) => ({
            type: "tool",
            key: String(call),
            botId: 0n,
            action: tool,
            outcome:
              status === "running"
                ? null
                : {
                    kind: status === "ok" ? "result" : "error",
                    text: status === "ok" ? "ok" : "",
                    actorId: 0n,
                    channel: false,
                  },
            settled: false,
            interrupted: null,
            unclear: false,
          }))}
          clipped={NO_KEYS}
          shots={NO_SHOTS}
          arrives={() => !document.hidden}
          bot={bot}
          below={false}
        />
      </Arrival>
    </ActivityRow>
  );
});

const NO_POSTS: KnownPosts = new Map();

/** Of a room whose posts are all here. */
const NO_HISTORY: ChatHistoryWindow = {
  events: [],
  older: false,
  olderCursor: null,
  newer: false,
  loading: null,
  failed: null,
  full: true,
  loadOlder: () => undefined,
  loadNewer: () => undefined,
  jumpToLatest: () => undefined,
  revision: 0n,
};

/** The room without what is in its log, for what its rows show of it. */
function withoutPosts(local: Local): Local {
  const { me, bot_id, revision, room } = local;
  return {
    me,
    bot_id,
    revision: local.log === undefined ? revision : 0,
    room: { ...room, messages: [] },
    ...(local.local === undefined ? {} : { local: local.local }),
    ...(local.log === undefined ? {} : { chat: local.log.session }),
  };
}

/** Whether what the bot did for it stands above the answer it writes. */
function worked(
  row: LogRow,
): row is RoomRow & { readonly live: NonNullable<RoomRow["live"]> } {
  return !isLine(row) && row.live !== undefined && row.live.steps.length > 0;
}

/** The posts of a room, on the log every chat has (useMessageLog). */
function RoomLog({
  local,
  sent,
  jump: { asked, goal, onOpen },
  loaded,
  stream,
  onCopy,
  edited,
  ...rest
}: Omit<PostContext, "local"> & {
  /** The post in the message field, by its ID. */
  readonly edited: string | undefined;
  /** With its posts. */
  readonly local: Local;
  readonly sent: readonly Sent[];
  /** The post a link asks for. */
  readonly jump: Jump;
  /** Only the part of its log that is loaded. */
  readonly loaded: RoomLogWindow | undefined;
  readonly stream: RoomStream | undefined;
  /** Copies a text, as its Quick actions do. */
  readonly onCopy: (text: string) => void;
}) {
  const { id, status, direct } = local.room;
  const { history = NO_HISTORY, known = NO_POSTS, places } = loaded ?? {};
  const { older, newer } = history;
  const now = useLiveRoom(stream, id);
  const [keptRows] = useState(() => ({
    list: new KeptList<LogRow>((row) => row.id),
    room: new Kept<Local>(),
  }));
  const posts = useMemo(
    () =>
      keptRows.list.of(
        roomRows(local, sent, {
          older,
          newer,
          known,
          ...(places === undefined ? {} : { places }),
        }),
      ),
    [keptRows, local, sent, older, newer, known, places],
  );
  const answers = useMemo(
    () => (newer ? [] : liveRows(local, now.answers, posts)),
    [local, now.answers, newer, posts],
  );
  const rows = useMemo<readonly LogRow[]>(() => {
    if (answers.length === 0) return posts;
    // An answer that is being written says itself what the chat waits for.
    const written = new Set(answers.map(({ live }) => live?.question));
    return [
      ...posts.map((row) =>
        isLine(row) || !row.waits.some(({ id }) => written.has(id))
          ? row
          : { ...row, waits: row.waits.filter(({ id }) => !written.has(id)) },
      ),
      ...answers,
    ];
  }, [posts, answers]);
  const room = useMemo(
    () => keptRows.room.of(withoutPosts(local)),
    [keptRows, local],
  );
  const context: PostContext = { ...rest, local: room };
  // A phone keeps the room mounted behind the chat list.
  const wide = useWide();
  const listOpen = useRouteParam("chat") === "list";
  const settings = useRouteParam("settings");
  const visible = (wide || !listOpen) && settings === null;
  const reply = useMemo(
    () =>
      local.room.messages.findLast(
        (message) =>
          message.via_bot &&
          message.kind === "reply" &&
          message.deleted !== true &&
          !isSilent(message),
      ),
    [local],
  );
  useWorkspaceShortcut(
    "copyReply",
    visible && reply !== undefined
      ? () => {
          onCopy(withChatTitles(reply.text));
        }
      : null,
  );
  // The first ones are just there; the others come in.
  const [opened] = useState(rows.length);
  const [last] = useState(local.log?.last ?? 0);

  // The goal gone to, once its post is no longer marked.
  const [seen, setSeen] = useState<string | null>(null);
  if (goal === null && seen !== null) setSeen(null);
  const found =
    asked === null
      ? undefined
      : rows.find((row) =>
          isLine(row)
            ? row.id === asked
            : row.posts.some((post) => isAsked(post, asked)),
        );
  const marked = found !== undefined && goal !== seen;
  /** How it stands with a post not found yet; null with nothing to say. */
  const seeking =
    asked === null || found !== undefined || goal === seen
      ? null
      : known.get(asked) === null
        ? "missing"
        : (history.seeking ?? null);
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
        shown.flatMap((row) => [
          ...(row.day === undefined ? [] : [dayKey(row.id)]),
          ...(worked(row) ? [`work:${row.id}`] : []),
          row.id,
        ]),
      ),
    [kept, shown],
  );
  const blank = rows.length === 0;
  const { pages, stalled, step, retry } = useLogPages({
    history,
    joining: earlier,
    waiting: seeking === "loading",
  });
  const log = useMessageLog({
    chat: id,
    keys,
    blank,
    pin: !blank,
    goal,
    linkedKey: marked ? found.id : null,
    writing: answers.length > 0,
    glides: true,
    joining: earlier,
    showEarlier,
    pages: loaded === undefined ? undefined : pages,
  });
  const { onSendMount, short, away } = log;
  const skipped = rows.length - shown.length;
  const loading = blank && (older || history.loading !== null);
  const unreadOf = (row: LogRow | undefined): number => {
    const post = isLine(row) ? undefined : row?.posts.at(-1);
    return post === undefined
      ? 0
      : (readersOf(local, now.reads, post)?.unread.length ?? 0);
  };
  const cameIn = (row: RoomRow, index: number, own: Sent | undefined) => {
    const [{ seq, author, via_bot: bot }] = row.posts;
    if (
      !visible ||
      (local.log === undefined
        ? skipped + index < opened
        : newer || (seq !== undefined && seq <= last))
    )
      return null;
    // One that waits since before is just there.
    if (own !== undefined) return own.atMs === 0 ? null : "send";
    return author === local.me && !bot ? "rise" : "fade";
  };
  const button = (direction: "older" | "newer") => (
    <Button
      variant="ghost"
      size="sm"
      className={cn(
        "pointer-events-auto shrink-0 self-center rounded-full",
        // Over a short log, not in it, so below the header by itself.
        direction === "older" &&
          short &&
          `
            lg:mt-12
            chat-narrow:mt-20
          `,
      )}
      disabled={history.loading !== null}
      onClick={() => {
        log.release();
        step(direction);
        log.focus();
      }}
    >
      {t(
        direction === "older" ? "chat.log.earlier.load" : "chat.log.newer.load",
      )}
    </Button>
  );
  const above =
    older &&
    (short ? history.full || newer : stalled) &&
    history.failed !== "older" &&
    seeking === null
      ? button("older")
      : null;
  return (
    <LogArea>
      {short ? above : null}
      <MessageLog
        log={log}
        label={t(direct ? "people.chat.log" : "people.room.log")}
        busy={loading || seeking === "loading"}
        older={older}
        runway={
          history.loading === "older" ? (
            <span aria-hidden="true" className="text-xs text-muted-foreground">
              {t("common.loading")}
            </span>
          ) : (
            above
          )
        }
        blank={blank}
        empty={status === "active" && !loading ? <EmptyLog /> : null}
      >
        {shown.map((row, index) => {
          if (isLine(row)) {
            return (
              <Fragment key={row.id}>
                {row.day === undefined ? null : <DayDivider time={row.day} />}
                <RoomNote
                  line={row.line}
                  me={local.me}
                  members={room.room.members}
                  linked={marked && row === found}
                />
              </Fragment>
            );
          }
          const own = sent.find(({ key }) => key === row.id);
          const [{ id: post }] = row.posts;
          const unread = unreadOf(row);
          return (
            <Fragment key={row.id}>
              {row.day === undefined ? null : <DayDivider time={row.day} />}
              {worked(row) ? (
                <LiveWork
                  steps={row.live.steps}
                  bot={roomBotLabel(
                    room.room.members,
                    row.live.author,
                    row.posts[0].author_bot,
                  )}
                />
              ) : null}
              <Post
                {...context}
                row={row}
                // The room's own post has an ID of its own.
                sending={own?.key === post ? own : undefined}
                uploaded={own?.uploaded}
                // As with its time, the last of a run speaks for the others
                // that as many have read.
                unread={
                  row.end || unread !== unreadOf(shown[index + 1]) ? unread : 0
                }
                arriving={cameIn(row, index, own)}
                sought={row === found}
                linked={marked && row === found}
                outlined={edited === post}
                onOpen={onOpen}
                onSendMount={onSendMount}
              />
            </Fragment>
          );
        })}
      </MessageLog>
      {loading ? <MessageSkeleton named={direct !== true} /> : null}
      <LogEdges />
      <p role="status" className="sr-only">
        {seeking === "loading"
          ? t("chat.log.linked.opening")
          : history.loading === "older"
            ? t("chat.log.earlier.loading")
            : history.loading === "newer"
              ? t("chat.log.newer.loading")
              : null}
      </p>
      {!loading && (history.loading !== null || seeking === "loading") ? (
        <div
          aria-hidden="true"
          className={cn(
            "absolute inset-x-0 z-sticky progress-strip text-primary",
            history.loading === "newer" ? "bottom-0" : "top-0",
          )}
        />
      ) : null}
      {history.failed === "older" ||
      seeking === "failed" ||
      seeking === "missing" ? (
        <div
          className="
            pointer-events-none absolute inset-x-0 top-16 z-sticky flex
            flex-wrap justify-center gap-2 px-4
            chat-narrow:top-24
          "
        >
          {seeking === "failed" || seeking === "missing" ? (
            <LogNotice
              text={t(
                seeking === "failed"
                  ? "chat.log.linked.failed"
                  : "chat.log.linked.missing",
              )}
            >
              <span className="flex">
                {seeking === "failed" ? (
                  <Button
                    variant="ghost"
                    size="sm"
                    className="rounded-full"
                    aria-label={t("chat.log.linked.retry")}
                    onClick={() => {
                      history.retryTarget?.();
                      log.focus();
                    }}
                  >
                    {t("chat.retry")}
                  </Button>
                ) : null}
                <Button
                  variant="ghost"
                  size="sm"
                  className="rounded-full"
                  onClick={() => {
                    log.giveUp();
                    setSeen(goal);
                    log.focus();
                  }}
                >
                  {t("chat.log.dismiss")}
                </Button>
              </span>
            </LogNotice>
          ) : null}
          {history.failed === "older" ? (
            <LoadFailed
              what="earlier"
              onRetry={() => {
                retry("older");
              }}
            />
          ) : null}
        </div>
      ) : null}
      {away || newer || history.failed === "newer" ? (
        <LogFoot short={short}>
          {history.failed === "newer" ? (
            <LoadFailed
              what="newer"
              onRetry={() => {
                retry("newer");
              }}
            />
          ) : short && newer ? (
            button("newer")
          ) : null}
          {away || newer ? (
            <JumpToLatest
              log={log}
              arriving={visible}
              onJump={stream?.onLatest}
            />
          ) : null}
        </LogFoot>
      ) : null}
    </LogArea>
  );
}

const NEVER = () => () => undefined;

/** What goes on in the room; the same object until that changes. */
function useLiveRoom(stream: RoomStream | undefined, room: string): RoomNow {
  return useSyncExternalStore(stream?.live.subscribe ?? NEVER, () =>
    stream === undefined ? QUIET : stream.live.of(room),
  );
}

/** Who is typing. Its line is always there, so nothing moves. */
function TypingLine({
  local: { me, room },
  stream,
}: {
  readonly local: Local;
  readonly stream: RoomStream;
}) {
  useLocale();
  const { typing } = useLiveRoom(stream, room.id);
  const names = activeMembers(room.members)
    .filter(({ id }) => id !== me && typing.includes(id))
    .map((member) => label(memberLabel(member, room.members)));
  return (
    <p
      role="status"
      className="
        mx-auto h-5 w-full thread-width shrink-0 truncate px-1 text-xs
        text-muted-foreground
      "
    >
      {names.length === 0
        ? null
        : names.length > 2
          ? t("people.typing.several")
          : t("people.typing", { count: names.length, names: andList(names) })}
    </p>
  );
}

/** Accessible names and options are strings, not React nodes. */
function label(name: string) {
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

interface MessagesProps extends Controls {
  readonly target: string | null;
  readonly peers: SharedThread["authors"];
  readonly drafts: RoomDrafts;
  /** Under a chat that is archived, in place of why it takes no message. */
  readonly archived?: ReactNode;
}

/** The posts of a room that came with it. */
function HeldMessages(props: MessagesProps) {
  return <Messages {...props} jump={useJump(props.target)} />;
}

/** The posts of a room as they are loaded from the log. */
function LoggedMessages({
  session,
  stream,
  ...props
}: MessagesProps & {
  readonly session: number;
  readonly stream: RoomStream;
}) {
  const { local: head, drafts, target } = props;
  const { cursor, live, visits } = stream;
  const room = head.room.id;
  const draft = useSyncExternalStore(
    drafts.subscribe,
    () => drafts.get(room)?.quote,
  );
  const jump = useJump(cursor === null ? target : cursorKey(cursor), visits);
  const { onOpen, ...loaded } = useRoomLog(
    head,
    BigInt(session),
    stream,
    jump,
    draft,
  );
  const { latest } = loaded;
  // Whoever just posted types no more, and an answer posted is written.
  const told = useRef(0);
  useEffect(() => {
    for (const {
      seq = 0,
      author,
      via_bot: bot,
      reply_to: question,
    } of latest) {
      if (seq <= told.current) continue;
      told.current = seq;
      if (!bot) live.posted(room, author);
      else if (question !== null) live.posted(room, author, question);
    }
  }, [latest, live, room]);
  return (
    <Messages
      {...props}
      local={loaded.local}
      jump={{ ...jump, onOpen }}
      loaded={loaded}
      stream={stream}
    />
  );
}

const NO_LATEST: readonly Message[] = [];

function Messages({
  local,
  run: post,
  busy,
  jump,
  peers,
  drafts,
  archived,
  loaded,
  stream,
}: Omit<MessagesProps, "target"> & {
  readonly jump: Jump;
  readonly loaded?: RoomLogWindow;
  readonly stream?: RoomStream;
}) {
  const { id, direct, status } = local.room;
  // The rows keep one that does as the latest, without rendering for it.
  const latestRun = useRef(post);
  useLayoutEffect(() => {
    latestRun.current = post;
  });
  const run = useCallback<Controls["run"]>(
    (action) => latestRun.current(action),
    [],
  );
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
  const drop = useChatDrop(field);
  const engine = stream?.engine;
  const { key, log } = engine ?? {};
  const source = useMemo(
    () =>
      key === undefined
        ? undefined
        : { key, ...(log === undefined ? {} : { log }) },
    [key, log],
  );
  const [brief, setBrief] = useState<Brief | null>(null);
  const posted = useRef(0);
  const [outbox, setOutbox] = useState<readonly Sent[]>([]);
  const latest = loaded?.latest ?? NO_LATEST;
  const sent = useMemo(
    () => outgoing(local, outbox, latest),
    [local, outbox, latest],
  );
  // What became of each is found out once: the log moves on.
  const learned = outbox.map((entry) => {
    const next = sent.find(({ key }) => key === entry.key);
    return next === undefined ||
      (next.post === entry.post && next.pending?.id === entry.pending?.id)
      ? entry
      : next;
  });
  if (learned.some((entry, at) => entry !== outbox[at])) setOutbox(learned);
  async function publish(action: SendAction, uploaded?: Attachments) {
    posted.current += 1;
    const entry = {
      id: pendingId(posted.current),
      ...(uploaded === undefined ? {} : { uploaded }),
      key: `sent:${String(posted.current)}`,
      action,
      after:
        local.log === undefined
          ? local.room.messages.length
          : Math.max(local.log.last, latest.at(-1)?.seq ?? 0),
      atMs: Date.now(),
    };
    setOutbox((current) => [...current, entry]);
    try {
      await run(action);
      if (uploaded !== undefined) spend(uploaded);
    } catch (error) {
      setOutbox((current) =>
        current.filter((other) => other.key !== entry.key),
      );
      throw error;
    }
  }
  const chat = local.log?.session;
  const unsent = useMemo<Unsent>(() => {
    const act = (op: "resend" | "discard", { key, pending }: Sent) => {
      if (pending === undefined) return;
      // The room shell reports failures.
      run({ op, room: id, id: pending.id }).then(
        () => {
          if (op === "discard")
            setOutbox((now) => now.filter((entry) => entry.key !== key));
        },
        () => undefined,
      );
    };
    return {
      online: !busy,
      retry: (entry) => {
        act("resend", entry);
      },
      edit: (entry) => {
        // Never over what is written meanwhile.
        if ((drafts.get(id)?.text ?? "") !== "") return;
        if (entry.uploaded !== undefined && chat !== undefined)
          drafts.attachments.restore(BigInt(chat), entry.uploaded);
        drafts.set(id, {
          text: withChosenChats(entry.action.text),
          bots: undefined,
          quote: entry.action.quote,
        });
        act("discard", entry);
        field.current?.focus();
      },
      discard: (entry) => {
        act("discard", entry);
      },
    };
  }, [busy, chat, drafts, id, run]);
  const [reading, setReading] = useState<string | null>(null);
  /** What is being done with a post, by its ID. */
  const [doing, setDoing] = useState<{
    readonly what: "edit" | "delete" | "who";
    readonly post: string;
  } | null>(null);
  const done = () => {
    setDoing(null);
  };
  const chosen =
    doing === null
      ? undefined
      : local.room.messages.find(({ id }) => id === doing.post);
  // Deleted meanwhile, or of a part of the log that is not loaded any more.
  if (doing !== null && (chosen === undefined || chosen.deleted === true))
    setDoing(null);
  const editing =
    doing?.what === "edit" && status === "active" ? chosen : undefined;
  const waiting = local.log?.pending;
  const changing = useMemo<Changing>(
    () => ({
      pending: new Map(
        waiting?.flatMap((change) =>
          change.of === undefined ? [] : [[change.of, change]],
        ),
      ),
      settle: (op, change) => {
        run({ op, room: id, id: change }).catch(() => undefined);
      },
    }),
    [run, id, waiting],
  );
  // Only a public message answers a post, and only while one can be written.
  const writing = status === "active" && !brief && editing === undefined;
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
  const known = loaded?.known;
  const quotedOf = useCallback(
    (post: string) =>
      quotedPost(
        local,
        local.room.messages.find((message) => message.id === post) ??
          (known === undefined || known.has(post)
            ? (known?.get(post) ?? null)
            : "loading"),
        say,
      ),
    [local, known, say],
  );
  const mention = useCallback((bot: RoomParticipant) => {
    field.current?.mention(bot);
  }, []);
  // The posts as loaded, for what a row asks of one only once it is pressed.
  const pressed = useRef(local);
  useLayoutEffect(() => {
    pressed.current = local;
  });
  const urlOf = useCallback(
    (key: string) => {
      const cursor = pressed.current.room.messages.find(
        (message) => message.id === key,
      )?.cursor;
      return chat === undefined || cursor === undefined
        ? null
        : messageUrl(BigInt(chat), cursor);
    },
    [chat],
  );
  const logged = chat !== undefined && direct !== true;
  const others = useCallback(
    ({ key }: MessageTarget): readonly MessageAction[] => {
      if (key === undefined) return [];
      const { current: room } = pressed;
      const post = room.room.messages.find((message) => message.id === key);
      const refusal = editsBlocked(room, say);
      const blocked = refusal ?? undefined;
      const act = (what: "edit" | "delete" | "who") => () => {
        setDoing({ what, post: key });
      };
      const changes = post !== undefined && refusal !== undefined;
      return [
        ...(post?.reactions === undefined
          ? []
          : [
              {
                id: "who",
                label: say("people.react.who"),
                icon: Users,
                run: act("who"),
              },
            ]),
        ...(logged
          ? [
              {
                id: "readers",
                label: say("people.read.open"),
                icon: Eye,
                run: () => {
                  setReading(key);
                },
              },
            ]
          : []),
        ...(changes && canEdit(room.me, post)
          ? [
              {
                id: "edit",
                label: say("people.edit"),
                icon: Pencil,
                blocked,
                run: act("edit"),
              },
            ]
          : []),
        ...(changes && canDelete(room.me, post)
          ? [
              {
                id: "delete",
                label: say("people.delete"),
                icon: Trash2,
                blocked,
                run: act("delete"),
              },
            ]
          : []),
      ];
    },
    [logged, say],
  );
  const reachable = useRef(engine?.status === "online");
  useLayoutEffect(() => {
    reachable.current = engine?.status === "online";
  });
  const onReact = stream?.onReact;
  const { me } = local;
  const reactable = onReact !== undefined && editsBlocked(local) !== undefined;
  const reactions = useMemo<ReactionSource>(
    () => ({
      me,
      open: reactable,
      of: (key) => {
        const post = pressed.current.room.messages.find(
          (message) => message.id === key,
        );
        return post === undefined || post.deleted === true
          ? null
          : (post.reactions ?? []);
      },
      blocked: () =>
        editsBlocked(pressed.current, say) ??
        (reachable.current ? null : say("chat.react.offline")),
      limit: () =>
        pressed.current.log?.can.has("reactions") === true
          ? undefined
          : { only: OLD_REACTIONS, why: say("people.react.older") },
      send: async (key, emoji, on) => {
        await onReact?.(key, emoji, on);
      },
      explain: (error) =>
        say(
          problem(error, {
            op: "react",
            room: id,
            post: "",
            emoji: "",
            on: true,
          }),
        ),
    }),
    [me, reactable, onReact, id, say],
  );
  const {
    open: onActions,
    barOf,
    copy,
    reacting,
    overlays,
  } = useMessageActions({ onReply, urlOf, reactions, others });
  const timeline = (
    <>
      <RoomLog
        local={local}
        peers={peers}
        busy={busy}
        run={run}
        jump={jump}
        loaded={loaded}
        stream={stream}
        sent={sent}
        unsent={unsent}
        changing={changing}
        reacting={reacting}
        edited={editing?.id}
        source={source}
        onFetch={stream?.onFetch}
        onReaders={setReading}
        onCopy={copy}
        onActions={onActions}
        barOf={barOf}
        onReply={onReply}
        onMention={writing && !soleBot ? mention : null}
      />
      {reading === null || stream === undefined ? null : (
        <Readership
          local={local}
          stream={stream}
          post={reading}
          peers={peers}
          onClose={() => {
            setReading(null);
          }}
        />
      )}
      {chosen === undefined ? null : doing?.what === "delete" ? (
        <DeletePost
          busy={busy}
          onDelete={() => run({ op: "delete", room: id, post: chosen.id })}
          onClose={done}
        />
      ) : doing?.what === "who" ? (
        <ReactedBy
          post={chosen}
          me={local.me}
          members={local.room.members}
          onClose={done}
        />
      ) : null}
      {overlays}
    </>
  );
  if (status !== "active") {
    if (brief) setBrief(null);
    // As below, or the log would start anew when the chat ends.
    return (
      <div className="contents">
        {timeline}
        {archived ?? (
          <p
            role="status"
            className="
              pt-3 safe-bottom text-center text-sm text-muted-foreground
            "
          >
            {t(direct ? "people.chat.closed" : "people.room.closed")}
          </p>
        )}
      </div>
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
  // A friend with a bot here does not see this chat, so nobody is told.
  const live = !direct && local.log?.can.has("live") === true;
  const blocked = filesBlocked(local);

  return (
    <div className="contents" {...drop.bind}>
      {timeline}
      {drop.over ? <DropOverlay /> : null}
      <FieldDock scrolls={brief !== null}>
        {live && stream !== undefined ? (
          <TypingLine local={local} stream={stream} />
        ) : null}
        {direct && local.log !== undefined ? (
          <p
            className="
              mx-auto w-full thread-width px-1 pb-2 text-xs wrap-anywhere
              text-muted-foreground
            "
          >
            {t("people.field.friendsBot")}
          </p>
        ) : null}
        {editing === undefined ? null : (
          <PostEditor
            key={editing.id}
            post={editing}
            chat={BigInt(chat ?? 0)}
            busy={busy}
            onCancel={() => {
              flushSync(done);
              field.current?.focus();
            }}
            onSave={(text) =>
              run({ op: "edit", room: id, post: editing.id, text })
            }
          />
        )}
        {/* Keep the unsent public draft for Cancel, never as a brief. */}
        <Activity mode={brief || editing !== undefined ? "hidden" : "visible"}>
          <RoomField
            ref={field}
            room={id}
            drafts={drafts}
            busy={busy || brief !== null || editing !== undefined}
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
            onTyping={live ? stream?.onTyping : undefined}
            attaching={
              engine === undefined ||
              chat === undefined ||
              blocked === undefined
                ? undefined
                : { engine, chat: BigInt(chat), blocked }
            }
            send={(text, targets, quote, uploaded) => {
              const more = {
                ...(quote === undefined ? {} : { quote }),
                ...(uploaded === undefined
                  ? {}
                  : {
                      image_ids: uploaded.imageIds,
                      file_ids: uploaded.fileIds,
                    }),
              };
              if (targets.length > 1) {
                return publish(
                  {
                    op: "send",
                    room: id,
                    text,
                    target: null,
                    via_bot: false,
                    ...more,
                    targets: targets.map(({ owner, bot }) =>
                      bot.id === undefined
                        ? { user: owner }
                        : { user: owner, bot_id: bot.id },
                    ),
                  },
                  uploaded,
                );
              }
              const to = soleBot ?? targets[0];
              return publish(
                {
                  op: "send",
                  room: id,
                  text,
                  target: to?.owner ?? null,
                  via_bot: false,
                  ...more,
                  ...(to?.bot.id === undefined
                    ? {}
                    : { target_bot: to.bot.id }),
                },
                uploaded,
              );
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
    </div>
  );
}

/** Who has read the post `post`, as it changes. */
function Readership({
  local,
  stream,
  post,
  peers,
  onClose,
}: {
  readonly local: Local;
  readonly stream: RoomStream;
  readonly post: string;
  readonly peers: SharedThread["authors"];
  readonly onClose: () => void;
}) {
  const { reads } = useLiveRoom(stream, local.room.id);
  const message = local.room.messages.find(({ id }) => id === post);
  const readers = message && readersOf(local, reads, message);
  return message === undefined || !readers ? null : (
    <ReadBy
      post={message}
      readers={readers}
      members={local.room.members}
      peers={peers}
      onClose={onClose}
    />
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
  archived,
  stream,
}: RoomProps & {
  readonly children?: ReactNode;
  readonly peers?: SharedThread["authors"];
  readonly panelLabel?: string | undefined;
  readonly message?: string | null;
  /** Unsent messages by room, kept above the chat for this page only. */
  readonly drafts?: RoomDrafts | undefined;
  /** What an archived chat, given as closed, has in place of the field. */
  readonly archived?: ReactNode;
  /** Where a room in the log has its posts from. */
  readonly stream?: RoomStream | undefined;
}) {
  const [ownDrafts] = useState(() => new RoomDrafts());
  const { id, status } = local.room;
  // A direct bot owner gets only the confirmed request in Inbox, never a chat.
  if (status === "open" || (local.room.direct && local.bot_id !== null))
    return null;
  const messages = {
    local,
    peers: local.local ? peers : undefined,
    busy,
    run,
    target: message,
    drafts: drafts ?? ownDrafts,
    archived,
  };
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
      {local.log === undefined || stream === undefined ? (
        <HeldMessages {...messages} />
      ) : (
        <LoggedMessages
          {...messages}
          session={local.log.session}
          stream={stream}
        />
      )}
    </div>
  );
}
