import { FoldVertical, MessagesSquare } from "lucide-react";
import {
  memo,
  use,
  useCallback,
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";

import { useChatAi, type AiView } from "../ai/ChatAi";
import type { ChatModels } from "../ai/ChatAiModel";
import {
  isPendingId,
  useLive,
  type Bot,
  type ChatEvent,
  type ChatRoom,
  type Engine,
  type PendingSend,
} from "../connection";
import { RequestError } from "../connection/http";
import { BotAvatar } from "../bots/BotAvatar";
import type { Mood } from "../bots/mood";
import { BotMenuContext, useBotMenu } from "../bots/useBotMenu";
import type { Item as InboxItem } from "../inbox/api";
import {
  botLabels,
  directLabel,
  displayLabels,
  ownTitle,
  shownTitle,
} from "../labels";
import { ChatAvatar } from "../roster/ChatAvatar";
import { archiveIndex } from "../roster/explorer";
import { useScreenshots, type Shot } from "../screen/shots";
import {
  messagePage,
  messageUrl,
  navigate,
  ProfileContext,
  useMessageCursor,
  useRouteParam,
  viewerPage,
} from "../shell/navigation";
import { useWide } from "../shell/useWide";
import { SecretRequest } from "../vault/SecretRequest";
import { listFormat, t, useLocale, useT, type PlainKey } from "../../i18n";
import {
  Button,
  cn,
  useParked,
  useWorkspaceShortcut,
  whileMarked,
  type MenuEvent,
} from "../../ui";
import { JobLogs } from "../jobs/JobLogs";
import { actorName } from "./actors";
import { settleArchive } from "./archive";
import { trackPaneSize } from "./paneSize";
import { ApprovalCard } from "./ApprovalCard";
import type { ApprovalEngine } from "./ApprovalFrame";
import { Arrival } from "./Arrival";
import { AnswerTo } from "./asking/AnswerText";
import { AskEntry } from "./asking/AskEntry";
import { AskGuide } from "./asking/AskGuide";
import { AskSummary } from "./asking/AskSummary";
import { AskingContext } from "./asking/cards";
import { FriendCard } from "./asking/FriendCard";
import { SubmitError } from "./asking/SubmitError";
import type { AskRequest, Submission } from "./asking/types";
import type { AskingView } from "./asking/useAsking";
import { ActivityLine, ActivityRow } from "./ActivityRow";
import { AutomationNote } from "./AutomationNote";
import { bubble } from "./bubble";
import { BotReply } from "./BotReply";
import { botWaitRows, type BotWaitNotes } from "./botWaitRows";
import { StatusLine as ToolStatusLine } from "./Disclosure";
import {
  ChatDetails,
  DetailList,
  DetailMember,
  useChatDetails,
} from "./ChatDetails";
import { ChatHeader, HeadingPill, LogEdges } from "./ChatHeader";
import { ListingDetails, useChatListing } from "./ChatListing";
import { Composer, type ComposerHandle } from "./Composer";
import { DropOverlay } from "./DropOverlay";
import { DayDivider } from "./DayDivider";
import {
  forksOf,
  isFresh,
  openFork,
  settleFork,
  sourceOf,
  type ForkLink,
  type ForkSource,
} from "./fork";
import { attachmentsOf } from "./attachments";
import { answering, ChatGuests } from "./guests";
import { ChatSchedules } from "../schedules/ChatSchedules";
import { WorkChips } from "../work/WorkChips";
import { dayBreaks, dayKey } from "./days";
import { JobNote } from "./JobNote";
import { Kept, KeptList } from "./kept";
import { Lane } from "./Lane";
import { DimContext, LogItem } from "./LogItem";
import { messageAt } from "./linked";
import { LoadFailed, LogNotice } from "./LogNotice";
import {
  addresseesOf,
  membersOf,
  participantsOf,
  readersOf,
  shownMentions,
  type Participant,
} from "./mention";
import {
  EmptyLog,
  JumpToLatest,
  LogArea,
  LogFoot,
  MessageLog,
} from "./MessageLog";
import { MessageEditor } from "./MessageEditor";
import { FieldDock } from "./MessageField";
import { MessageTime, type MessageBar } from "./MessageFoot";
import { MessageRow, Sender } from "./MessageRow";
import { MessageSkeleton } from "./MessageSkeleton";
import { MessageText, type MessageMenuEvent } from "./MessageText";
import { FaceContext, facesOf } from "./moods";
import { NoticeStack, type Place } from "./NoticeStack";
import { Outcome } from "./Outcome";
import { PictureNote } from "./PictureNote";
import { PlainText } from "./PlainText";
import { ReactionChips, type Reacting } from "./Reactions";
import { MAX_OWN_REACTIONS, type Reaction } from "./reactionState";
import { repliesOf } from "./replies";
import { Reply } from "./Reply";
import { ReplyQuote } from "./ReplyQuote";
import { RowAvatar, WithBotMenu } from "./RowAvatar";
import type { ChatHistories } from "./histories";
import { ImageGallery } from "./ImageGallery";
import {
  GroupLeads,
  isActivity,
  RowGroups,
  rowsOf,
  type RowView,
} from "./rows";
import { Seen } from "./seen";
import { NotSent, Sending, SendProblem } from "./SendState";
import { sentEvents } from "./sentEvents";
import {
  ForkCount,
  ForkDivider,
  GoneDivider,
  RewindConfirm,
  RewoundNotice,
} from "./TakeBackParts";
import { lastRewind, takenBack } from "./takenBack";
import {
  activityOf,
  openReplies,
  Timeline,
  type Activity,
  type Item,
  type Notice,
} from "./timeline";
import { ToolCallGroup } from "./ToolCall";
import { handoffText, providerNames } from "./text";
import { useBotWaits } from "./useBotWaits";
import { useChatHistory } from "./useChatHistory";
import { useChatMenu } from "./useChatMenu";
import { useChatDrop } from "./useFileDrop";
import { useLatestRows } from "./useLatestRows";
import { useLogPages } from "./useLogPages";
import { askKey, useMessageLog } from "./useMessageLog";
import {
  useMessageActions,
  type Branching,
  type MessageTarget,
} from "./useMessageActions";
import type { ReactionSource } from "./useReacting";
import { useMoods } from "./useMoods";
import { useQuotes } from "./useQuotes";
import { useTakeBack } from "./useTakeBack";
import { UserMessage } from "./UserMessage";

/**
 * The header's status line while the bot is busy: a quiet label beside a dot
 * in the state color. An idle bot shows none.
 */
interface ActivityState {
  readonly label: string;
  readonly dot: string;
}

const activityStates: Readonly<
  Record<
    Exclude<Activity, "idle">,
    ActivityState & { readonly label: PlainKey }
  >
> = {
  replying: { label: "chat.activity.replying", dot: "bg-thinking" },
  running: { label: "chat.activity.running", dot: "bg-working" },
  waiting: { label: "chat.activity.approval", dot: "bg-waiting" },
};
const andList = listFormat();

const NONE_CLIPPED: ReadonlySet<string> = new Set();
const NO_SHOTS: ReadonlyMap<string, Shot> = new Map();
const NO_FACES: ReadonlyMap<string, Mood> = new Map();
const NONE_SENT: readonly PendingSend[] = [];
const NONE_GIVEN: ReadonlyMap<string, readonly Reaction[]> = new Map();
const NO_FORKS: ReadonlyMap<string, readonly ForkLink[]> = new Map();
/** Stands for the end of what a fork has from its source among the keys. */
const FORKED = "forked";
const GOES = "goes";

/** The message a link asked for, or none, as this chat last opened it. */
interface Visit {
  readonly sessionId: bigint;
  /** What the message goes by; null when the chat is open without one. */
  readonly cursor: bigint | null;
  /** The chat was already in view, and stays so until the message shows. */
  readonly opened: boolean;
  /** `done` once the message is no longer marked, or was given up on. */
  readonly stage: "seeking" | "found" | "done";
  /** How often a quote led to it again since. */
  readonly again: number;
}

/**
 * Closes every group of tool calls in `entries`, and the calls opened in them.
 * Each group hears of it from its element, as when the user closes it.
 */
function foldToolCalls(entries: Element | null) {
  const opened =
    entries?.querySelectorAll<HTMLDetailsElement>(
      '[data-slot="tool-calls"] details[open]',
    ) ?? [];
  for (const details of opened) {
    details.open = false;
  }
}

/**
 * Whether a notice shows the bot that sent it, as a tool call does: where
 * several may speak, or for a guest. One that came in is of no bot here.
 */
function signed(
  { direction, by }: Notice,
  { group, speaker, bot }: Pick<LogProps, "group" | "speaker" | "bot">,
): boolean {
  return direction === "out" && (group || speaker(by) !== bot);
}

/** The bot that `item` is a message or step of; null for any other item. */
function botOf(
  item: Item | undefined,
  chat: Pick<LogProps, "group" | "speaker" | "bot">,
): bigint | null {
  switch (item?.type) {
    case "reply":
    case "tool":
    case "images":
    case "picture":
      return item.botId;
    case "notice":
      return signed(item, chat) ? item.by : null;
    default:
      return null;
  }
}

/**
 * Whether two items speak for one author; consecutive messages of one form a
 * group. A device's messages to another bot start a group of their own. A card
 * speaks for no one.
 */
function sameAuthor(
  item: Item,
  other: Item | undefined,
  chat: Pick<LogProps, "group" | "speaker" | "bot">,
): boolean {
  switch (item.type) {
    case "import_user":
    case "import_assistant":
      return other?.type === item.type;
    case "user":
      return (
        other?.type === "user" &&
        other.actorId === item.actorId &&
        other.botId === item.botId
      );
    default: {
      const by = botOf(item, chat);
      return by !== null && botOf(other, chat) === by;
    }
  }
}

/** Whether an item is a message, not a step or a card. */
function isMessage({ type }: Item): boolean {
  return (
    type === "user" ||
    type === "reply" ||
    type === "images" ||
    type === "import_user" ||
    type === "import_assistant"
  );
}

/** When a message or note was logged, or its words ended; 0 for unknown. */
function timeOf(item: Item): number {
  return item.type === "reply"
    ? item.endedAtMs
    : "createdAtMs" in item
      ? item.createdAtMs
      : 0;
}

/** Whether a message with images or files has a caption to show. */
function worded({ text }: { readonly text: string }): boolean {
  return text.trim() !== "";
}

/**
 * A short greeting in an empty chat, replayed for each: the group's first
 * bots, lead first, wave in turn; a direct chat's bot is typing a hello.
 */
function Greeting({
  bot,
  participants,
}: {
  readonly bot: Bot;
  readonly participants: readonly Participant[] | undefined;
}) {
  return (
    <span
      data-slot="chat-greeting"
      aria-hidden="true"
      className="relative flex"
    >
      {participants === undefined ? (
        <>
          <BotAvatar name={bot.name} botId={bot.id} size="lg" />
          <span
            className="
              absolute -top-3 -right-5 flex gap-1 rounded-full rounded-bl-sm
              bg-bubble-other px-2 py-2 shadow-sm
            "
          >
            {[0, 1, 2].map((dot) => (
              <span
                key={dot}
                className="
                  h-1 w-1 chat-greeting rounded-full bg-muted-foreground
                "
              />
            ))}
          </span>
        </>
      ) : (
        <span className="flex gap-2">
          {participants.slice(0, 3).map((participant) => (
            <span key={participant.id} className="flex chat-greeting">
              <BotAvatar
                name={participant.name || t("chat.bot.unknown")}
                botId={participant.id}
                size="lg"
              />
            </span>
          ))}
        </span>
      )}
    </span>
  );
}

function StatusLine({ status }: { readonly status: ActivityState }) {
  return (
    <span
      className="
        flex max-w-full shrink-0 items-center gap-2
        max-lg:gap-1
      "
    >
      <span
        aria-hidden="true"
        className={cn("h-2 w-2 shrink-0 rounded-full", status.dot)}
      />
      <span
        className="
          header-label truncate
          chat-narrow:sr-only
        "
      >
        {status.label}
      </span>
    </span>
  );
}

function GroupParticipants({
  participants,
  status,
}: {
  readonly participants: readonly Participant[];
  readonly status: ActivityState | null;
}) {
  const { open, menu } = useBotMenu();
  return (
    <DetailList
      title={t("chat.details.participants")}
      label={t("chat.details.participants")}
      footer={
        status ? (
          <p className="flex items-center gap-2">
            <span
              aria-hidden="true"
              className={cn("h-2 w-2 shrink-0 rounded-full", status.dot)}
            />
            <bdi>
              <PlainText text={status.label} strict />
            </bdi>
          </p>
        ) : null
      }
    >
      {participants.map(({ id, name, label }, index) => (
        <DetailMember
          key={id}
          avatar={
            <BotAvatar
              name={name || t("chat.bot.unknown")}
              botId={id}
              size="lg"
            />
          }
          name={label}
          badge={index === 0 ? t("chat.details.lead") : null}
          onMenu={
            // One that was deleted has no name.
            name === ""
              ? undefined
              : (event) => {
                  open(event, id);
                }
          }
        />
      ))}
      {menu}
    </DetailList>
  );
}

/** What the user can do about a message that was not sent. */
interface Resending {
  readonly online: boolean;
  readonly retry: (sent: PendingSend) => void;
  /** Puts it back in the message field. */
  readonly edit: (sent: PendingSend) => void;
  readonly discard: (sent: PendingSend) => void;
}

function BotNotes({
  notes,
  engine,
  sessionId,
}: {
  readonly notes: BotWaitNotes;
  readonly engine: Pick<Engine, "key" | "log" | "botReply">;
  readonly sessionId: bigint;
}) {
  const t = useT();
  const names = Array.from(
    new Map(
      notes.waiting.map((wait) => [
        wait.target_bot_id,
        wait.target_bot_name ?? t("chat.bot.unknown"),
      ]),
    ).values(),
  );
  return (
    <>
      {names.length === 0 ? null : (
        <div data-slot="bot-waiting" role="status">
          <ToolStatusLine
            icon={
              <span
                aria-hidden="true"
                className="h-2 w-2 shrink-0 rounded-full bg-working"
              />
            }
          >
            {t("chat.activity.botWaiting", { names: andList(names) })}
          </ToolStatusLine>
        </div>
      )}
      {notes.replies.map((wait) => (
        <BotReply
          key={wait.job_id}
          engine={engine}
          sessionId={sessionId}
          wait={wait}
        />
      ))}
    </>
  );
}

/** What every row of the log gets, one object while none of it changes. */
interface LogProps {
  readonly bot: Bot;
  /**
   * The bot with this ID, the one asked or answering: `bot` itself, another
   * member of the group, or a guest.
   */
  readonly speaker: (botId: bigint) => Bot;
  /** What that bot is called, told apart from others of the same name. */
  readonly nameOf: (botId: bigint) => string;
  /** What each bot is called, told apart from others of the same name. */
  readonly labels: ReadonlyMap<number, string>;
  /** The user's chats, which notices link to; null while they load. */
  readonly places: ReadonlyMap<number, Place> | null;
  /**
   * A group chat: each message names the bot it is to or from. In a direct
   * chat only those to or from a guest do.
   */
  readonly group: boolean;
  /** The group's bots, which its bots' replies can mention; none direct. */
  readonly participants: readonly Participant[] | undefined;
  /** Whom the user's messages can mention, which then shows highlighted. */
  readonly mentionable: readonly Participant[];
  /** What each AI account is called, by its ID; without those not known. */
  readonly accounts: ReadonlyMap<number, string>;
  readonly engine: Pick<Engine, "deviceId" | "key" | "log" | "botReply">;
  /** Entries after this cursor arrived live; null while not online. */
  readonly cutoff: bigint | null;
  /** Entries after this cursor arrive in sight; null while none can. */
  readonly arrivals: bigint | null;
  /** Report only the mount of a fresh message from this device. */
  readonly onSendMount: (entry: HTMLLIElement | null) => void;
  /** The entries that arrived live, which do so once. */
  readonly seen: Seen;
  /**
   * Keys of the items whose end may lie past the loaded older messages: no
   * progress, no decision.
   */
  readonly clipped: ReadonlySet<string>;
  /** Opens the Quick actions of a message. */
  readonly onQuickActions: (
    event: MessageMenuEvent,
    target: MessageTarget,
  ) => void;
  /** The bar below it. */
  readonly barOf: (target: MessageTarget) => MessageBar;
  readonly reacting: Reacting;
  /** Has the draft answer it; undefined where the engine takes no answers. */
  readonly onReply: ((target: MessageTarget) => void) | undefined;
  /** Goes to the message at that cursor. */
  readonly onOpenQuote: (cursor: bigint) => void;
  /** The chat is archived: what is asked in it takes no answer. */
  readonly readOnly: boolean;
}

interface EntryProps
  extends LogProps, Omit<RowView, "key" | "day" | "dim" | "forked" | "goes"> {
  /** What an approval needs besides; null for any other item. */
  readonly approving: ApprovalEngine | null;
  /** The ways out for a message that was not sent; null for any other item. */
  readonly resending: Resending | null;
  /**
   * The screenshots this page has, by the key of their call or approval;
   * none for any other item.
   */
  readonly shots: ReadonlyMap<string, Shot>;
  /** The message a link just opened. */
  readonly linked: boolean;
  /** Its MessageEditor, while it is edited in its place. */
  readonly editor: ReactNode | undefined;
  /** It is edited in the message field. */
  readonly outlined: boolean;
}

/** One row of the log. */
const Entry = memo(function Entry({
  item,
  tools,
  notices,
  bot,
  speaker,
  nameOf,
  labels,
  places,
  group,
  participants,
  mentionable,
  accounts,
  engine,
  approving,
  pending,
  quoted,
  reactions,
  resending,
  start,
  end,
  last,
  prompted,
  above,
  below,
  cutoff,
  arrivals,
  onSendMount,
  seen,
  clipped,
  shots,
  linked,
  editor,
  outlined,
  forks,
  botWaits,
  onQuickActions,
  barOf,
  reacting,
  onReply,
  onOpenQuote,
  readOnly,
}: EntryProps) {
  useLocale();
  // What its leading mentions are read with; text to or from an import and a
  // bot's own words in a direct chat have none.
  const readers =
    item.type === "user"
      ? readersOf(item.text, item.botId, mentionable)
      : participants;
  const time = timeOf(item);
  const failed = pending?.state === "failed" ? resending : null;
  const targetOf = (text: string): MessageTarget => ({
    // One on its way has no cursor yet to answer or link to.
    ...(pending === undefined ? { key: item.key } : {}),
    text: shownMentions(text, readers),
    at: time === 0 ? undefined : time,
    unsent:
      failed === null || pending === undefined
        ? undefined
        : {
            edit: () => {
              failed.edit(pending);
            },
            discard: () => {
              failed.discard(pending);
            },
          },
  });
  const openActions = (event: MessageMenuEvent, text: string) => {
    onQuickActions(event, targetOf(text));
  };
  const branches = forks === undefined ? null : <ForkCount forks={forks} />;
  const turnNotes =
    botWaits === undefined ? null : (
      <BotNotes notes={botWaits} engine={engine} sessionId={bot.sessionId} />
    );
  const chips =
    pending === undefined ? (
      <ReactionChips
        id={item.key}
        reactions={reactions}
        reacting={reacting}
        namesOf={(by) =>
          by.map((actor) =>
            actor === reacting.me ? t("chat.reply.you") : bot.name,
          )
        }
        mine={item.type === "user" || item.type === "import_user"}
      />
    ) : null;
  const swipe = (text: string) =>
    onReply === undefined || pending !== undefined
      ? undefined
      : () => {
          onReply(targetOf(text));
        };
  const asking = use(AskingContext);
  // Paging may bring an entry back, and a background tab would play all it
  // missed at once: neither arrives.
  const arrives = (key: string) =>
    arrivals !== null &&
    BigInt(key) > arrivals &&
    !seen.has(key) &&
    document.visibilityState !== "hidden";
  const original =
    item.type === "import_user" || item.type === "import_assistant";
  // Before the effect below, which marks the entry as seen.
  const [fresh] = useState(() => !original && arrives(item.key));
  const arriving = fresh && arrivals !== null;
  // A message sent from here is no news either once it has its event.
  const [live] = useState(
    () =>
      !original &&
      (pending !== undefined || (cutoff !== null && BigInt(item.key) > cutoff)),
  );
  useLayoutEffect(() => {
    if (live) {
      seen.add(item.key);
    }
  }, [seen, live, item.key]);
  switch (item.type) {
    case "import_user":
    case "user": {
      const own = original || item.actorId === engine.deviceId;
      // A node command stays plain text, exactly as the engine reads it.
      const command = item.type === "user" && item.command;
      const files = item.type === "user" ? item.files : 0;
      const caption =
        item.images + files === 0 ||
        (original ? item.text !== "" : worded(item));
      // In a group the bots asked show: those its leading mentions name, else
      // the lead. In a direct chat they do only with a guest among them.
      const to =
        (readers && addresseesOf(item.text, readers)) ??
        (group || speaker(item.botId) !== bot ? nameOf(item.botId) : null);
      return (
        <UserMessage
          ref={arriving && own ? onSendMount : undefined}
          engine={engine}
          cursor={BigInt(item.key)}
          text={caption ? item.text : null}
          images={item.images}
          previews={pending?.images}
          files={files}
          sentFiles={pending?.files}
          from={own ? null : actorName(item.actorId, engine)}
          to={to}
          start={start}
          prompted={prompted}
          end={end}
          arriving={arriving}
          literal={original || command}
          command={command}
          participants={readers}
          linked={linked}
          quote={
            item.type !== "user" || quoted === undefined ? undefined : (
              <ReplyQuote
                quoted={quoted}
                onOpen={() => {
                  onOpenQuote(item.replyTo);
                }}
              />
            )
          }
          state={
            pending === undefined ? (
              last && time !== 0 ? (
                <MessageTime time={time} mine />
              ) : null
            ) : failed !== null ? (
              <NotSent
                problem={pending.problem}
                online={failed.online}
                onRetry={() => {
                  failed.retry(pending);
                }}
              />
            ) : last ? (
              <Sending since={pending.sentAtMs} />
            ) : null
          }
          editor={editor}
          outlined={outlined}
          note={
            failed === null || (pending?.problem ?? null) === null ? (
              branches
            ) : (
              <SendProblem text={pending?.problem ?? ""} />
            )
          }
          reactions={chips}
          onQuickActions={openActions}
          barOf={() => barOf(targetOf(caption ? item.text : ""))}
          onSwipe={swipe(item.text)}
        />
      );
    }
    case "reply": {
      const by = speaker(item.botId);
      return (
        <Reply
          reply={item}
          bot={by}
          name={nameOf(item.botId)}
          accounts={accounts}
          engine={engine}
          start={start}
          end={end}
          last={last}
          prompted={prompted}
          named={group || by !== bot}
          participants={participants}
          live={cutoff !== null && BigInt(item.key) > cutoff}
          arriving={arriving}
          linked={linked}
          note={
            turnNotes === null ? (
              branches
            ) : (
              <>
                {branches}
                {turnNotes}
              </>
            )
          }
          reactions={chips}
          onQuickActions={openActions}
          barOf={() => barOf(targetOf(item.text))}
          onSwipe={swipe(item.text)}
        />
      );
    }
    case "import_assistant":
    case "images": {
      const by = speaker(item.botId);
      const named = group || by !== bot;
      const caption = original ? item.text !== "" : worded(item);
      return (
        <MessageRow
          mine={false}
          start={start}
          prompted={prompted}
          named={named}
          avatar={<RowAvatar bot={by} />}
          arriving={arriving}
          effect="rise"
          state={
            last && time !== 0 ? <MessageTime time={time} mine={false} /> : null
          }
          note={branches}
          reactions={chips}
          barOf={() => barOf(targetOf(caption ? item.text : ""))}
          onSwipe={swipe(item.text)}
        >
          {start ? (
            <Sender mine={false} shown={named}>
              <WithBotMenu bot={by}>{nameOf(item.botId)}</WithBotMenu>
            </Sender>
          ) : null}
          {item.images === 0 ? null : (
            <ImageGallery
              engine={engine}
              cursor={BigInt(item.key)}
              count={item.images}
              linked={linked && !caption}
              onQuickActions={
                caption
                  ? undefined
                  : (event) => {
                      openActions(event, "");
                    }
              }
            />
          )}
          {caption ? (
            <MessageText
              text={item.text}
              literal={original}
              participants={participants}
              linked={linked}
              onQuickActions={openActions}
              className={cn(bubble(false, end))}
            />
          ) : null}
        </MessageRow>
      );
    }
    // A tool call that opens the bot's messages names it where several may
    // speak; its avatar stands beside the first message after.
    case "tool": {
      const by = speaker(item.botId);
      const named = group || by !== bot;
      return (
        <ActivityRow data-slot="tool-calls" above={above} below={below} opens>
          <Arrival arriving={arriving} effect="fade">
            {start && !named ? (
              <span className="sr-only">{nameOf(item.botId)}</span>
            ) : null}
            <ToolCallGroup
              tools={tools}
              accounts={accounts}
              clipped={clipped}
              shots={shots}
              arrives={arrives}
              bot={start && named ? nameOf(item.botId) : null}
              below={below}
            />
          </Arrival>
          {turnNotes === null ? null : (
            <div
              className="
                flex gap-2
                sm:gap-3
                lg:gap-2
              "
            >
              <Lane named={named} />
              <div className="flex min-w-0 flex-1 flex-col items-start gap-1">
                {turnNotes}
              </div>
            </div>
          )}
        </ActivityRow>
      );
    }
    case "picture":
      // Right below its step, which says who makes it.
      return (
        <MessageRow
          mine={false}
          start={false}
          named={group || speaker(item.botId) !== bot}
          arriving={arriving}
          effect="fade"
        >
          <PictureNote picture={item} accounts={accounts} />
        </MessageRow>
      );
    // Cards and results sit in the bot's lane, past the avatars' (Lane).
    case "approval":
      return approving === null ? null : (
        <LogItem
          className="
            mt-4 flex gap-2
            sm:gap-3 sm:pr-12
            sm:max-lg:mt-6
            lg:gap-2 lg:pr-10
          "
        >
          <Lane named={group} />
          <Arrival arriving={arriving} className="flex min-w-0 flex-1 flex-col">
            <ApprovalCard
              approval={item}
              engine={approving}
              clipped={clipped.has(item.key)}
              shot={shots.get(item.key)}
            />
          </Arrival>
        </LogItem>
      );
    case "ask":
      return (
        <LogItem
          className="
            mt-4 flex gap-2 pr-8
            sm:gap-3 sm:pr-24
            sm:max-lg:mt-6
            lg:gap-2 lg:pr-10
          "
        >
          <Lane named={group} />
          <Arrival
            arriving={arriving}
            className="flex min-w-0 flex-1 flex-col items-start"
          >
            <AskSummary
              resolved={item.resolved}
              cursor={item.cursor}
              engine={engine}
              actor={actorName(item.actorId, engine)}
            />
          </Arrival>
        </LogItem>
      );
    case "friend_ask": {
      const ask = asking?.cards.find(
        ({ request_id: id, session_id: chat }) =>
          id === item.requestId && chat === String(bot.sessionId),
      );
      return ask === undefined ? null : (
        <LogItem
          className="
            mt-4 flex gap-3
            sm:pr-12
            sm:max-lg:mt-6
            lg:gap-2 lg:pr-10
          "
        >
          <Lane named={group} className="max-sm:hidden" />
          <Arrival arriving={arriving} className="flex min-w-0 flex-1 flex-col">
            <FriendCard key={ask.request_id} ask={ask} disabled={readOnly} />
          </Arrival>
        </LogItem>
      );
    }
    case "friend_question":
      return (
        <LogItem
          className="
            mt-4 flex gap-2 pr-8
            sm:gap-3 sm:pr-24
            lg:gap-2 lg:pr-10
          "
        >
          <Lane named={group} />
          <Arrival
            arriving={arriving}
            className="
              flex min-w-0 flex-1 flex-wrap items-center gap-2 text-sm
              text-muted-foreground
            "
          >
            <MessagesSquare aria-hidden="true" className="size-4 shrink-0" />
            <span className="min-w-0 wrap-anywhere">
              <PlainText
                text={t("chatAsking.friend.asked", {
                  bot: item.bot,
                  name: item.name,
                })}
              />
            </span>
            <Button
              size="sm"
              variant="outline"
              onClick={() => {
                navigate("chat", `shared/${item.room}`);
              }}
            >
              {t("chatAsking.friend.open")}
            </Button>
          </Arrival>
        </LogItem>
      );
    case "outcome":
      // A result follows the command that asked for it, so it sits close.
      return (
        <LogItem
          className="
            mt-2 flex gap-2 pr-8
            sm:gap-3 sm:pr-24
            lg:gap-2 lg:pr-10
          "
        >
          <Lane named={group} />
          <Arrival
            arriving={arriving}
            className="flex min-w-0 flex-1 flex-col items-start"
          >
            <Outcome outcome={item} actor={actorName(item.actorId, engine)} />
          </Arrival>
        </LogItem>
      );
    case "automation":
      return (
        <AutomationNote
          kind={item.kind}
          text={handoffText(item.kind, item.text, labels)}
          time={time}
          failed={item.replyFailed}
          above={above}
          below={below}
          linked={linked}
          arriving={arriving}
        />
      );
    case "job":
      return (
        <JobNote
          end={item}
          bot={group || speaker(item.botId) !== bot ? nameOf(item.botId) : null}
          above={above}
          below={below}
          arriving={arriving}
        />
      );
    case "notice":
      return (
        <NoticeStack
          notices={notices}
          labels={labels}
          places={places}
          sender={
            start && signed(item, { group, speaker, bot })
              ? nameOf(item.by)
              : null
          }
          above={above}
          below={below}
          arriving={arriving}
        />
      );
    case "bot_wait":
      return (
        <LogItem
          data-slot="bot-wait-status"
          className="
            flex gap-2 pr-8
            sm:gap-3 sm:pr-24
            lg:gap-2 lg:pr-10
          "
        >
          <Lane named={group} />
          <div className="flex min-w-0 flex-1 flex-col items-start">
            {turnNotes}
          </div>
        </LogItem>
      );
    case "context_compacted":
      return (
        <ActivityRow
          data-slot="context-compacted"
          role="separator"
          aria-label={t("chat.activity.compactedLabel")}
          title={t("chat.activity.compactedHint")}
          above={above}
          below={below}
        >
          <Arrival
            arriving={arriving}
            effect="fade"
            className="flex text-xs text-muted-foreground"
          >
            <ActivityLine
              icon={
                <FoldVertical aria-hidden="true" className="size-4 shrink-0" />
              }
            >
              <span className="min-w-0 truncate">
                {t("chat.activity.compacted")}
              </span>
            </ActivityLine>
          </Arrival>
        </ActivityRow>
      );
    case "note":
      return (
        <LogItem
          className="
            mt-4 px-4 text-center text-xs wrap-break-word text-muted-foreground
            sm:max-lg:mt-6
          "
        >
          <span className="font-mono">{item.kind}</span>
          {item.text === "" ? null : (
            <>
              {" · "}
              <PlainText text={item.text} />
            </>
          )}
        </LogItem>
      );
  }
});

/**
 * Some rows of the log with their dates and what else parts them. An event of the chat renders only the
 * rows it changes, and what it costs does not grow with the log.
 */
const Entries = memo(function Entries({
  rows,
  shared,
  approving,
  resending,
  shots,
  faces,
  linkedKey,
  lastSent,
  source,
  going,
  editedKey,
  editor,
}: Pick<EntryProps, "approving" | "resending" | "shots" | "editor"> & {
  readonly rows: readonly RowView[];
  readonly shared: LogProps;
  /** What the avatars that are not still and idle show, by row key. */
  readonly faces: ReadonlyMap<string, Mood>;
  /** The key of the message a link just opened. */
  readonly linkedKey: string | null;
  /** Stands for `arrivals` among the messages that wait for their events. */
  readonly lastSent: bigint;
  /** Where the chat was forked from. */
  readonly source: ForkSource | null;
  /** How many messages are about to go; null when not known. */
  readonly going: number | null;
  /** The key of the message being edited, in `editor` or elsewhere. */
  readonly editedKey: string | null;
}) {
  useLocale();
  return rows.map(({ key, day, dim, forked, goes, ...row }) => {
    const { item, pending } = row;
    return (
      <FaceContext key={key} value={faces.get(key) ?? "idle"}>
        {forked && source !== null ? <ForkDivider source={source} /> : null}
        {goes ? <GoneDivider count={going} /> : null}
        <DimContext value={dim}>
          {day === undefined ? null : <DayDivider time={day} />}
          <Entry
            {...shared}
            {...row}
            clipped={
              shared.clipped.has(item.key) ||
              row.tools.some((tool) => shared.clipped.has(tool.key))
                ? shared.clipped
                : NONE_CLIPPED
            }
            approving={item.type === "approval" ? approving : null}
            resending={pending?.state === "failed" ? resending : null}
            arrivals={
              // None for what was there before: a chat that only comes into
              // sight, or leaves it, then renders no row again.
              shared.arrivals === null ||
              (pending === undefined &&
                BigInt((row.tools.at(-1) ?? row.notices.at(-1) ?? item).key) <=
                  shared.arrivals)
                ? null
                : pending === undefined
                  ? shared.arrivals
                  : lastSent
            }
            shots={
              item.type === "tool" || item.type === "approval"
                ? shots
                : NO_SHOTS
            }
            linked={item.key === linkedKey}
            editor={item.key === editedKey ? editor : undefined}
            outlined={item.key === editedKey}
          />
        </DimContext>
      </FaceContext>
    );
  });
});

/**
 * The conversation of one chat's session: the shared event log as messages,
 * node results, approval cards, and AI replies streaming in, and the
 * composer. Chat messages render as safe Markdown (see Markdown); node
 * commands and every other text from the engine render as plain text. A
 * group chat (a `room` with members) names each bot it speaks with and
 * offers mentions to ask one, and its bots always answer with their saved
 * models; everything else works as in a direct chat, for the bot the draft
 * is to: the way to set its AI up, and its commands, read after the mention.
 * In either, a message can also name other bots of the account, its guests,
 * which answer it here by name with their saved models.
 */
export function Conversation({
  engine: settledEngine,
  bot,
  room,
  drafts,
  histories,
  guests,
  navigation,
  actions,
  ai,
  models,
  asking,
  destination,
  archived,
  compose = false,
  prefills = 0,
  unsent = false,
  visible = true,
  onListed,
}: {
  readonly engine: Engine;
  /** The direct chat's bot, or the group's lead, with the chat's session. */
  readonly bot: Bot;
  /** The chat shown; absent, the bot's own chat without a title. */
  readonly room?: ChatRoom | undefined;
  /** Unsent drafts by session, kept above the chat for this page only. */
  readonly drafts?: Map<bigint, string> | undefined;
  /** The latest messages of chats left, kept above the chat likewise. */
  readonly histories?: ChatHistories | undefined;
  /** Shown first in the header, such as a way back to the bot list. */
  readonly navigation?: ReactNode;
  /** The guests seen in each chat, kept above the chat likewise. */
  readonly guests?: ChatGuests | undefined;
  /**
   * Shown last in the header, such as the screen of this chat, for the IDs of
   * the guests that answer or have answered here.
   */
  readonly actions?: ((guests: readonly number[]) => ReactNode) | undefined;
  /** The engine's AI state; without it the chat shows no AI controls. */
  readonly ai?: AiView;
  /** This page's per-chat model picks, kept above the chat so they outlive it. */
  readonly models?: ChatModels;
  /** The bots' open questions, of all chats; without it none show here. */
  readonly asking?: AskingView;
  /** An open decision has a card, not necessarily a message in the log. */
  readonly destination?: Pick<InboxItem, "kind" | "target"> | null;
  /**
   * What stands in place of the message field of an archived chat, which is
   * only to be read: nothing in it answers, decides, edits or writes.
   */
  readonly archived?: ReactNode;
  /**
   * A chat just created by its first message, which is on its way unless
   * `unsent`: the message field opens focused.
   */
  readonly compose?: boolean;
  /** Changes when `drafts` got a text from elsewhere, for the field to show. */
  readonly prefills?: number;
  /** The kept draft is a message the engine did not take. */
  readonly unsent?: boolean;
  /** Whether the chat is in sight, not behind the list of a narrow screen. */
  readonly visible?: boolean;
  /** Called once this hid the chat from the chat list or showed it again. */
  readonly onListed?: (hidden: boolean) => void;
}) {
  const current = useLive(settledEngine);
  const readOnly = archived !== undefined;
  // No message of it can be edited, taken back or forked.
  const engine = useMemo<Engine>(
    () => (readOnly ? { ...current, branches: null } : current),
    [current, readOnly],
  );
  const headingId = useId();
  const details = useChatDetails();
  const pane = useRef<HTMLElement>(null);
  const paneRef = useCallback((element: HTMLElement) => {
    pane.current = element;
    const untrack = trackPaneSize(element);
    return () => {
      pane.current = null;
      untrack?.();
    };
  }, []);
  useParked(pane, details.open);
  const trigger = useRef<HTMLButtonElement>(null);
  const wide = useWide();
  const profiles = useContext(ProfileContext);
  const { open: openBotMenu, menu: botMenu } = useBotMenu();
  /** The chat as far as it can be changed from here. */
  const own = readOnly ? undefined : room;
  const listing = useChatListing(settledEngine, own, onListed);
  const [seen] = useState(() => new Seen());
  const [leads] = useState(() => new GroupLeads());
  // What each event makes anew goes through these, for the rows' sake.
  const [kept] = useState(() => ({
    bots: new Kept<readonly Bot[]>(),
    mentionable: new Kept<readonly Participant[]>(),
    accounts: new Kept<ReadonlyMap<number, string>>(),
    places: new Kept<ReadonlyMap<number, Place> | null>(),
    live: new Timeline(),
    loaded: new Timeline(),
    settled: new KeptList<Item>(({ key }) => key),
    waitItems: new KeptList<Item>(({ key }) => key),
    waitNotes: new Kept<ReadonlyMap<string, BotWaitNotes>>(),
    sent: new Timeline(),
    clipped: new Kept<ReadonlySet<string>>(),
    breaks: new Kept<ReadonlyMap<string, number>>(),
    keys: new Kept<readonly string[]>(),
    source: new Kept<ForkSource | null>(),
    forks: new Kept<ReadonlyMap<string, readonly ForkLink[]>>(),
    given: new Kept<ReadonlyMap<string, readonly Reaction[]>>(),
    groups: new RowGroups(),
    faces: new Kept<ReadonlyMap<string, Mood>>(),
  }));
  const say = useT();
  const title = room === undefined ? bot.name : shownTitle(room.title);
  const bots = useMemo(() => kept.bots.of(engine.bots), [kept, engine.bots]);
  // Whom a message can name, the chat's bots first. Not from the whole room,
  // which is another with each activity in it: every row shows again for
  // other participants.
  const members = room?.members;
  const mentionable = useMemo(
    () => kept.mentionable.of(participantsOf(bot.id, members ?? [], bots, say)),
    [kept, members, bot.id, bots, say],
  );
  // The group's bots by name, the lead first; none in a direct chat.
  const participants = useMemo(() => membersOf(mentionable), [mentionable]);
  const group = participants !== undefined;
  const groupAvatar = useMemo(
    () =>
      participants && (
        <ChatAvatar
          names={participants.map(
            ({ name }) => name || say("chat.bot.unknown"),
          )}
          botIds={participants.map(({ id }) => id)}
          large
        />
      ),
    [participants, say],
  );
  const labels = useMemo(() => botLabels(bots), [bots]);
  const accounts = ai?.state?.accounts;
  const accountLabels = useMemo(
    () =>
      kept.accounts.of(
        displayLabels(accounts ?? [], ({ provider, label }) =>
          say("chat.account", { provider: providerNames[provider], label }),
        ),
      ),
    [kept, accounts, say],
  );
  // The bot a message is to or from. A direct chat's own one also stands for
  // a bot that is not known.
  const speaker = useCallback(
    (botId: bigint): Bot => {
      const id = Number(botId);
      if (id === bot.id || (participants === undefined && id === 0)) {
        return bot;
      }
      const name =
        bots.find((entry) => entry.id === id)?.name ?? say("chat.bot.unknown");
      return { id, name, sessionId: bot.sessionId };
    },
    [participants, bot, bots, say],
  );
  const nameOf = useCallback(
    (botId: bigint): string => {
      const { id } = speaker(botId);
      return participants === undefined && id === bot.id
        ? bot.name
        : (mentionable.find((participant) => participant.id === id)?.label ??
            say("chat.bot.unknown"));
    },
    [participants, mentionable, speaker, bot, say],
  );
  // The parts of the engine its rows show: the engine itself is another with
  // each event, and only an approval needs more than what never changes.
  const {
    deviceId,
    key,
    log: generation,
    status: connection,
    botReply,
  } = engine;
  const source = useMemo(
    () => ({
      deviceId,
      key,
      ...(generation === undefined ? {} : { log: generation }),
      ...(botReply === undefined ? {} : { botReply }),
    }),
    [deviceId, key, generation, botReply],
  );
  const { nodes, devices, tree, decide, refresh } = engine;
  const places = useMemo(() => {
    if (tree === undefined) {
      return kept.places.of(null);
    }
    const { archivedChat } = archiveIndex(tree.folders);
    return kept.places.of(
      new Map(
        tree.chats.map((chat) => [
          chat.id,
          {
            title:
              chat.members.length === 0 ? ownTitle(chat.title) : chat.title,
            open: !archivedChat(chat),
          },
        ]),
      ),
    );
  }, [kept, tree]);
  const approving = useMemo<ApprovalEngine>(
    () => ({
      status: connection,
      readOnly,
      deviceId,
      key,
      bots,
      nodes,
      devices,
      ...(tree === undefined ? {} : { tree }),
      accounts: accountLabels,
      decide,
      refresh,
    }),
    [
      readOnly,
      connection,
      deviceId,
      key,
      bots,
      nodes,
      devices,
      tree,
      accountLabels,
      decide,
      refresh,
    ],
  );

  // Where this session's current online stretch began. Updated during render,
  // so entries already there (and the replay on connecting) never count as
  // live: React renders again before any child mounts.
  const online = engine.status === "online";
  const [stretch, setStretch] = useState(() => ({
    online,
    sessionId: bot.sessionId,
    cutoff: engine.events.at(-1)?.cursor ?? 0n,
  }));
  if (stretch.online !== online || stretch.sessionId !== bot.sessionId) {
    setStretch({
      online,
      sessionId: bot.sessionId,
      cutoff: engine.events.at(-1)?.cursor ?? 0n,
    });
  }
  const cutoff = stretch.online ? stretch.cutoff : null;
  const linkCursor = useMessageCursor(bot.sessionId);
  const history = useChatHistory(
    engine,
    bot.sessionId,
    histories,
    linkCursor,
    room?.fork?.end,
  );
  // Entries arrive in sight only while the latest ones show; those that came
  // in meanwhile are just there once they do.
  const watching = online && visible && !details.open && !history.newer;
  const lastSent = engine.pending?.at(-1)?.id ?? 0n;
  const [watch, setWatch] = useState(() => ({
    watching,
    sessionId: bot.sessionId,
    cutoff: engine.events.at(-1)?.cursor ?? 0n,
    lastSent,
  }));
  if (watch.watching !== watching || watch.sessionId !== bot.sessionId) {
    setWatch({
      watching,
      sessionId: bot.sessionId,
      cutoff: engine.events.at(-1)?.cursor ?? 0n,
      lastSent,
    });
  }
  const arrivals = watch.watching ? watch.cutoff : null;
  // The latest events say what is under way now, even while older messages
  // show: the status, Stop, and which approvals still take a decision.
  const live = useMemo(
    () => kept.live.of(engine.events, bot.sessionId, mentionable),
    [kept, engine.events, bot.sessionId, mentionable],
  );
  const loaded = useMemo(
    () => kept.loaded.of(history.events, bot.sessionId, mentionable),
    [kept, history.events, bot.sessionId, mentionable],
  );
  const { items: logged, clipped } = useMemo(() => {
    if (!history.newer) {
      return { items: loaded, clipped: kept.clipped.of(NONE_CLIPPED) };
    }
    const archive = settleArchive(loaded, live);
    return {
      items: kept.settled.of(archive.items),
      clipped: kept.clipped.of(archive.clipped),
    };
  }, [kept, history.newer, loaded, live]);
  // What was sent from here and has no event yet comes after the latest
  // messages, as the event it is to become; its row then goes on as that
  // event's. The engine drops it here with the update that brings the event.
  const pending = engine.pending ?? NONE_SENT;
  const refused = pending.some(
    ({ sessionId, state }) => state === "failed" && sessionId === bot.sessionId,
  );
  const sent = useMemo(
    () =>
      history.newer
        ? NONE_SENT
        : pending.filter(({ sessionId }) => sessionId === bot.sessionId),
    [history.newer, pending, bot.sessionId],
  );
  const { items: transcript, dated } = useMemo(() => {
    if (sent.length === 0) {
      return { items: logged, dated: history.events };
    }
    const events = sentEvents(sent, deviceId, bot, mentionable);
    return {
      items: [...logged, ...kept.sent.of(events, bot.sessionId, mentionable)],
      dated: [...history.events, ...events],
    };
  }, [kept, logged, history.events, sent, deviceId, bot, mentionable]);
  const waits = useBotWaits(
    engine,
    bot.sessionId,
    visible && !details.open,
    history.revision,
  );
  const { items, notes: botNotes } = useMemo(() => {
    const attached = botWaitRows(transcript, history.events, waits);
    return {
      items:
        attached.items === transcript
          ? transcript
          : kept.waitItems.of(attached.items),
      notes: kept.waitNotes.of(attached.notes),
    };
  }, [kept, transcript, history.events, waits]);
  // What the draft answers. An engine that takes no answers shows none.
  const [ownDrafts] = useState(() => new Map<bigint, string>());
  const texts = drafts ?? ownDrafts;
  const answers = repliesOf(texts);
  const chosen = useSyncExternalStore(answers.subscribe, () =>
    answers.get(bot.sessionId),
  );
  const takesReplies = engine.quotes !== undefined && !readOnly;
  const replyTo = takesReplies ? chosen : 0n;
  const setReply = useCallback(
    (cursor: bigint) => {
      answers.set(bot.sessionId, cursor);
    },
    [answers, bot.sessionId],
  );
  const quotes = useQuotes({
    engine,
    sessionId: bot.sessionId,
    items,
    events: history.events,
    draft: replyTo,
    visible,
    revision: history.revision,
    nameOf,
    participants,
    mentionable,
  });
  // The message about to be edited or taken back, which closes once it shows
  // no longer; not while it is only not loaded.
  const composer = useRef<ComposerHandle>(null);
  const settling = engine.tail === null || history.loading !== null;
  const gone = (cursor: bigint) => {
    const { events, older, newer } = history;
    const [first] = events;
    const last = events.at(-1);
    return (
      !settling &&
      (!older || (first !== undefined && first.cursor <= cursor)) &&
      (!newer || (last !== undefined && last.cursor >= cursor)) &&
      !items.some(({ key: entry }) => entry === cursor.toString())
    );
  };
  const { open: taking, actions: takeBacks } = useTakeBack({
    engine,
    sessionId: bot.sessionId,
    drafts: texts,
    composer,
    participants: mentionable,
    gone,
  });
  const branches = room?.connected === true ? null : (engine.branches ?? null);
  const takenKey = taking === null ? null : taking.cursor.toString();
  const editing = taking?.kind === "edit";
  const takenMessage = items.find(
    (item) => item.type === "user" && item.key === takenKey,
  );
  const going = useMemo(
    () =>
      takenKey === null ? null : takenBack(history.events, BigInt(takenKey)),
    [history.events, takenKey],
  );
  const goes = useCallback(
    (entry: string) =>
      going !== null && !(editing && entry === takenKey) && going.has(entry),
    [going, editing, takenKey],
  );
  // How many: known only once all up to the latest are loaded.
  const goingCount =
    going === null || history.newer ? null : going.count - (editing ? 1 : 0);
  const rewound = useMemo(
    () =>
      branches === null ||
      taking !== null ||
      sent.some(({ state }) => state === "sending")
        ? null
        : lastRewind(
            history.newer ? engine.events : history.events,
            bot.sessionId,
          ),
    [
      branches,
      taking,
      sent,
      history.newer,
      history.events,
      engine.events,
      bot.sessionId,
    ],
  );
  const attachments = attachmentsOf(texts);
  const uploading = useSyncExternalStore(
    attachments.subscribe,
    () => attachments.get(bot.sessionId).sending,
  );
  // Where the chat comes from, and the chats that come from its messages.
  const origin = useMemo(
    () => kept.source.of(sourceOf(room, tree, bots, say)),
    [kept, room, tree, bots, say],
  );
  const forks = useMemo(() => {
    const found = new Map<string, ForkLink[]>();
    for (const { cursor, ...link } of forksOf(
      Number(bot.sessionId),
      tree,
      bots,
      say,
    )) {
      const message = messageAt(items, history.events, cursor);
      if (message === null) continue;
      // A reply is copied whole: below the last of its words.
      const { key: at } =
        message.type === "reply"
          ? (items.findLast(
              (item) =>
                item.type === "reply" &&
                item.turn === message.turn &&
                item.botId === message.botId &&
                item.text.trim() !== "",
            ) ?? message)
          : message;
      found.set(at, [...(found.get(at) ?? []), link]);
    }
    return found.size === 0 ? NO_FORKS : kept.forks.of(found);
  }, [kept, bot.sessionId, tree, bots, items, history.events, say]);
  // The first entry of its own that a forked chat has; FORKED while there is
  // none. Not known while what is before it is not loaded.
  const copied = origin?.end ?? null;
  const ownStart = useMemo(() => {
    if (copied === null || items.length === 0) return null;
    const at = items.findIndex(({ key: entry }) => BigInt(entry) > copied);
    return at === -1
      ? history.newer
        ? null
        : FORKED
      : at === 0 && history.older
        ? null
        : (items[at]?.key ?? null);
  }, [copied, items, history.newer, history.older]);
  // Each opening of a link goes to its message and marks it once, updated
  // during render like the stretch above.
  const [visit, setVisit] = useState<Visit>(() => ({
    sessionId: bot.sessionId,
    cursor: linkCursor,
    opened: false,
    stage: "seeking",
    again: 0,
  }));
  const sought = history.seeking ?? null;
  const linked = useMemo(
    () =>
      linkCursor === null || sought !== null || visit.stage === "done"
        ? null
        : messageAt(items, history.events, history.target ?? linkCursor),
    [items, history.events, history.target, linkCursor, sought, visit.stage],
  );
  if (visit.sessionId !== bot.sessionId || visit.cursor !== linkCursor) {
    setVisit({
      sessionId: bot.sessionId,
      cursor: linkCursor,
      opened:
        visit.sessionId === bot.sessionId &&
        (visit.opened || visit.cursor === null || visit.stage !== "seeking"),
      stage: "seeking",
      again: 0,
    });
  } else if (linked !== null && visit.stage === "seeking") {
    setVisit({ ...visit, stage: "found" });
  }
  // How it stands with a message not found yet; null with nothing to say.
  const seeking =
    linkCursor === null || visit.stage !== "seeking"
      ? null
      : engine.tail === null
        ? "loading"
        : (sought ?? (linked === null ? "missing" : null));
  const replaying =
    engine.tail === null &&
    (online || engine.status === "connecting") &&
    engine.error === null;
  const opening =
    seeking === "loading" && (engine.tail === null ? replaying : online);
  // A chat opened by the link shows nothing before its message, so the
  // latest ones never flash by.
  const veiled = opening && !visit.opened;
  const question =
    destination?.kind === "question" && destination.target !== null
      ? askKey(destination.target)
      : null;
  const linkedKey = linked?.key ?? question;
  // Another one each time it is asked for, or the log would stay where it is.
  const goal =
    linkCursor !== null && visit.again > 0
      ? `${String(linkCursor)}:${String(visit.again)}`
      : (linkCursor ?? question);
  // Where a new local day starts, dated by each entry's event; the first one
  // of all has its date as well.
  const whole = engine.tail !== null && !history.older && !history.newer;
  const breaks = useMemo(
    () => kept.breaks.of(dayBreaks(items, dated, whole)),
    [kept, items, dated, whole],
  );
  const parts = useMemo(() => {
    const afterTools = items.flatMap((item, index) => {
      const next = items[index + 1];
      return item.type === "tool" &&
        botNotes.has(item.key) &&
        next !== undefined
        ? [next.key]
        : [];
    });
    return ownStart === null && afterTools.length === 0
      ? breaks
      : new Set<string>([
          ...breaks.keys(),
          ...(ownStart === null ? [] : [ownStart]),
          ...afterTools,
        ]);
  }, [breaks, ownStart, items, botNotes]);
  const loadedRows = useMemo(
    () => rowsOf(items, parts, leads),
    [items, parts, leads],
  );
  // The latest first, so the pane never waits for a long log; not where a
  // link goes, which may be anywhere in it.
  const {
    shown: rows,
    earlier: joining,
    showEarlier,
  } = useLatestRows(loadedRows, bot.sessionId, goal !== null, (row) =>
    "text" in row.item ? row.item.text.length : 0,
  );
  // Each names the exact call or approval it came from, whose cursor is its
  // key here; one without its message shows nowhere. Out of sight, the chat
  // names no session, so it gets none and drops those it had.
  const taken = useScreenshots(engine, visible ? bot.sessionId : 0n);
  const shots = useMemo(
    () => new Map(taken.map((shot) => [shot.cursor.toString(), shot])),
    [taken],
  );
  // The questions of this chat's bots that wait for the user. They stand at
  // the end of the latest messages, however much the bot says meanwhile.
  const openAsks = asking?.requests;
  const asks = useMemo(
    () =>
      (openAsks ?? []).filter(
        ({ session_id: id }) => id === bot.sessionId.toString(),
      ),
    [openAsks, bot.sessionId],
  );
  const { moods, rest, turns } = useMoods({
    chat: bot.sessionId,
    items: live,
    events: engine.events,
    own: group ? null : bot.id,
    asks,
    // Not `connecting`, the first time only: from then on it is `offline`
    // until the engine answers again.
    offline: engine.status === "offline",
  });
  const headingAvatar = useMemo(
    () =>
      participants === undefined ? (
        <BotAvatar
          name={bot.name}
          botId={bot.id}
          size="header"
          mood={moods.get(bot.id) ?? rest}
          alive
        />
      ) : (
        <ChatAvatar
          names={participants.map(
            ({ name }) => name || say("chat.bot.unknown"),
          )}
          botIds={participants.map(({ id }) => id)}
          large={!wide}
          mood={rest}
          moods={moods}
          alive
        />
      ),
    [participants, bot.name, bot.id, wide, moods, rest, say],
  );
  // The other bots that answer here, or ask from a turn no longer loaded.
  // The same list until there is another one, so no event draws `actions`
  // again by itself.
  const [ownGuests] = useState(() => new ChatGuests());
  const visitors = guests ?? ownGuests;
  const answered = useMemo(
    () =>
      visitors.add(
        bot.sessionId,
        [
          ...answering(loaded),
          ...answering(live),
          ...asks.map(({ bot_id: id }) => Number(id)),
        ].filter(
          (id) => id !== 0 && id !== bot.id && members?.includes(id) !== true,
        ),
      ),
    [visitors, bot.sessionId, bot.id, members, loaded, live, asks],
  );
  const headerActions = useMemo(() => actions?.(answered), [actions, answered]);
  const opener = useRef<(() => void) | null>(null);
  const alerts =
    wide || readOnly || headerActions === undefined ? null : opener;
  const asksShown = !history.newer;
  /** The newest screenshot of the bot that asks about its screen. */
  const screenOf = ({ bot_id: id, prompt }: AskRequest): string | undefined =>
    prompt.questions.some(({ screen }) => screen === true)
      ? taken.findLast(
          ({ cursor }) =>
            engine.events
              .find((event) => event.cursor === cursor)
              ?.botId.toString() === id,
        )?.url
      : undefined;
  // One key per child of the list, its dates included, for the anchors. A
  // group goes by its first call here: one that grows upward is no anchor,
  // so the entries below it stay put. Hidden questions, at the end, have none.
  const goneFrom = useMemo(
    () => rows.find(({ item }) => goes(item.key))?.item.key ?? null,
    [rows, goes],
  );
  const keys = useMemo(
    () =>
      kept.keys.of([
        ...rows.flatMap(({ item: { key } }) => [
          ...(key === ownStart ? [FORKED] : []),
          ...(key === goneFrom ? [GOES] : []),
          ...(breaks.has(key) ? [dayKey(key)] : []),
          key,
        ]),
        ...(ownStart === FORKED ? [FORKED] : []),
        ...(asksShown ? asks.map(({ request_id: id }) => askKey(id)) : []),
      ]),
    [kept, rows, breaks, ownStart, goneFrom, asks, asksShown],
  );
  // The session whose first message is on its way: it waits for that instead
  // of saying it is empty, until something shows or the message may be lost.
  const [expecting, setExpecting] = useState(() =>
    compose && !unsent ? bot.sessionId : null,
  );
  if (
    expecting !== null &&
    (expecting !== bot.sessionId ||
      items.length > 0 ||
      !online ||
      engine.error !== null)
  ) {
    setExpecting(null);
  }
  const blank = items.length === 0 && asks.length === 0;
  // A page filling space above visible entries needs only the edge indicator.
  const loadingPage = online && seeking === null && history.loading !== null;
  const loadingMessages =
    (blank || veiled) &&
    expecting === null &&
    (replaying || opening || loadingPage);
  // Before the log's first replay (`tail` null) nothing is known of the chat.
  const empty =
    blank &&
    history.loading === null &&
    !history.older &&
    !history.newer &&
    engine.tail !== null &&
    seeking !== "loading" &&
    expecting === null;
  // The bot the draft is to, as the composer reads it: the one it mentions
  // first, else the chat's own or lead. Its AI is the one to set up; null
  // while several are to answer, each with its own.
  const [addressed, setAddressed] = useState<{
    readonly sessionId: bigint;
    readonly id: number | null;
  } | null>(null);
  const address = useCallback(
    (id: number | null) => {
      setAddressed({ sessionId: bot.sessionId, id });
    },
    [bot.sessionId],
  );
  const recipient =
    addressed?.sessionId === bot.sessionId ? addressed.id : bot.id;
  const target = recipient === null ? bot : speaker(BigInt(recipient));
  const chatAi = useChatAi({
    engineKey: engine.key,
    bot: target,
    online,
    ai,
    models: group || target !== bot ? undefined : models,
    visible: visible && !details.open,
  });
  const drop = useChatDrop(composer);
  // By the key of the message each was given.
  const given = useMemo(() => {
    const found = new Map<string, readonly Reaction[]>();
    for (const { cursor, chatReactions } of history.events) {
      if (chatReactions === undefined || chatReactions.reactions.length === 0) {
        continue;
      }
      const message = messageAt(items, history.events, cursor);
      if (message === null) continue;
      found.set(
        message.key,
        chatReactions.reactions.map(({ emoji, by }) => ({ emoji, by })),
      );
    }
    return kept.given.of(found);
  }, [kept, items, history.events]);
  // The log as shown, for what a row asks of it only once it is pressed.
  const pressed = useRef<{
    readonly items: readonly Item[];
    readonly events: readonly ChatEvent[];
    readonly given: ReadonlyMap<string, readonly Reaction[]>;
    readonly online: boolean;
  }>({ items, events: history.events, given: NONE_GIVEN, online });
  useLayoutEffect(() => {
    pressed.current = { items, events: history.events, given, online };
  }, [items, history.events, given, online]);
  const { seekAgain } = history;
  const names = useCallback((entry: string) => {
    // Of two parts of a cut reply that read as the same cursor, it names the
    // later one: the other has no link and cannot be answered.
    const cursor = BigInt(entry);
    const { items: all, events } = pressed.current;
    return (
      !isPendingId(cursor) && messageAt(all, events, cursor)?.key === entry
    );
  }, []);
  const urlOf = useCallback(
    (entry: string) =>
      names(entry) ? messageUrl(bot.sessionId, BigInt(entry)) : null,
    [names, bot.sessionId],
  );
  const answer = useCallback(
    ({ key: entry }: MessageTarget) => {
      if (entry !== undefined && names(entry)) {
        composer.current?.answer(BigInt(entry));
      }
    },
    [names],
  );
  const onReply = takesReplies && taking === null ? answer : undefined;
  const forking = useRef(false);
  // While one message is about to be taken back, no other can be, and what is
  // to go is not to be forked.
  const branching = useMemo<Branching | undefined>(() => {
    if (branches === null || takenKey !== null) return undefined;
    const messageOf = (entry: string) =>
      names(entry)
        ? pressed.current.items.find((item) => item.key === entry)
        : undefined;
    const start = (kind: "edit" | "rewind", entry: string) => {
      const message = messageOf(entry);
      if (message?.type === "user") takeBacks.start(kind, message);
    };
    return {
      forks: (entry) => {
        const item = messageOf(entry);
        // A reply still being written cannot be copied, nor any part of it.
        return (
          item !== undefined &&
          !openReplies(pressed.current.items).some(
            ({ botId, turn }) =>
              "botId" in item &&
              item.botId === botId &&
              item.type !== "user" &&
              (item.type === "reply"
                ? item.turn === turn
                : BigInt(item.key) > turn),
          )
        );
      },
      onFork: async (entry) => {
        if (forking.current) return;
        forking.current = true;
        try {
          openFork(await branches.fork(bot.sessionId, BigInt(entry)));
        } finally {
          forking.current = false;
        }
      },
      takes: (entry) => {
        const item = messageOf(entry);
        return item?.type === "user" && !item.command;
      },
      onEdit: (entry) => {
        start("edit", entry);
      },
      onRewind: (entry) => {
        start("rewind", entry);
      },
    };
  }, [branches, takenKey, names, takeBacks, bot.sessionId]);
  // The engine takes them in a chat with one bot of the user's own.
  const { react } = engine;
  const reactable =
    react !== undefined && !readOnly && !group && room?.connected !== true;
  const reactionSource = useMemo<ReactionSource>(
    () => ({
      me: "user",
      open: reactable,
      of: (entry) => {
        const { items: all, given: known } = pressed.current;
        const type = names(entry)
          ? all.find((item) => item.key === entry)?.type
          : undefined;
        return type === "user" ||
          type === "reply" ||
          type === "images" ||
          type === "import_user" ||
          type === "import_assistant"
          ? (known.get(entry) ?? [])
          : null;
      },
      blocked: () =>
        pressed.current.online ? null : say("chat.react.offline"),
      send: async (entry, emoji, on) => {
        await react?.(bot.sessionId, BigInt(entry), emoji, on);
      },
      explain: (error) =>
        error instanceof RequestError && error.code === "limited"
          ? say("chat.react.full", { count: MAX_OWN_REACTIONS })
          : say("chat.react.failed"),
    }),
    [reactable, react, names, bot.sessionId, say],
  );
  const {
    open: openMessageActions,
    barOf,
    copy: copyMessage,
    reacting,
    overlays,
  } = useMessageActions({
    urlOf,
    answers: names,
    onReply,
    branching,
    reactions: reactionSource,
  });
  const onOpenQuote = useCallback(
    (cursor: bigint) => {
      if (cursor === linkCursor) {
        // The address stays as it is, so nothing else would go there again.
        seekAgain?.();
        setVisit((now) => ({
          ...now,
          opened: true,
          stage: "seeking",
          again: now.again + 1,
        }));
      } else {
        navigate("chat", messagePage(bot.sessionId, cursor), "replace");
      }
    },
    [bot.sessionId, linkCursor, seekAgain],
  );

  const { confirmed } = engine;
  const groups = useMemo(() => {
    const chat = { group, speaker, bot };
    // The last message of each run of one author's, which has their time.
    const closing = new Set<string>();
    // And the first, which has their avatar, also below steps of the author.
    const opening = new Set<string>();
    let first: string | null = null;
    let followed = false;
    for (let at = items.length - 1; at >= 0; at -= 1) {
      const item = items[at];
      const next = items[at + 1];
      if (item === undefined) continue;
      if (
        next === undefined ||
        parts.has(next.key) ||
        !sameAuthor(item, next, chat)
      ) {
        followed = false;
        if (first !== null) opening.add(first);
        first = null;
      }
      if (isMessage(item)) {
        first = item.key;
        if (!followed) closing.add(item.key);
        followed = true;
      }
    }
    if (first !== null) opening.add(first);
    return kept.groups.of(
      rows.map(({ item, index, tools, notices, id }, at) => {
        const before = items[index - 1];
        const after = items[index + 1];
        // A new day starts a new group, and so does whatever else parts it.
        const parted = (key: string) => parts.has(key) || key === goneFrom;
        const next = rows[at + 1]?.item;
        const activity = isActivity(item);
        const follows =
          before !== undefined && isActivity(before) && !parted(item.key);
        const day = breaks.get(item.key);
        return {
          key: confirmed?.get(id) ?? id,
          item,
          tools,
          notices,
          day,
          start:
            parted(item.key) ||
            (isMessage(item)
              ? opening.has(item.key)
              : !sameAuthor(item, before, chat)),
          end:
            after === undefined ||
            parts.has(after.key) ||
            !sameAuthor(item, after, chat),
          last: closing.has(item.key),
          prompted: follows,
          above: activity && follows,
          below:
            activity &&
            next !== undefined &&
            isActivity(next) &&
            !parted(next.key),
          pending: sent.find((message) => String(message.id) === item.key),
          quoted:
            item.type === "user"
              ? quotes.get(item.replyTo.toString())
              : undefined,
          reactions: given.get(item.key),
          dim: goes(item.key)
            ? "gone"
            : copied !== null && BigInt(item.key) <= copied
              ? "copied"
              : null,
          forked: item.key === ownStart,
          goes: item.key === goneFrom,
          forks: forks.get(item.key),
          botWaits: botNotes.get((tools.at(-1) ?? item).key),
        };
      }),
    );
  }, [
    kept,
    rows,
    items,
    breaks,
    parts,
    confirmed,
    sent,
    quotes,
    given,
    group,
    speaker,
    bot,
    goes,
    goneFrom,
    copied,
    ownStart,
    forks,
    botNotes,
  ]);
  // Older messages, shown without the latest ones, are none of a turn now.
  const faces = useMemo(
    () => kept.faces.of(history.newer ? NO_FACES : facesOf(groups, turns)),
    [kept, history.newer, groups, turns],
  );
  const lastAsk = asks.at(-1);
  const submitAsk = async (submission: Submission) => {
    if (asking === undefined || !online) {
      throw new SubmitError("chat.ask.offline");
    }
    await asking.submit(submission);
  };

  const activity = activityOf(live);
  // The replies open at once: one per bot a message went to.
  const replies = openReplies(live);
  const reply = replies.at(-1) ?? null;
  // The last message of a reply that ended, not one between the steps of an
  // open turn, even while older messages show.
  const ended =
    visible && !details.open
      ? (history.newer ? live : loaded).findLast(
          (item): item is Item & { readonly text: string } =>
            item.type === "import_assistant" ||
            (item.type === "reply" &&
              item.text.trim() !== "" &&
              !replies.some(({ turn }) => turn === item.turn)),
        )
      : undefined;
  useWorkspaceShortcut(
    "copyReply",
    ended === undefined
      ? null
      : () => {
          copyMessage(shownMentions(ended.text, participants));
        },
  );
  const state =
    asks.length > 0 && activity !== "waiting"
      ? { label: t("chat.activity.ask"), dot: "bg-waiting" }
      : activity === "idle"
        ? null
        : {
            ...activityStates[activity],
            label: t(activityStates[activity].label),
          };
  // A group says which of its bots are replying, as a chat with a guest does.
  const status =
    state !== null &&
    (group || replies.some(({ botId }) => speaker(botId) !== bot)) &&
    activity === "replying" &&
    asks.length === 0 &&
    reply !== null
      ? {
          ...state,
          label: t("chat.activity.names", {
            count: replies.length,
            names: andList(replies.map((open) => nameOf(open.botId))),
          }),
        }
      : state;
  // An empty chat reads from the top; it follows the end only once there is
  // a message to show there, and none a link asked for still to come.
  const pinBottom = (items.length > 0 || asks.length > 0) && !veiled;
  const { pages, stalled, step, retry } = useLogPages({
    history,
    joining,
    waiting: seeking === "loading",
  });
  const log = useMessageLog({
    chat: bot.sessionId,
    keys,
    blank,
    pin: pinBottom,
    goal,
    linkedKey,
    writing: watching && reply !== null,
    joining,
    showEarlier,
    pages,
  });
  const { short, onSendMount, focus: focusLog, list } = log;
  const ask = readOnly ? null : log.ask;
  // The way to an open question has a row of its own.
  const away = log.away && ask !== "ahead";
  const shared = useMemo<LogProps>(
    () => ({
      bot,
      speaker,
      nameOf,
      labels,
      places,
      group,
      participants,
      mentionable,
      accounts: accountLabels,
      engine: source,
      cutoff,
      arrivals,
      onSendMount,
      seen,
      clipped,
      onQuickActions: openMessageActions,
      barOf,
      reacting,
      onReply,
      onOpenQuote,
      readOnly,
    }),
    [
      bot,
      speaker,
      nameOf,
      labels,
      places,
      group,
      participants,
      mentionable,
      accountLabels,
      source,
      cutoff,
      arrivals,
      onSendMount,
      seen,
      clipped,
      openMessageActions,
      barOf,
      reacting,
      onReply,
      onOpenQuote,
      readOnly,
    ],
  );

  const stepOnce = (direction: "older" | "newer") => {
    log.release();
    step(direction);
    focusLog();
  };
  const { retrySend, discardSend } = engine;
  const resending = useMemo<Resending>(() => {
    // The button goes away; the log keeps the keyboard's place.
    const leave = () => {
      focusLog();
    };
    return {
      online: online && !readOnly,
      retry: ({ id }) => {
        void retrySend?.(id);
        leave();
      },
      edit: (message) => {
        if (composer.current?.restore(message) === true) {
          discardSend?.(message.id);
        }
      },
      discard: ({ id }) => {
        discardSend?.(id);
        leave();
      },
    };
  }, [online, readOnly, retrySend, discardSend, focusLog]);

  useEffect(
    () =>
      visit.stage === "found"
        ? whileMarked(() => {
            setVisit((now) =>
              now === visit ? { ...now, stage: "done" } : now,
            );
          })
        : undefined,
    [visit],
  );

  // Tool calls the reader opened are closed again once they leave the chat:
  // for another one, the list of a narrow screen, the settings, or another
  // tab or app. Losing only the focus is not leaving.
  const settings = useRouteParam("settings") !== null;
  useLayoutEffect(() => {
    foldToolCalls(list.current);
  }, [list, bot.sessionId, visible, settings]);
  useEffect(() => {
    const onVisibility = () => {
      if (document.visibilityState === "hidden") {
        foldToolCalls(list.current);
      }
    };
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [list]);

  const earlier =
    history.older &&
    (short ? history.full || history.newer : stalled) &&
    history.failed !== "older" &&
    seeking === null ? (
      <Button
        variant="ghost"
        size="sm"
        className={cn(
          "shrink-0 self-center rounded-full",
          // Over a short log, not in it, so below the header by itself.
          short &&
            `
              mt-16
              lg:mt-12
              chat-narrow:mt-20
            `,
        )}
        disabled={history.loading !== null}
        onClick={() => {
          stepOnce("older");
        }}
      >
        {t("chat.log.earlier.load")}
      </Button>
    ) : null;

  const [fresh] = useState(() => isFresh(bot.sessionId));
  useEffect(() => {
    settleFork(bot.sessionId);
  }, [bot.sessionId]);
  // Nothing is left of what had the focus; the log keeps the keyboard's place.
  const cancelTaking = () => {
    takeBacks.cancel();
    focusLog();
  };
  const editor =
    editing && takenMessage?.type === "user" ? (
      <MessageEditor
        edit={taking}
        chat={bot.sessionId}
        inline={wide}
        below={goingCount}
        attachments={takenMessage.images + takenMessage.files > 0}
        online={online}
        participants={mentionable}
        quote={
          takenMessage.replyTo === 0n || !wide ? undefined : (
            <ReplyQuote
              quoted={
                quotes.get(takenMessage.replyTo.toString()) ?? {
                  state: "loading",
                }
              }
            />
          )
        }
        footer={
          wide || models === undefined || ai === undefined ? null : (
            <div className="relative -mt-1 flex min-h-12 min-w-0 items-center">
              {chatAi.model}
            </div>
          )
        }
        visible={visible && !details.open}
        onRecipient={address}
        onText={takeBacks.write}
        onCancel={cancelTaking}
        onSend={(message, toGuest) => {
          takeBacks.resend(
            takenMessage,
            message,
            toGuest ? undefined : chatAi.override,
          );
        }}
      />
    ) : null;
  const confirmation =
    taking?.kind === "rewind" && takenMessage?.type === "user" ? (
      <RewindConfirm
        rewind={taking}
        count={goingCount}
        bot={group ? null : bot.name}
        dialog={!wide}
        blocked={uploading || !online}
        visible={visible && !details.open}
        onCancel={cancelTaking}
        onConfirm={() => {
          takeBacks.rewind(takenMessage);
        }}
      />
    ) : null;
  // The field is not there while something else is in its place.
  const replaced = wide ? confirmation !== null : editor !== null;
  const showProfile = (opener: HTMLButtonElement) => {
    opener.focus({ preventScroll: true });
    profiles?.show(bot.id);
  };
  const onBotMenu = (event: MenuEvent) => {
    openBotMenu(event, bot.id);
  };
  // Below lg it stands where the bot's name does, with no room for others.
  const shownStatus = wide ? status : state;
  const pillStatus = shownStatus ? (
    <span
      className="
        flex shrink-0 text-xs font-normal text-muted-foreground
        max-lg:pill-aside max-lg:border-l max-lg:border-border max-lg:pl-2
        max-lg:text-sm
      "
    >
      <StatusLine status={shownStatus} />
    </span>
  ) : null;
  // A chat goes by its own title, then its bot, as in the chat list. What the
  // button does is said before the bot's name alone, but after a title.
  const { heading, aside } = directLabel(bot.name, room?.title);
  const underHeading = listing.hidden
    ? [aside, t("chat.hidden")].filter(Boolean).join(" · ")
    : aside;
  const profileHint =
    aside === undefined
      ? { hint: t("chat.profile.openFor") }
      : { opens: t("chat.profile.open") };
  const chatMenu = useChatMenu({
    engine,
    room: own,
    name: bot.name,
    listing: details.open ? { ...listing, problem: null } : listing,
    alerts,
    onAbout:
      participants !== undefined
        ? details.show
        : profiles?.online === true
          ? () => {
              profiles.show(bot.id);
            }
          : undefined,
    onFork: openFork,
  });
  const pressHint =
    chatMenu.open === undefined ? profileHint : { opens: t("chat.menu.open") };
  const aboutOff = chatMenu.open === undefined && !profiles?.online;
  const chat = (
    <section
      ref={paneRef}
      {...drop.bind}
      aria-hidden={details.open || undefined}
      aria-labelledby={headingId}
      className="relative flex min-h-0 flex-1 flex-col bg-background chat-pane"
    >
      <ChatHeader
        navigation={navigation}
        model={wide && recipient !== null && !readOnly ? chatAi.model : null}
        actions={headerActions}
        alerts={alerts}
      >
        <h2
          id={headingId}
          aria-label={
            group
              ? title
              : aside === undefined
                ? heading
                : `${heading}, ${aside}`
          }
          className="pointer-events-auto flex min-w-0"
        >
          {participants === undefined ? (
            <HeadingPill
              {...pressHint}
              popup
              menu={chatMenu.open}
              disabled={aboutOff}
              onClick={showProfile}
              onMenu={onBotMenu}
              avatar={headingAvatar}
              title={heading}
              detail={underHeading}
              status={pillStatus}
            />
          ) : (
            <HeadingPill
              ref={trigger}
              opens={
                chatMenu.open === undefined
                  ? t("chat.menu.details")
                  : t("chat.menu.open")
              }
              menu={chatMenu.open}
              onClick={details.show}
              avatar={headingAvatar}
              title={title}
              detail={
                wide
                  ? participants.map(({ label }) => label).join(", ")
                  : t("chat.bots", { count: participants.length })
              }
              status={pillStatus}
            />
          )}
        </h2>
      </ChatHeader>
      {/* The AI's sign-in portals out; it stays out of the header. */}
      {chatAi.dialogs}
      {botMenu}
      {chatMenu.overlays}
      {/* The room between the header and the composer, which keeps its full
          height: on a short view, such as a phone with its keyboard open,
          the log gives way, never the message field. */}
      <div className="flex min-h-0 flex-1 flex-col">
        {/* Paging state floats over the log's edges, so the composer never
            moves; what floats over the log stays within it. */}
        <LogArea>
          {short ? earlier : null}
          <MessageLog
            log={log}
            label={
              group
                ? t("chat.log.ofGroup", { title })
                : t("chat.log.ofBot", { name: bot.name })
            }
            busy={reply !== null || opening || loadingMessages}
            older={history.older}
            runway={
              history.loading === "older" && !loadingMessages ? (
                <span
                  aria-hidden="true"
                  className="text-xs text-muted-foreground"
                >
                  {t("common.loading")}
                </span>
              ) : (
                earlier
              )
            }
            blank={blank}
            empty={
              empty ? (
                <EmptyLog
                  title={group ? title : bot.name}
                  greeting={
                    <Greeting
                      key={bot.sessionId.toString()}
                      bot={bot}
                      participants={participants}
                    />
                  }
                />
              ) : null
            }
            asks={asks.length > 0}
            veiled={veiled}
          >
            {groups.map(({ id, rows: own }) => (
              <Entries
                key={id}
                rows={own}
                shared={shared}
                approving={
                  own.some(({ item }) => item.type === "approval")
                    ? approving
                    : null
                }
                resending={resending}
                shots={shots}
                faces={own.some(({ key }) => faces.has(key)) ? faces : NO_FACES}
                linkedKey={linkedKey}
                lastSent={watch.lastSent}
                source={own.some(({ forked }) => forked) ? origin : null}
                going={
                  own.some((row) => row.goes) && goingCount !== 0
                    ? goingCount
                    : null
                }
                editedKey={
                  editing && own.some(({ item }) => item.key === takenKey)
                    ? takenKey
                    : null
                }
                editor={
                  editing &&
                  wide &&
                  own.some(({ item }) => item.key === takenKey)
                    ? editor
                    : undefined
                }
              />
            ))}
            {ownStart === FORKED && origin !== null ? (
              <ForkDivider source={origin} />
            ) : null}
            {asks.map((request) => (
              <AnswerTo
                key={askKey(request.request_id)}
                chat={bot.sessionId}
                botId={Number(request.bot_id)}
                group={group}
                bots={bots}
              >
                <AskEntry
                  request={request}
                  disabled={readOnly}
                  botName={nameOf(BigInt(request.bot_id))}
                  deviceKey={engine.key}
                  onSubmit={submitAsk}
                  screenshot={screenOf(request)}
                  onOpenBrowser={() => {
                    const botId = Number(request.bot_id);
                    // The default one, view-only until the user takes
                    // control there; the card stays open below it.
                    navigate(
                      "chat",
                      viewerPage(
                        bot.sessionId,
                        { nodeId: null, botId },
                        bot.id,
                      ),
                    );
                  }}
                  shown={asksShown}
                  group={group}
                  arriving={arrivals !== null}
                />
              </AnswerTo>
            ))}
          </MessageLog>
          {loadingMessages ? <MessageSkeleton named={group} /> : null}
          <LogEdges />
          <p role="status" className="sr-only">
            {opening
              ? t("chat.log.linked.opening")
              : history.loading === "older"
                ? t("chat.log.earlier.loading")
                : history.loading === "newer"
                  ? t("chat.log.newer.loading")
                  : loadingMessages
                    ? t("chat.log.loading")
                    : lastAsk !== undefined
                      ? t("chat.activity.asked", {
                          name: nameOf(BigInt(lastAsk.bot_id)),
                        })
                      : null}
          </p>
          {!loadingMessages && (history.loading === "older" || opening) ? (
            <div
              aria-hidden="true"
              className="
                absolute inset-x-0 top-0 z-sticky progress-strip text-primary
              "
            />
          ) : null}
          {!loadingMessages && history.loading === "newer" ? (
            <div
              aria-hidden="true"
              className="
                absolute inset-x-0 bottom-0 z-sticky progress-strip text-primary
              "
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
                          // Keep the messages revealed by the failure in view.
                          setVisit({ ...visit, opened: true });
                          history.retryTarget?.();
                          focusLog();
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
                        setVisit({ ...visit, stage: "done" });
                        focusLog();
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
          <AskGuide
            place={ask}
            title={asks[0]?.prompt.title ?? ""}
            arriving={visible}
            onAnswer={log.goToAsk}
            onBefore={log.goBeforeAsk}
          />
          {history.failed === "newer" || history.newer || away ? (
            <LogFoot short={short}>
              {history.failed === "newer" ? (
                <LoadFailed
                  what="newer"
                  onRetry={() => {
                    retry("newer");
                  }}
                />
              ) : null}
              {short && history.newer && history.failed !== "newer" ? (
                <Button
                  variant="ghost"
                  size="sm"
                  className="pointer-events-auto rounded-full"
                  disabled={history.loading !== null}
                  onClick={() => {
                    stepOnce("newer");
                  }}
                >
                  {t("chat.log.newer.load")}
                </Button>
              ) : null}
              {/* Its own bubble says so, but that is out of view. */}
              {refused && (history.newer || away) ? (
                <LogNotice text={t("chat.log.notSent")}>{null}</LogNotice>
              ) : null}
              {history.newer || away ? (
                <JumpToLatest
                  log={log}
                  arriving={visible}
                  onJump={() => {
                    if (linkCursor !== null) {
                      // The address lets go of the message left behind.
                      navigate("chat", bot.sessionId.toString(), "replace");
                    }
                  }}
                />
              ) : null}
            </LogFoot>
          ) : null}
        </LogArea>

        {/* The question itself is not known, so it has no place in the log. */}
        {asking?.missed.has(bot.sessionId) === true ? (
          <div
            className="
              shrink-0 px-3 py-1
              sm:px-6
            "
          >
            <div
              data-slot="ask-missed"
              className="mx-auto flex thread-width flex-wrap items-center gap-2"
            >
              <p role="alert" className="text-sm text-destructive">
                {t("chat.ask.failed")}
              </p>
              <Button
                variant="outline"
                size="sm"
                aria-label={t("chat.ask.retry")}
                onClick={() => {
                  void asking.reload();
                }}
              >
                {t("chat.retry")}
              </Button>
            </div>
          </div>
        ) : null}
      </div>

      {readOnly ? (
        archived
      ) : (
        <FieldDock>
          {visible && online && engine.key !== ""
            ? replies.map(({ botId, turn }) => {
                const { id, name } = speaker(botId);
                return (
                  <SecretRequest
                    key={`${String(bot.sessionId)}:${String(turn)}`}
                    engineKey={engine.key}
                    session={bot.sessionId}
                    bot={id}
                    name={name}
                  />
                );
              })
            : null}
          <WorkChips
            sessionId={bot.sessionId}
            bot={group ? null : bot.name}
            nameOf={nameOf}
            visible={visible && !details.open}
          />
          <RewoundNotice
            rewind={rewound}
            online={online}
            onUndo={async (id) => {
              const problem = await takeBacks.undo(id);
              if (problem === null) focusLog();
              return problem;
            }}
          />
          {wide ? null : editor}
          {confirmation}
          <div className={cn(replaced ? "hidden" : "contents")}>
            <Composer
              key={prefills}
              ref={composer}
              engine={engine}
              bot={bot}
              name={group ? title : bot.name}
              participants={mentionable}
              drafts={texts}
              replyTo={replyTo}
              quoted={quotes.get(replyTo.toString())}
              onReply={setReply}
              turn={reply?.turn ?? 0n}
              replies={replies.length}
              model={wide || replaced ? null : chatAi.model}
              modelRow={!wide && models !== undefined && ai !== undefined}
              contextAccounts={
                !group &&
                room !== undefined &&
                !room.archived &&
                ai !== undefined &&
                visible &&
                online
                  ? accounts === undefined
                    ? null
                    : accountLabels
                  : undefined
              }
              override={chatAi.override}
              onRecipient={editor === null ? address : undefined}
              autoFocus={compose || (fresh && wide)}
              unsent={unsent}
              held={editing ? t("chat.edit.held") : undefined}
              visible={visible && !details.open && taking === null}
              log={log.scroller}
            />
          </div>
        </FieldDock>
      )}
      {drop.over ? <DropOverlay /> : null}
      {overlays}
    </section>
  );

  return (
    <div className="relative flex min-h-0 flex-1 flex-col chat-container">
      <BotMenuContext value={openBotMenu}>
        <JobLogs visible={visible && !details.open}>{chat}</JobLogs>
      </BotMenuContext>
      {participants !== undefined ? (
        <ChatDetails
          open={details.open}
          title={title}
          avatar={groupAvatar}
          summary={t("chat.bots", { count: participants.length })}
          onBack={details.close}
          returnFocus={trigger}
        >
          <GroupParticipants participants={participants} status={status} />
          {readOnly ? null : (
            <>
              <ChatSchedules engine={engine} sessionId={bot.sessionId} />
              <ListingDetails listing={listing} />
            </>
          )}
        </ChatDetails>
      ) : null}
    </div>
  );
}
