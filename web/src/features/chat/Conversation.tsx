import {
  ArrowDown,
  ChevronDown,
  ChevronRight,
  CircleAlert,
  Copy,
  Link2,
  MessageSquareQuote,
  TextSelect,
} from "lucide-react";
import {
  Fragment,
  memo,
  useCallback,
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
} from "react";

import { useChatAi, type AiView } from "../ai/ChatAi";
import type { ChatModels } from "../ai/ChatAiModel";
import {
  isPendingId,
  PRIMARY_TITLE,
  useLive,
  type Bot,
  type ChatEvent,
  type ChatRoom,
  type Engine,
  type PendingSend,
} from "../connection";
import { BotAvatar } from "../bots/BotAvatar";
import type { Item as InboxItem } from "../inbox/api";
import { botLabels, displayLabels } from "../labels";
import { ChatAvatar } from "../roster/ChatAvatar";
import { archiveIndex } from "../roster/explorer";
import { useScreenshots, type Shot } from "../screen/shots";
import {
  messageUrl,
  navigate,
  ProfileContext,
  useMessageCursor,
  useRouteParam,
  viewerPage,
} from "../shell/navigation";
import { useWide } from "../shell/useWide";
import { SecretRequest } from "../vault/SecretRequest";
import { Button, cn, useParked, useQuickActions } from "../../ui";
import { actorName } from "./actors";
import {
  anchorShift,
  captureAnchors,
  restoreAnchors,
  type Anchor,
} from "./anchor";
import { settleArchive } from "./archive";
import { trackPaneSize } from "./paneSize";
import { ApprovalCard } from "./ApprovalCard";
import type { ApprovalEngine } from "./ApprovalFrame";
import { Arrival } from "./Arrival";
import { AskEntry } from "./asking/AskEntry";
import { AskSummary } from "./asking/AskSummary";
import type { AskRequest, Submission } from "./asking/types";
import type { AskingView } from "./asking/useAsking";
import { AutomationNote } from "./AutomationNote";
import { bubble } from "./bubble";
import {
  ChatDetails,
  DetailList,
  DetailMember,
  useChatDetails,
} from "./ChatDetails";
import { ChatHeader, HeadingPill, LogEdges } from "./ChatHeader";
import { Composer, type ComposerHandle } from "./Composer";
import { DayDivider } from "./DayDivider";
import { answering, ChatGuests } from "./guests";
import { dayBreaks, dayKey } from "./days";
import { Kept, KeptList } from "./kept";
import { Lane } from "./Lane";
import { messageAt } from "./linked";
import {
  addresseesOf,
  membersOf,
  participantsOf,
  readersOf,
  shownMentions,
  type Participant,
} from "./mention";
import { MessageSkeleton } from "./MessageSkeleton";
import { MessageText, type MessageMenuEvent } from "./MessageText";
import { NoticeStack, type Place } from "./NoticeStack";
import { Outcome } from "./Outcome";
import { PlainText } from "./PlainText";
import { ReceiptTime } from "./ReceiptTime";
import { Receipts } from "./receipts";
import { Reply } from "./Reply";
import type { ChatHistories } from "./histories";
import {
  bottomGap,
  EndFollower,
  endOf,
  nearEnd,
  pendingScroll,
} from "./followEnd";
import { ImageGallery } from "./ImageGallery";
import { GroupLeads, RowGroups, rowsOf, type RowView } from "./rows";
import { NotSent, Sending } from "./SendState";
import { sentEvents } from "./sentEvents";
import {
  activityOf,
  openReplies,
  Timeline,
  type Activity,
  type Item,
  type Notice,
} from "./timeline";
import { ToolCallGroup } from "./ToolCall";
import { handoffText, providerNames, reveal } from "./text";
import { useChatHistory } from "./useChatHistory";
import { useLatestRows } from "./useLatestRows";
import { useMessageLink } from "./useMessageLink";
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
  Record<Exclude<Activity, "idle">, ActivityState>
> = {
  replying: { label: "Replying", dot: "bg-thinking" },
  running: { label: "Running", dot: "bg-working" },
  waiting: { label: "Needs approval", dot: "bg-waiting" },
};

/** Distance from an end of the log for filling, paging down and short logs. */
const EDGE = 160;

/**
 * How long after a reply ends its last words may still be flowing in, with
 * what shows below them, in milliseconds.
 */
const TRAIL = 1000;

/** How long the message a link opened stays marked once in sight, in milliseconds. */
const LINK_MARKED = 4000;

const NONE_CLIPPED: ReadonlySet<string> = new Set();
const NO_SHOTS: ReadonlyMap<string, Shot> = new Map();
const NONE_SENT: readonly PendingSend[] = [];

/** The key of an open question among those of the log's entries. */
const askKey = ({ request_id: id }: AskRequest) => `ask:${id}`;

/** The message a link asked for, or none, as this chat last opened it. */
interface Visit {
  readonly sessionId: bigint;
  /** What the message goes by; null when the chat is open without one. */
  readonly cursor: bigint | null;
  /** The chat was already in view, and stays so until the message shows. */
  readonly opened: boolean;
  /** `done` once the message is no longer marked, or was given up on. */
  readonly stage: "seeking" | "found" | "done";
}

/**
 * Pixels between the bottom of the view and the latest there is to read: the
 * first open question, however long its card, or else the end of the log.
 * Not positive while that question is in view, which nothing may cover.
 */
function latestGap(element: HTMLElement): number {
  const ask = element.querySelector('[data-slot="ask"]');
  return ask === null
    ? bottomGap(element)
    : ask.getBoundingClientRect().top -
        element.getBoundingClientRect().top -
        element.clientHeight;
}

/** The runway is room to scroll, not loaded history. */
function runwayHeight(runway: HTMLElement | null): number {
  return runway?.getBoundingClientRect().height ?? 0;
}

/** How much real content could scroll without paging buttons sharing the pane. */
function scrollRange(element: HTMLElement, runway: number): number {
  const pane = element.parentElement?.clientHeight ?? 0;
  const content = Math.ceil(element.scrollHeight - runway);
  return content - Math.max(element.clientHeight, pane);
}

/** Look ahead only as the reader scrolls up, not on opening or filling. */
function nearStart(
  element: HTMLElement,
  runway: HTMLElement | null,
  scrolling = false,
): boolean {
  const edge =
    scrolling && runway !== null
      ? Math.max(EDGE, 1.5 * element.clientHeight)
      : EDGE;
  return element.scrollTop - runwayHeight(runway) < edge;
}

/** How much of the view's top lies under the chat's header, in pixels. */
function covered(scroller: HTMLElement): number {
  return Number.parseFloat(getComputedStyle(scroller).scrollPaddingTop) || 0;
}

/**
 * Scrolls `entry` to the middle of the view below the header, or to its start
 * when taller than that.
 */
function center(scroller: HTMLElement, entry: Element) {
  const { top, height } = entry.getBoundingClientRect();
  const start = covered(scroller);
  scroller.scrollTop +=
    top -
    scroller.getBoundingClientRect().top -
    start -
    Math.max(0, (scroller.clientHeight - start - height) / 2);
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

/** Something the log could not show, over its edge, with what to do about it. */
function LogNotice({
  text,
  children,
}: {
  readonly text: string;
  /** The buttons. */
  readonly children: ReactNode;
}) {
  return (
    <p
      className="
        pointer-events-auto flex items-center gap-2 rounded-full
        bg-surface-raised py-1 pr-1 pl-3 text-sm text-foreground shadow-sm
      "
    >
      <CircleAlert
        aria-hidden="true"
        className="size-4 shrink-0 text-destructive"
      />
      <span role="alert">{text}</span>
      {children}
    </p>
  );
}

/** A page of the log that did not load, with a way to ask again. */
function LoadFailed({
  what,
  onRetry,
}: {
  readonly what: "earlier" | "newer";
  readonly onRetry: () => void;
}) {
  return (
    <LogNotice text={`Could not load ${what} messages`}>
      <Button
        variant="ghost"
        size="sm"
        className="rounded-full"
        aria-label={`Retry loading ${what} messages`}
        onClick={onRetry}
      >
        Retry
      </Button>
    </LogNotice>
  );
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

/** Whether a message with images has a caption to show. */
function worded({ text }: { readonly text: string }): boolean {
  return text.trim() !== "";
}

function StatusLine({ status }: { readonly status: ActivityState }) {
  return (
    <span
      className="
        flex max-w-full shrink-0 items-center gap-2
        max-sm:gap-1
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

/** On a phone, let a status that wraps use the space below the avatar. */
function HeadingLines({
  avatar,
  title,
  subtitle,
  status,
}: {
  readonly avatar: ReactNode;
  readonly title: ReactNode;
  readonly subtitle: ReactElement | null;
  readonly status: ActivityState | null;
}) {
  return (
    <>
      <span
        className={cn(
          "shrink-0",
          subtitle && status && "max-sm:self-start max-sm:pt-1",
        )}
      >
        {avatar}
      </span>
      <span className="flex min-w-0 flex-col">
        {title}{" "}
        {subtitle || status ? (
          <span
            className={cn(
              `
                flex min-w-0 items-center gap-x-2 text-xs font-normal
                text-muted-foreground
                max-sm:flex-wrap
              `,
              subtitle && "max-sm:-ml-8",
            )}
          >
            {subtitle ? (
              <span
                className="
                  flex min-w-0 items-center gap-1
                  max-sm:ml-8
                "
              >
                {subtitle}
              </span>
            ) : null}{" "}
            {status && <StatusLine status={status} />}
          </span>
        ) : null}
      </span>
    </>
  );
}

function GroupParticipants({
  participants,
  status,
}: {
  readonly participants: readonly Participant[];
  readonly status: ActivityState | null;
}) {
  return (
    <DetailList
      title="Participants"
      label="Participants"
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
            <BotAvatar name={name || "Unknown bot"} botId={id} size="lg" />
          }
          name={label}
          badge={index === 0 ? "Lead" : null}
        />
      ))}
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
  readonly engine: Pick<Engine, "deviceId" | "key" | "log">;
  /** Entries after this cursor arrived live; null while not online. */
  readonly cutoff: bigint | null;
  /** Entries after this cursor arrive in sight; null while none can. */
  readonly arrivals: bigint | null;
  /** Report only the mount of a fresh message from this device. */
  readonly onSendMount: (entry: HTMLLIElement | null) => void;
  /** When entries that arrived live came in. */
  readonly receipts: Receipts;
  /**
   * Keys of the items whose end may lie past the loaded older messages: no
   * progress, no decision.
   */
  readonly clipped: ReadonlySet<string>;
  /** Opens the Quick actions of the message with that key, `text` as shown. */
  readonly onQuickActions: (
    event: MessageMenuEvent,
    text: string,
    key: string,
  ) => void;
}

interface EntryProps extends LogProps, Omit<RowView, "key" | "day"> {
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
  resending,
  start,
  end,
  prompted,
  cutoff,
  arrivals,
  onSendMount,
  receipts,
  clipped,
  shots,
  linked,
  onQuickActions,
}: EntryProps) {
  // What its leading mentions are read with; text to or from an import and a
  // bot's own words in a direct chat have none.
  const readers =
    item.type === "user"
      ? readersOf(item.text, item.botId, mentionable)
      : participants;
  const openActions = (event: MessageMenuEvent, text: string) => {
    onQuickActions(event, shownMentions(text, readers), item.key);
  };
  // Paging may bring an entry back, and a background tab would play all it
  // missed at once: neither arrives.
  const arrives = (key: string) =>
    arrivals !== null &&
    BigInt(key) > arrivals &&
    receipts.at(key, false) === undefined &&
    document.visibilityState !== "hidden";
  const original =
    item.type === "import_user" || item.type === "import_assistant";
  // Before the receipt below, which marks the entry as seen.
  const [fresh] = useState(() => !original && arrives(item.key));
  const arriving = fresh && arrivals !== null;
  // An import did not arrive live. Keep each source time, even for two
  // consecutive messages of one speaker, and never guess a missing time.
  const [time, setTime] = useState(() =>
    original
      ? item.createdAtMs === 0
        ? undefined
        : item.createdAtMs
      : receipts.at(item.key, cutoff !== null && BigInt(item.key) > cutoff),
  );
  // A message sent from here keeps the time it was sent at, last retry
  // included, and is no news once it has its event.
  if (pending !== undefined && time !== pending.sentAtMs) {
    setTime(pending.sentAtMs);
  }
  useLayoutEffect(() => {
    if (!original && time !== undefined) {
      receipts.at(item.key, true, time);
    }
  }, [receipts, original, item.key, time]);
  switch (item.type) {
    case "import_user":
    case "user": {
      const actor = original ? "you" : actorName(item.actorId, engine);
      // A node command stays plain text, exactly as the engine reads it.
      const command = item.type === "user" && item.command;
      const caption =
        item.images === 0 || (original ? item.text !== "" : worded(item));
      // In a group the bots asked show: those its leading mentions name, else
      // the lead. In a direct chat they do only with a guest among them.
      const to =
        (readers && addresseesOf(item.text, readers)) ??
        (group || speaker(item.botId) !== bot ? nameOf(item.botId) : null);
      return (
        <UserMessage
          ref={arriving && actor === "you" ? onSendMount : undefined}
          engine={engine}
          cursor={BigInt(item.key)}
          text={caption ? item.text : null}
          images={item.images}
          previews={pending?.images}
          from={actor === "you" ? null : actor}
          to={to}
          start={start}
          end={end}
          arriving={arriving}
          literal={original || command}
          command={command}
          participants={readers}
          linked={linked}
          onQuickActions={openActions}
        >
          {pending?.state === "failed" && resending !== null ? (
            <NotSent
              problem={pending.problem}
              online={resending.online}
              onRetry={() => {
                resending.retry(pending);
              }}
              onEdit={() => {
                resending.edit(pending);
              }}
              onDiscard={() => {
                resending.discard(pending);
              }}
            />
          ) : (!original && !end) || time === undefined ? null : pending ===
            undefined ? (
            <ReceiptTime time={time} original={original} />
          ) : (
            <Sending since={pending.sentAtMs} />
          )}
        </UserMessage>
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
          prompted={prompted}
          time={end ? time : undefined}
          named={group || by !== bot}
          participants={participants}
          live={cutoff !== null && BigInt(item.key) > cutoff}
          arriving={arriving}
          linked={linked}
          onQuickActions={openActions}
        />
      );
    }
    case "import_assistant":
    case "images": {
      const by = speaker(item.botId);
      const named = group || by !== bot;
      const caption = original ? item.text !== "" : worded(item);
      return (
        <li
          className={cn(
            `
              flex gap-2 pr-8
              sm:gap-3 sm:pr-24
              lg:gap-2 lg:pr-10
            `,
            start && (prompted ? "mt-1" : "mt-4"),
            start && !prompted && "sm:max-lg:mt-6",
          )}
        >
          <Lane
            named={named}
            arriving={arriving}
            className="
              pt-1
              lg:pt-0
            "
          >
            {start ? (
              <BotAvatar name={by.name} botId={by.id} size="thread" />
            ) : null}
          </Lane>
          <Arrival
            arriving={arriving}
            className="flex min-w-0 flex-1 flex-col items-start gap-1"
          >
            {start ? (
              <span
                className={cn(
                  named ? "px-1 text-xs text-muted-foreground" : "sr-only",
                )}
              >
                {nameOf(item.botId)}
              </span>
            ) : null}
            {item.images === 0 ? null : (
              <ImageGallery
                engine={engine}
                cursor={BigInt(item.key)}
                count={item.images}
                linked={linked && !caption}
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
            {(original || end) && time !== undefined ? (
              <ReceiptTime time={time} original={original} />
            ) : null}
          </Arrival>
        </li>
      );
    }
    // Everything else sits in the bot's lane, past the avatars' (Lane). A tool
    // call that opens the bot's messages shows who speaks, as a reply does.
    case "tool": {
      const by = speaker(item.botId);
      const named = group || by !== bot;
      return (
        <li
          data-slot="tool-calls"
          className={cn(
            // The group's line and the calls in it need a phone's full width.
            `
              flex gap-2
              sm:gap-3 sm:pr-24
              lg:gap-2 lg:pr-10
            `,
            start && (prompted ? "mt-1" : "mt-4"),
            start && !prompted && "sm:max-lg:mt-6",
          )}
        >
          {/* Beside the name where one shows, else centered on the calls'
              line. */}
          <Lane
            named={named}
            arriving={arriving}
            className={cn(
              named
                ? `
                  pt-1
                  lg:pt-0
                `
                : `
                  flex h-8 items-center
                  pointer-coarse:h-11
                `,
            )}
          >
            {start ? (
              <BotAvatar name={by.name} botId={by.id} size="thread" />
            ) : null}
          </Lane>
          {/* A group of calls never moves as it first shows. */}
          <Arrival
            arriving={arriving}
            effect="fade"
            className="flex min-w-0 flex-1 flex-col items-start gap-1"
          >
            {start ? (
              <span
                className={cn(
                  named ? "px-1 text-xs text-muted-foreground" : "sr-only",
                )}
              >
                {nameOf(item.botId)}
              </span>
            ) : null}
            <ToolCallGroup
              tools={tools}
              clipped={clipped}
              shots={shots}
              arrives={arrives}
            />
          </Arrival>
        </li>
      );
    }
    case "approval":
      return approving === null ? null : (
        <li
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
        </li>
      );
    case "ask":
      return (
        <li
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
              actor={actorName(item.actorId, engine)}
            />
          </Arrival>
        </li>
      );
    case "outcome":
      // A result follows the command that asked for it, so it sits close.
      return (
        <li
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
        </li>
      );
    case "automation":
      return (
        <AutomationNote
          kind={item.kind}
          text={handoffText(item.kind, item.text, labels)}
          time={time}
          failed={item.replyFailed}
          group={group}
          linked={linked}
          arriving={arriving}
        />
      );
    case "notice":
      return (
        <NoticeStack
          notices={notices}
          labels={labels}
          places={places}
          group={group}
          sender={
            signed(item, { group, speaker, bot })
              ? { bot: speaker(item.by), name: nameOf(item.by) }
              : null
          }
          start={start}
          prompted={prompted}
          arriving={arriving}
        />
      );
    case "note":
      return (
        <li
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
        </li>
      );
  }
});

/**
 * Some rows of the log with their dates. An event of the chat renders only the
 * rows it changes, and what it costs does not grow with the log.
 */
const Entries = memo(function Entries({
  rows,
  shared,
  approving,
  resending,
  shots,
  linkedKey,
  lastSent,
}: Pick<EntryProps, "approving" | "resending" | "shots"> & {
  readonly rows: readonly RowView[];
  readonly shared: LogProps;
  /** The key of the message a link just opened. */
  readonly linkedKey: string | null;
  /** Stands for `arrivals` among the messages that wait for their events. */
  readonly lastSent: bigint;
}) {
  return rows.map(({ key, day, ...row }) => {
    const { item, pending } = row;
    return (
      <Fragment key={key}>
        {day === undefined ? null : <DayDivider time={day} />}
        <Entry
          {...shared}
          {...row}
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
            item.type === "tool" || item.type === "approval" ? shots : NO_SHOTS
          }
          linked={item.key === linkedKey}
        />
      </Fragment>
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
  compose = false,
  prefills = 0,
  unsent = false,
  visible = true,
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
}) {
  const engine = useLive(settledEngine);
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
  const scroller = useRef<HTMLDivElement>(null);
  const runway = useRef<HTMLDivElement>(null);
  const log = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLOListElement>(null);
  const latestSend = useRef<HTMLLIElement | null>(null);
  const onSendMount = useCallback((entry: HTMLLIElement | null) => {
    if (entry !== null) latestSend.current = entry;
  }, []);
  const following = useRef(true);
  const [follower] = useState(() => new EndFollower());
  // Until when the end moves away bit by bit, as a reply is written; until
  // when what moves it is a send, which also changes the message field; and
  // whether this chat's end was reached before, so nothing moves on opening.
  const flowing = useRef(0);
  const sending = useRef(0);
  const settled = useRef(false);
  // The entries at the top of the view, kept in place when others come or go.
  const anchors = useRef<readonly Anchor[]>([]);
  const shownKeys = useRef<readonly string[]>([]);
  const lastTop = useRef(0);
  // Where its end was then. A reader near that is to see what came in since,
  // however tall it is.
  const lastEnd = useRef(0);
  // The view's size as last followed or corrected; null before the first time.
  const fitted = useRef<{
    readonly width: number;
    readonly height: number;
  } | null>(null);
  // Filling space never moves the window away from its latest messages.
  // A button steps one page only; scrolling can keep going in that direction.
  const heading = useRef<"fill" | "older" | "newer" | null>("fill");
  const [short, setShort] = useState(false);
  // A folded page can add no height at all, even at the end of the runway.
  const [stalled, setStalled] = useState(false);
  // The events shown when more was last asked for: one view asks only once.
  const asked = useRef<readonly ChatEvent[] | null>(null);
  // Asked back to the latest messages, which may still have to load.
  const jumping = useRef(false);
  // The message the address names, and whether the log has yet to go to it.
  const named = useRef<bigint | string | null>(null);
  const landing = useRef(false);
  // That message once gone to, kept in the middle while the layout around it
  // settles, until the reader scrolls or its mark goes; with the heights it
  // was centered at, which tell a scroll by the reader from one by layout.
  const centered = useRef<{
    readonly key: string;
    readonly view: number;
    readonly content: number;
  } | null>(null);
  // A correction alone must not ask again, even when a page adds no height.
  const armed = useRef({ older: true, newer: true });
  const [receipts] = useState(() => new Receipts());
  const [leads] = useState(() => new GroupLeads());
  // What each event makes anew goes through these, for the rows' sake.
  const [kept] = useState(() => ({
    bots: new Kept<readonly Bot[]>(),
    mentionable: new Kept<readonly Participant[]>(),
    accounts: new Kept<ReadonlyMap<number, string>>(),
    places: new Kept<ReadonlyMap<number, Place> | null>(),
    live: new Timeline(),
    loaded: new Timeline(),
    settled: new KeptList<Item>(),
    sent: new Timeline(),
    clipped: new Kept<ReadonlySet<string>>(),
    breaks: new Kept<ReadonlyMap<string, number>>(),
    keys: new Kept<readonly string[]>(),
    groups: new RowGroups(),
  }));
  const [awayFrom, setAwayFrom] = useState<bigint | null>(null);
  const away = awayFrom === bot.sessionId;
  const title = room?.title ?? bot.name;
  const bots = useMemo(() => kept.bots.of(engine.bots), [kept, engine.bots]);
  // Whom a message can name, the chat's bots first. Not from the whole room,
  // which is another with each activity in it: every row shows again for
  // other participants.
  const members = room?.members;
  const mentionable = useMemo(
    () => kept.mentionable.of(participantsOf(bot.id, members ?? [], bots)),
    [kept, members, bot.id, bots],
  );
  // The group's bots by name, the lead first; none in a direct chat.
  const participants = useMemo(() => membersOf(mentionable), [mentionable]);
  const group = participants !== undefined;
  const groupAvatar = useMemo(
    () =>
      participants && (
        <ChatAvatar
          names={participants.map(({ name }) => name || "Unknown bot")}
          botIds={participants.map(({ id }) => id)}
          large
        />
      ),
    [participants],
  );
  const labels = useMemo(() => botLabels(bots), [bots]);
  const accounts = ai?.state?.accounts;
  const accountLabels = useMemo(
    () =>
      kept.accounts.of(
        displayLabels(
          accounts ?? [],
          ({ provider, label }) =>
            `${providerNames[provider]} account ${label}`,
        ),
      ),
    [kept, accounts],
  );
  // The bot a message is to or from. A direct chat's own one also stands for
  // a bot that is not known.
  const speaker = useCallback(
    (botId: bigint): Bot => {
      const id = Number(botId);
      if (id === bot.id || (participants === undefined && id === 0)) {
        return bot;
      }
      const name = bots.find((entry) => entry.id === id)?.name ?? "Unknown bot";
      return { id, name, sessionId: bot.sessionId };
    },
    [participants, bot, bots],
  );
  const nameOf = useCallback(
    (botId: bigint): string => {
      const { id } = speaker(botId);
      return participants === undefined && id === bot.id
        ? bot.name
        : (mentionable.find((participant) => participant.id === id)?.label ??
            "Unknown bot");
    },
    [participants, mentionable, speaker, bot],
  );
  // The parts of the engine its rows show: the engine itself is another with
  // each event, and only an approval needs more than what never changes.
  const { deviceId, key, log: generation, status: connection } = engine;
  const source = useMemo(
    () => ({
      deviceId,
      key,
      ...(generation === undefined ? {} : { log: generation }),
    }),
    [deviceId, key, generation],
  );
  const { nodes, devices, tree, decide, refresh } = engine;
  const places = useMemo(() => {
    if (tree === undefined) {
      return kept.places.of(null);
    }
    const { hiddenChat } = archiveIndex(tree.folders);
    return kept.places.of(
      new Map(
        tree.chats.map((chat) => [
          chat.id,
          { title: chat.title, open: !hiddenChat(chat) },
        ]),
      ),
    );
  }, [kept, tree]);
  const approving = useMemo<ApprovalEngine>(
    () => ({
      status: connection,
      deviceId,
      key,
      bots,
      nodes,
      devices,
      ...(tree === undefined ? {} : { tree }),
      decide,
      refresh,
    }),
    [connection, deviceId, key, bots, nodes, devices, tree, decide, refresh],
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
  const history = useChatHistory(engine, bot.sessionId, histories, linkCursor);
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
      return { items: loaded, clipped: NONE_CLIPPED };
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
  const { items, dated } = useMemo(() => {
    if (sent.length === 0) {
      return { items: logged, dated: history.events };
    }
    const events = sentEvents(sent, deviceId, bot, mentionable);
    return {
      items: [...logged, ...kept.sent.of(events, bot.sessionId, mentionable)],
      dated: [...history.events, ...events],
    };
  }, [kept, logged, history.events, sent, deviceId, bot, mentionable]);
  // Each opening of a link goes to its message and marks it once, updated
  // during render like the stretch above.
  const [visit, setVisit] = useState<Visit>(() => ({
    sessionId: bot.sessionId,
    cursor: linkCursor,
    opened: false,
    stage: "seeking",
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
      ? `ask:${destination.target}`
      : null;
  const linkedKey = linked?.key ?? question;
  const goal = linkCursor ?? question;
  // Where a new local day starts, dated by each entry's event.
  const breaks = useMemo(
    () => kept.breaks.of(dayBreaks(items, dated)),
    [kept, items, dated],
  );
  const loadedRows = useMemo(
    () => rowsOf(items, breaks, leads),
    [items, breaks, leads],
  );
  // The latest first, so the pane never waits for a long log; not where a
  // link goes, which may be anywhere in it.
  const {
    shown: rows,
    earlier: joining,
    showEarlier,
  } = useLatestRows(loadedRows, bot.sessionId, goal !== null || history.newer);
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
  const keys = useMemo(
    () =>
      kept.keys.of([
        ...rows.flatMap(({ item: { key } }) => [
          ...(breaks.has(key) ? [dayKey(key)] : []),
          key,
        ]),
        ...(asksShown ? asks.map(askKey) : []),
      ]),
    [kept, rows, breaks, asks, asksShown],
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
  });
  const composer = useRef<ComposerHandle>(null);
  const { open: openActions, menu: actionsMenu } = useQuickActions();
  const { copyLink, feedback: linkFeedback } = useMessageLink();
  // The log as shown, for what a row asks of it only once it is pressed.
  const pressed = useRef({ items, events: history.events });
  useLayoutEffect(() => {
    pressed.current = { items, events: history.events };
  }, [items, history.events]);
  const openMessageActions = useCallback(
    (event: MessageMenuEvent, shown: string, entry: string) => {
      // A long press takes the place of the browser's own, which selects text.
      const held = "touches" in event ? event.currentTarget : null;
      openActions(event, () => {
        // The Markdown as written, with leading mentions named and hidden
        // characters spelled out as code points the way the bubble shows them.
        const text = reveal(shown)
          .map((segment) => (segment.hidden ? segment.code : segment.text))
          .join("");
        // Of two parts of a cut reply that read as the same cursor, the link
        // would open the later one: the other has none.
        const cursor = BigInt(entry);
        const { items: all, events } = pressed.current;
        const own =
          !isPendingId(cursor) && messageAt(all, events, cursor)?.key === entry;
        return [
          { label: "Copy message", icon: Copy, copy: text },
          ...(own
            ? [
                {
                  label: "Copy message link",
                  icon: Link2,
                  onSelect: () => {
                    copyLink(messageUrl(bot.sessionId, cursor));
                  },
                },
              ]
            : []),
          ...(held === null
            ? []
            : [
                {
                  label: "Select text",
                  icon: TextSelect,
                  onSelect: () => {
                    // Out of the message field first: while it has the focus,
                    // the browser may not treat the selection as the page's.
                    held.focus({ preventScroll: true });
                    document.getSelection()?.selectAllChildren(held);
                  },
                },
              ]),
          {
            label: "Quote reply",
            icon: MessageSquareQuote,
            onSelect: () => {
              composer.current?.quote(text);
            },
          },
        ];
      });
    },
    [openActions, copyLink, bot.sessionId],
  );

  const { retrySend, discardSend } = engine;
  const resending = useMemo<Resending>(() => {
    // The button goes away; the log keeps the keyboard's place.
    const leave = () => {
      scroller.current?.focus({ preventScroll: true });
    };
    return {
      online,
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
  }, [online, retrySend, discardSend]);

  const { confirmed } = engine;
  const groups = useMemo(() => {
    const chat = { group, speaker, bot };
    return kept.groups.of(
      rows.map(({ item, index, tools, notices, id }) => {
        const before = items[index - 1];
        const after = items[index + 1];
        const day = breaks.get(item.key);
        return {
          key: confirmed?.get(id) ?? id,
          item,
          tools,
          notices,
          day,
          // A new day starts a new group.
          start: day !== undefined || !sameAuthor(item, before, chat),
          end:
            after === undefined ||
            breaks.has(after.key) ||
            !sameAuthor(item, after, chat),
          // A plain reminder only notifies, as most notices do; the others
          // start the turn that follows them.
          prompted:
            (before?.type === "automation" && before.kind !== "reminder") ||
            (before?.type === "notice" && before.woke),
          pending: sent.find((message) => String(message.id) === item.key),
        };
      }),
    );
  }, [kept, rows, items, breaks, confirmed, sent, group, speaker, bot]);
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
      receipts,
      clipped,
      onQuickActions: openMessageActions,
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
      receipts,
      clipped,
      openMessageActions,
    ],
  );

  const lastAsk = asks.at(-1);
  const submitAsk = async (submission: Submission) => {
    if (asking === undefined || !online) {
      throw new Error("Not connected. Your answer is kept here; try again.");
    }
    await asking.submit(submission);
  };

  const activity = activityOf(live);
  // The replies open at once: one per bot a message went to.
  const replies = openReplies(live);
  const reply = replies.at(-1) ?? null;
  // The chat's own bots can ask for a secret there, a guest cannot.
  const ownReplies = replies.filter(({ botId }) =>
    participants === undefined
      ? speaker(botId) === bot
      : participants.some(({ id }) => id === Number(botId)),
  );
  const state =
    asks.length > 0 && activity !== "waiting"
      ? { label: "Needs your answer", dot: "bg-waiting" }
      : activity === "idle"
        ? null
        : activityStates[activity];
  // A group says which of its bots are replying, as a chat with a guest does.
  const status =
    state !== null &&
    (group || replies.some(({ botId }) => speaker(botId) !== bot)) &&
    activity === "replying" &&
    asks.length === 0 &&
    reply !== null
      ? {
          ...state,
          label: `${new Intl.ListFormat("en").format(
            replies.map((open) => nameOf(open.botId)),
          )} ${replies.length > 1 ? "are" : "is"} replying`,
        }
      : state;
  // An empty chat reads from the top; it follows the end only once there is
  // a message to show there, and none a link asked for still to come.
  const pinBottom = (items.length > 0 || asks.length > 0) && !veiled;
  const pinned = useRef(pinBottom);

  useEffect(() => {
    pinned.current = pinBottom;
  }, [pinBottom]);

  // Behind a message sent and a reply being written, the thread glides to its
  // end. What was read stays put first, so rows that came or went above never
  // add to the way there, and rows that a thread shorter than the view pushed
  // up do.
  const followEnd = useCallback(
    (
      element: HTMLElement,
      shown: readonly string[],
      { smooth = true, pushed = false } = {},
    ) => {
      const now = performance.now();
      const view = fitted.current;
      const soft =
        smooth &&
        settled.current &&
        (follower.running || now < flowing.current || now < sending.current) &&
        view?.width === element.clientWidth &&
        (view.height === element.clientHeight || now < sending.current);
      const rows = list.current;
      const shift =
        rows !== null && (soft || follower.running)
          ? anchorShift(element, rows.children, shown, anchors.current)
          : 0;
      settled.current = true;
      follower.follow(element, rows, soft, { shift, pushed });
    },
    [follower],
  );

  // Tells whether the reader is at the end, from how far the log `moved` since
  // it was last looked at, and returns how much of that was their doing. If it
  // `changed` its size meanwhile, a moment of being shorter may have taken it
  // up, which WebKit lets show between two frames and even within a commit:
  // that was no reader, unless there was an input to go up.
  const heed = useCallback(
    (element: HTMLElement, moved: number, changed: boolean): number => {
      if (moved < 0 && changed && following.current && !follower.leaving) {
        return 0;
      }
      follower.giveWay(moved);
      const gap = lastEnd.current - lastTop.current - moved;
      following.current =
        !follower.turned &&
        !history.newer &&
        centered.current === null &&
        (nearEnd(element, gap) || (moved === 0 && following.current));
      return moved;
    },
    [follower, history.newer],
  );

  const step = (direction: "older" | "newer") => {
    centered.current = null;
    heading.current = null;
    armed.current = { older: true, newer: true };
    asked.current = history.events;
    if (direction === "older") {
      history.loadOlder();
    } else {
      history.loadNewer();
    }
    scroller.current?.focus({ preventScroll: true });
  };

  const jumpToLatest = () => {
    centered.current = null;
    heading.current = "fill";
    armed.current = { older: true, newer: true };
    asked.current = null;
    setAwayFrom(null);
    const element = scroller.current;
    if (history.newer) {
      // Followed once the latest messages take their place.
      jumping.current = true;
      history.jumpToLatest();
    } else if (element !== null) {
      following.current = true;
      settled.current = true;
      follower.follow(element, list.current, true);
      lastTop.current = element.scrollTop;
      lastEnd.current = endOf(element);
    }
  };

  // Marked for a while from when the page is in sight: a link may open in a
  // background tab.
  useEffect(() => {
    if (visit.stage !== "found") {
      return;
    }
    let timer: number | undefined;
    const start = () => {
      if (timer === undefined && document.visibilityState !== "hidden") {
        timer = window.setTimeout(() => {
          setVisit((now) => (now === visit ? { ...now, stage: "done" } : now));
        }, LINK_MARKED);
      }
    };
    start();
    document.addEventListener("visibilitychange", start);
    return () => {
      document.removeEventListener("visibilitychange", start);
      window.clearTimeout(timer);
    };
  }, [visit]);

  // Tool calls the reader opened are closed again once they leave the chat:
  // for another one, the list of a narrow screen, the settings, or another
  // tab or app. Losing only the focus is not leaving.
  const settings = useRouteParam("settings") !== null;
  useLayoutEffect(() => {
    foldToolCalls(list.current);
  }, [bot.sessionId, visible, settings]);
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
  }, []);

  // Another chat opens at its latest message.
  useLayoutEffect(() => {
    named.current = null;
    landing.current = false;
    centered.current = null;
    following.current = true;
    anchors.current = [];
    lastTop.current = scroller.current?.scrollTop ?? 0;
    lastEnd.current = scroller.current === null ? 0 : endOf(scroller.current);
    heading.current = "fill";
    asked.current = null;
    jumping.current = false;
    armed.current = { older: true, newer: true };
    flowing.current = 0;
    sending.current = 0;
    settled.current = false;
    return () => {
      follower.reset();
    };
  }, [bot.sessionId, follower]);

  // Who turned back a little from a reply that is over by now, and is still
  // near the end, follows what comes next.
  const forgetTurn = useCallback(() => {
    if (performance.now() >= flowing.current) {
      follower.forget();
    }
  }, [follower]);

  const writing = watching && reply !== null;
  useLayoutEffect(() => {
    if (!writing) {
      return;
    }
    forgetTurn();
    flowing.current = Infinity;
    follower.setWriting(true);
    return () => {
      flowing.current = performance.now() + TRAIL;
      follower.setWriting(false);
    };
  }, [bot.sessionId, writing, follower, forgetTurn]);

  // Another message named in the address is gone to once it shows; the chat
  // named without one, as when picked in the list or on Back, opens at its
  // latest message again. "Jump to latest" is already on its way there.
  useLayoutEffect(() => {
    if (named.current !== goal) {
      named.current = goal;
      landing.current = goal !== null;
      if (goal === null && !following.current && !jumping.current) {
        jumpToLatest();
      }
    }
  });

  // Goes to the message a link asked for, once. Else follows the end at the
  // latest message; anywhere else, the entries in view stay put while pages
  // come in above or below and old ones go.
  useLayoutEffect(() => {
    const element = scroller.current;
    if (element === null) {
      return;
    }
    const entries = list.current?.children;
    const sent = latestSend.current;
    latestSend.current = null;
    if (sent !== null) {
      sending.current = performance.now() + TRAIL;
    }
    if (linkedKey === null) {
      centered.current = null;
    }
    if (landing.current && linkedKey !== null && entries !== undefined) {
      const entry = entries.item(keys.indexOf(linkedKey));
      if (entry !== null) {
        follower.reset();
        landing.current = false;
        jumping.current = false;
        following.current = false;
        armed.current = { older: true, newer: true };
        center(element, entry);
        centered.current = {
          key: linkedKey,
          view: element.clientHeight,
          content: element.scrollHeight,
        };
        const gap = bottomGap(element);
        // A view that ends with the loaded messages fills from below.
        heading.current =
          history.newer &&
          gap < EDGE &&
          (!history.older || !nearStart(element, runway.current))
            ? "newer"
            : "fill";
        setAwayFrom(latestGap(element) > EDGE ? bot.sessionId : null);
        lastTop.current = element.scrollTop;
        lastEnd.current = endOf(element);
        shownKeys.current = keys;
        anchors.current = captureAnchors(element, entries, keys);
        // The keyboard goes on from the message, unless it is in use
        // elsewhere, such as in a dialog.
        const active = document.activeElement;
        if (
          active === null ||
          active === document.body ||
          element.contains(active)
        ) {
          entry
            .querySelector<HTMLElement>(
              '[aria-current], article[tabindex="-1"]',
            )
            ?.focus({ preventScroll: true });
        }
        return;
      }
    }
    forgetTurn();
    let pending = heed(element, pendingScroll(element, lastTop.current), true);
    if (jumping.current && !history.newer && centered.current === null) {
      jumping.current = false;
      heading.current = "fill";
      following.current = true;
      settled.current = false;
    }
    if (following.current && pinBottom) {
      pending = 0;
      // A question taller than the view just came: it reads from its start.
      const at = keys.findIndex(
        (key) => key.startsWith("ask:") && !shownKeys.current.includes(key),
      );
      const card = at === -1 ? null : (entries?.item(at) ?? null);
      followEnd(element, keys, {
        smooth: card === null,
        pushed: sent !== null,
      });
      if (card !== null) {
        const above =
          card.getBoundingClientRect().top -
          element.getBoundingClientRect().top -
          covered(element);
        if (above < 0) {
          element.scrollTop += above;
          following.current = nearEnd(element);
        }
      }
    } else if (entries !== undefined) {
      restoreAnchors(element, entries, keys, anchors.current);
      // Paged back to the latest message while at the end: follow again.
      if (!history.newer && !follower.turned && nearEnd(element)) {
        following.current = true;
      }
    }
    if (following.current) {
      setAwayFrom(null);
    }
    // The next event should see the reader's movement but not our correction.
    lastTop.current = element.scrollTop - pending;
    lastEnd.current = endOf(element);
    shownKeys.current = keys;
    anchors.current =
      entries === undefined ? [] : captureAnchors(element, entries, keys);
  }, [
    follower,
    followEnd,
    forgetTurn,
    heed,
    keys,
    pinBottom,
    history.newer,
    history.older,
    short,
    linkedKey,
    linkCursor,
    bot.sessionId,
  ]);

  // A small page can leave the reader at the same edge. Keep going only
  // that way. On reaching the live tail, only a fill is safe: a whole window
  // of events can take as little as one folded line.
  const pageAtEdge = useCallback(
    (element: HTMLElement) => {
      if (
        joining ||
        seeking === "loading" ||
        history.loading !== null ||
        asked.current === history.events
      ) {
        return;
      }
      if (!history.newer && heading.current === "newer") {
        heading.current = "fill";
      }
      // While both edges stay in reach, one scroll gets one page. A folded
      // page may not move either edge at all. The buttons can step again;
      // at the live end a fill can still use any space left in the window.
      if (
        heading.current !== null &&
        heading.current !== "fill" &&
        !armed.current[heading.current] &&
        scrollRange(element, runwayHeight(runway.current)) < EDGE
      ) {
        heading.current = history.newer ? null : "fill";
      }
      const direction = heading.current;
      if (direction === "newer") {
        if (history.failed !== "newer" && bottomGap(element) < EDGE) {
          asked.current = history.events;
          armed.current.newer = false;
          history.loadNewer();
        }
      } else if (
        direction !== null &&
        history.older &&
        history.failed !== "older" &&
        (direction === "fill" || armed.current.older) &&
        nearStart(element, runway.current, direction === "older")
      ) {
        if (direction === "fill") {
          if (!history.full) {
            asked.current = history.events;
            history.loadOlder("fill");
          }
        } else {
          asked.current = history.events;
          armed.current.older = false;
          history.loadOlder();
        }
      }
    },
    [history, joining, seeking],
  );

  useLayoutEffect(() => {
    const element = scroller.current;
    if (element !== null) {
      // With both edges in reach, changing direction to make room for
      // another scroll could just load the page the reader came from.
      const height = runwayHeight(runway.current);
      const reach = scrollRange(element, height);
      // What is loaded fills the view before it shows, and before any page.
      if (joining && reach < EDGE) {
        showEarlier();
        return;
      }
      setShort(reach < EDGE);
      setStalled(
        !joining && history.loading === null && element.scrollTop < height,
      );
      pageAtEdge(element);
    }
  }, [history.loading, joining, pageAtEdge, showEarlier]);

  // Keeps the latest message, or the one a link just opened, in view when the
  // pane appears or changes size, such as when the message field grows.
  useEffect(() => {
    const element = scroller.current;
    const content = log.current;
    if (
      element === null ||
      content === null ||
      typeof ResizeObserver === "undefined"
    ) {
      return;
    }
    // The reader just opened or closed a group of tool calls, or a call in
    // one, or a notice, or used a question's card, which may grow or shrink
    // with it: that is no new message, so the line they used stays in view.
    let toggled = false;
    let frame = 0;
    // The click, also from the keyboard, comes right before the line opens or
    // closes; past the frame after it, a resize is about something else.
    // `toggle` would not do: a group also fires it as leaving the chat closes
    // it.
    const onToggle = (event: MouseEvent) => {
      if (
        event.target instanceof Element &&
        event.target.closest(
          '[data-slot="tool-calls"] summary, [data-slot="notices"] summary, [data-slot="ask"]',
        ) !== null
      ) {
        toggled = true;
        centered.current = null;
        cancelAnimationFrame(frame);
        frame = requestAnimationFrame(() => {
          frame = requestAnimationFrame(() => {
            toggled = false;
          });
        });
      }
    };
    const observer = new ResizeObserver(() => {
      const entries = list.current?.children;
      let pending = pendingScroll(element, lastTop.current);
      if (pending !== 0) {
        centered.current = null;
      }
      pending = heed(element, pending, true);
      const kept = centered.current;
      const entry =
        kept === null
          ? null
          : (entries?.item(shownKeys.current.indexOf(kept.key)) ?? null);
      if (kept !== null && entry !== null) {
        center(element, entry);
        centered.current = {
          key: kept.key,
          view: element.clientHeight,
          content: element.scrollHeight,
        };
        following.current = false;
      } else if (following.current && pinned.current && !toggled) {
        pending = 0;
        followEnd(element, shownKeys.current);
      } else if (entries !== undefined) {
        restoreAnchors(element, entries, shownKeys.current, anchors.current);
      }
      // The end may have moved without a scroll.
      const atEnd = nearEnd(element);
      if (toggled || (kept === null && atEnd && !follower.turned)) {
        following.current = atEnd && !history.newer;
      }
      setShort(scrollRange(element, runwayHeight(runway.current)) < EDGE);
      setAwayFrom(
        !following.current && latestGap(element) > EDGE ? bot.sessionId : null,
      );
      lastTop.current = element.scrollTop - pending;
      lastEnd.current = endOf(element);
      fitted.current = {
        width: element.clientWidth,
        height: element.clientHeight,
      };
      if (entries !== undefined) {
        anchors.current = captureAnchors(element, entries, shownKeys.current);
      }
    });
    content.addEventListener("click", onToggle);
    observer.observe(element);
    observer.observe(content);
    // In a thread shorter than the view, only the list itself grows.
    if (!blank && list.current !== null) {
      observer.observe(list.current);
    }
    return () => {
      content.removeEventListener("click", onToggle);
      cancelAnimationFrame(frame);
      observer.disconnect();
    };
  }, [bot.sessionId, blank, history.newer, follower, followEnd, heed]);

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
              lg:mt-12
              chat-narrow:mt-20
            `,
        )}
        disabled={history.loading !== null}
        onClick={() => {
          step("older");
        }}
      >
        Load earlier messages
      </Button>
    ) : null;

  const showProfile = (opener: HTMLButtonElement) => {
    opener.focus({ preventScroll: true });
    profiles?.show(bot.id);
  };
  const pillStatus = status ? (
    <span className="flex shrink-0 text-xs font-normal text-muted-foreground">
      <StatusLine status={status} />
    </span>
  ) : null;
  const profileHint = "Open profile for";
  // The bot's name already stands for the chat it came with.
  const ownTitle = room === undefined || title === PRIMARY_TITLE ? null : title;
  const chat = (
    <section
      ref={paneRef}
      aria-hidden={details.open || undefined}
      aria-labelledby={headingId}
      className="relative flex min-h-0 flex-1 flex-col bg-background chat-pane"
    >
      <ChatHeader
        navigation={navigation}
        model={wide && recipient !== null ? chatAi.model : null}
        actions={headerActions}
      >
        <h2
          id={headingId}
          aria-label={group ? title : bot.name}
          className="
            min-w-0
            max-lg:flex-1
            lg:pointer-events-auto lg:flex
          "
        >
          {wide ? (
            participants === undefined ? (
              <HeadingPill
                hint={profileHint}
                popup
                disabled={!profiles?.online}
                onClick={showProfile}
                avatar={
                  <BotAvatar name={bot.name} botId={bot.id} size="header" />
                }
                title={bot.name}
                detail={ownTitle}
                status={pillStatus}
              />
            ) : (
              <HeadingPill
                ref={trigger}
                opens="Chat details"
                onClick={details.show}
                avatar={
                  <ChatAvatar
                    names={participants.map(
                      ({ name }) => name || "Unknown bot",
                    )}
                    botIds={participants.map(({ id }) => id)}
                  />
                }
                title={title}
                detail={participants.map(({ label }) => label).join(", ")}
                status={pillStatus}
              />
            )
          ) : participants === undefined ? (
            <Button
              variant="ghost"
              aria-haspopup="dialog"
              disabled={!profiles?.online}
              onClick={(event) => {
                showProfile(event.currentTarget);
              }}
              className="
                -mx-1 max-w-full gap-2 rounded-xl px-1 text-left text-foreground
                disabled:opacity-100
                sm:gap-3
              "
            >
              <span className="sr-only">{profileHint}</span>{" "}
              <HeadingLines
                avatar={
                  <BotAvatar name={bot.name} botId={bot.id} size="header" />
                }
                title={
                  <span className="flex items-center gap-1">
                    <span className="truncate text-lg font-semibold">
                      {bot.name}
                    </span>
                    <ChevronDown
                      aria-hidden="true"
                      className="size-4 shrink-0 text-muted-foreground"
                    />
                  </span>
                }
                subtitle={
                  ownTitle === null ? null : (
                    <span className="truncate">{ownTitle}</span>
                  )
                }
                status={status}
              />
            </Button>
          ) : (
            <Button
              variant="ghost"
              ref={trigger}
              onClick={details.show}
              className="
                -mx-1 max-w-full gap-2 rounded-xl px-1 text-left text-foreground
                cut-background
                sm:gap-3
              "
            >
              <HeadingLines
                avatar={
                  <span
                    className="
                      flex items-center justify-center
                      max-sm:h-8 max-sm:w-8
                      max-sm:*:scale-80
                    "
                  >
                    {groupAvatar}
                  </span>
                }
                title={
                  <bdi className="truncate text-lg font-semibold">{title}</bdi>
                }
                subtitle={
                  <>
                    {participants.length} bots
                    <ChevronRight
                      aria-hidden="true"
                      className="size-4 shrink-0"
                    />
                  </>
                }
                status={status}
              />{" "}
              <span className="sr-only">Chat details</span>
            </Button>
          )}
        </h2>
      </ChatHeader>
      {/* The AI's sign-in portals out; it stays out of the header. */}
      {chatAi.dialogs}
      {/* The room between the header and the composer, which keeps its full
          height: on a short view, such as a phone with its keyboard open,
          the log gives way, never the message field. */}
      <div className="flex min-h-0 flex-1 flex-col">
        {/* Paging state floats over the log's edges, so the composer never
            moves; what floats over the log stays within it. */}
        <div className="relative flex min-h-0 flex-1 flex-col overflow-hidden">
          {short ? earlier : null}
          {/* The scrolling log takes focus, so the keyboard can scroll it
              too. It is the containing block of what it positions, such as
              visually hidden names, so nothing in it reaches past it to
              scroll the page. */}
          <div
            ref={scroller}
            role="log"
            tabIndex={0}
            aria-label={
              group
                ? `Conversation in ${title}`
                : `Conversation with ${bot.name}`
            }
            aria-busy={reply !== null || opening || loadingMessages}
            onScroll={(event) => {
              const element = event.currentTarget;
              // A view of another size, as when a phone turns or its keyboard
              // opens, was moved by the layout, not the reader: the observer
              // is about to follow the end or put the reading place back.
              if (
                fitted.current !== null &&
                (fitted.current.width !== element.clientWidth ||
                  fitted.current.height !== element.clientHeight)
              ) {
                return;
              }
              const gap = bottomGap(element);
              const moved = pendingScroll(element, lastTop.current);
              // So was a log of another length, while it was followed.
              const changed = endOf(element) !== lastEnd.current;
              // Without a move the event is of a position set here, not the
              // reader's: the log may have grown since, which the observer
              // has yet to follow or correct.
              if (moved !== 0) {
                // With other heights the layout moved it: the observer
                // centers the message a link opened again.
                const kept = centered.current;
                if (
                  kept?.view === element.clientHeight &&
                  kept.content === element.scrollHeight
                ) {
                  centered.current = null;
                }
                if (heed(element, moved, changed) === 0) {
                  return;
                }
                const entries = list.current?.children;
                if (entries !== undefined) {
                  anchors.current = captureAnchors(element, entries, keys);
                }
              }
              lastTop.current = element.scrollTop;
              const latest =
                asksShown && asks.length > 0 ? latestGap(element) : gap;
              const showJump = !following.current && latest > EDGE;
              if (away !== showJump) {
                setAwayFrom(showJump ? bot.sessionId : null);
              }
              if (
                stalled &&
                element.scrollTop >= runwayHeight(runway.current)
              ) {
                setStalled(false);
              }
              if (short && moved > 0) {
                armed.current.older = true;
              }
              if (gap >= EDGE || moved < 0) {
                armed.current.newer = true;
              }
              // The reader is ahead of the rows still joining: no page yet.
              if (joining) {
                if (moved < 0 && nearStart(element, runway.current, true)) {
                  showEarlier();
                }
                return;
              }
              // Remember a reversal even during a request. Its result may
              // leave both ends in reach, without another scroll event.
              if (
                moved < 0 &&
                !following.current &&
                history.older &&
                history.failed !== "older" &&
                (!short || armed.current.older) &&
                nearStart(element, runway.current, true)
              ) {
                // On a long log, more upward movement after the page came
                // in is enough. Never require a trip back down to rearm.
                if (!short) {
                  armed.current.older =
                    history.loading !== "older" &&
                    asked.current !== history.events;
                }
                heading.current = "older";
              } else if (moved > 0 && gap < EDGE && armed.current.newer) {
                heading.current = "newer";
              } else {
                return;
              }
              pageAtEdge(element);
            }}
            className="
              peer relative flex min-h-0 flex-1 log-clear flex-col
              overflow-y-auto overscroll-contain px-3
              focus-visible:outline-none
              max-lg:focus-visible:inset-ring-2
              max-lg:focus-visible:inset-ring-ring
              sm:px-6
            "
          >
            {/* A fast scroll can move past the first loaded message before
                its page arrives, without ever losing the whole thread. */}
            {(history.older || joining) && !short ? (
              <div
                ref={runway}
                data-slot="history-runway"
                className="flex h-3/4 shrink-0 items-center justify-center"
              >
                {history.loading === "older" && !loadingMessages ? (
                  <span
                    aria-hidden="true"
                    className="text-xs text-muted-foreground"
                  >
                    Loading…
                  </span>
                ) : (
                  earlier
                )}
              </div>
            ) : null}
            {/* A touch screen that shows the chat alone at sm and up, such
                as a phone on its side, has little height once the keyboard
                is up: the last message sits almost at the log's bottom. */}
            <div
              ref={log}
              className="
                mx-auto flex w-full thread-width flex-1 flex-col overflow-y-clip
                py-3
                lg:log-clear-start lg:pb-8
                sm:max-lg:pointer-coarse:pb-1
                sm:max-lg:pointer-fine:py-6
              "
            >
              {blank ? (
                empty ? (
                  <div className="flex flex-1 items-center justify-center">
                    <div
                      className="
                        flex max-w-full flex-col items-center gap-3 text-center
                      "
                    >
                      {/* A short greeting, replayed for each empty chat:
                          the group's first bots, lead first, wave in turn;
                          a direct chat's bot is typing a hello. */}
                      <span
                        key={bot.sessionId.toString()}
                        data-slot="chat-greeting"
                        aria-hidden="true"
                        className="relative flex"
                      >
                        {participants === undefined ? (
                          <>
                            <BotAvatar
                              name={bot.name}
                              botId={bot.id}
                              size="lg"
                            />
                            <span
                              className="
                                absolute -top-3 -right-5 flex gap-1 rounded-full
                                rounded-bl-sm bg-bubble-other px-2 py-2
                                shadow-sm
                              "
                            >
                              {[0, 1, 2].map((dot) => (
                                <span
                                  key={dot}
                                  className="
                                    h-1 w-1 chat-greeting rounded-full
                                    bg-muted-foreground
                                  "
                                />
                              ))}
                            </span>
                          </>
                        ) : (
                          <span className="flex gap-2">
                            {participants.slice(0, 3).map((participant) => (
                              <span
                                key={participant.id}
                                className="flex chat-greeting"
                              >
                                <BotAvatar
                                  name={participant.name || "Unknown bot"}
                                  botId={participant.id}
                                  size="lg"
                                />
                              </span>
                            ))}
                          </span>
                        )}
                      </span>
                      <div className="flex max-w-full flex-col gap-0.5">
                        <p className="truncate text-base font-medium">
                          {group ? title : bot.name}
                        </p>
                        <p className="text-sm text-muted-foreground">
                          No messages yet
                        </p>
                      </div>
                    </div>
                  </div>
                ) : null
              ) : (
                <ol
                  ref={list}
                  data-asks={asks.length > 0 || undefined}
                  className={cn("mt-auto log-rows", veiled && "invisible")}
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
                      linkedKey={linkedKey}
                      lastSent={watch.lastSent}
                    />
                  ))}
                  {asks.map((request) => (
                    <AskEntry
                      key={askKey(request)}
                      request={request}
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
                  ))}
                </ol>
              )}
            </div>
          </div>
          {loadingMessages ? <MessageSkeleton named={group} /> : null}
          <LogEdges />
          <p role="status" className="sr-only">
            {opening
              ? "Opening the linked message"
              : history.loading === "older"
                ? "Loading earlier messages"
                : history.loading === "newer"
                  ? "Loading newer messages"
                  : loadingMessages
                    ? "Loading messages"
                    : lastAsk !== undefined
                      ? `${nameOf(BigInt(lastAsk.bot_id))} asks a question`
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
                pointer-events-none absolute inset-x-0 top-2 z-sticky flex
                flex-wrap justify-center gap-2 px-4
                lg:top-16
                chat-narrow:top-24
              "
            >
              {seeking === "failed" || seeking === "missing" ? (
                <LogNotice
                  text={
                    seeking === "failed"
                      ? "Could not load the linked message"
                      : "Could not find the linked message"
                  }
                >
                  <span className="flex">
                    {seeking === "failed" ? (
                      <Button
                        variant="ghost"
                        size="sm"
                        className="rounded-full"
                        aria-label="Retry loading the linked message"
                        onClick={() => {
                          // Keep the messages revealed by the failure in view.
                          setVisit({ ...visit, opened: true });
                          history.retryTarget?.();
                          // The button goes away; the log keeps the
                          // keyboard's place.
                          scroller.current?.focus({ preventScroll: true });
                        }}
                      >
                        Retry
                      </Button>
                    ) : null}
                    <Button
                      variant="ghost"
                      size="sm"
                      className="rounded-full"
                      onClick={() => {
                        landing.current = false;
                        setVisit({ ...visit, stage: "done" });
                        scroller.current?.focus({ preventScroll: true });
                      }}
                    >
                      Dismiss
                    </Button>
                  </span>
                </LogNotice>
              ) : null}
              {history.failed === "older" ? (
                <LoadFailed
                  what="earlier"
                  onRetry={() => {
                    asked.current = history.events;
                    if (heading.current === "fill" && !history.full) {
                      history.loadOlder("fill");
                    } else {
                      history.loadOlder();
                    }
                  }}
                />
              ) : null}
            </div>
          ) : null}
          {history.failed === "newer" || history.newer || away ? (
            <div
              className={cn(
                "pointer-events-none z-sticky flex flex-col",
                short ? "shrink-0" : "absolute inset-0",
              )}
            >
              <div
                className="
                  mt-auto flex shrink-0 flex-wrap items-center justify-center
                  gap-2 px-4
                "
              >
                {history.failed === "newer" ? (
                  <LoadFailed
                    what="newer"
                    onRetry={() => {
                      asked.current = history.events;
                      history.loadNewer();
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
                      step("newer");
                    }}
                  >
                    Load newer messages
                  </Button>
                ) : null}
                {/* Its own bubble says so, but that is out of view. */}
                {refused && (history.newer || away) ? (
                  <LogNotice text="A message was not sent">{null}</LogNotice>
                ) : null}
                {history.newer || away ? (
                  <Arrival arriving={visible} className="flex">
                    <Button
                      variant="secondary"
                      size="sm"
                      className="pointer-events-auto rounded-full shadow-sm"
                      onClick={() => {
                        jumpToLatest();
                        if (linkCursor !== null) {
                          // The address lets go of the message left behind.
                          navigate("chat", bot.sessionId.toString(), "replace");
                        }
                        // The button goes away; the log keeps the keyboard's
                        // place.
                        scroller.current?.focus({ preventScroll: true });
                      }}
                    >
                      <ArrowDown aria-hidden="true" className="size-4" />
                      Jump to latest
                    </Button>
                  </Arrival>
                ) : null}
              </div>
              {/* The room below them, which a very short log gives up first,
                  so they are not cut off at its top. */}
              <div aria-hidden="true" className="h-4" />
            </div>
          ) : null}
        </div>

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
                Could not load a bot&apos;s question.
              </p>
              <Button
                variant="outline"
                size="sm"
                aria-label="Retry loading the question"
                onClick={() => {
                  void asking.reload();
                }}
              >
                Retry
              </Button>
            </div>
          </div>
        ) : null}
      </div>

      <div
        className="
          flex shrink-0 flex-col px-3 pt-2 safe-bottom
          sm:px-6
          lg:pt-0
        "
      >
        {visible && online && engine.key !== ""
          ? ownReplies.map(({ botId, turn }) => {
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
        <Composer
          key={prefills}
          ref={composer}
          engine={engine}
          bot={bot}
          name={group ? title : bot.name}
          participants={mentionable}
          drafts={drafts}
          turn={reply?.turn ?? 0n}
          replies={replies.length}
          model={wide ? null : chatAi.model}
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
          onRecipient={address}
          autoFocus={compose}
          unsent={unsent}
          visible={visible && !details.open}
          log={scroller}
        />
      </div>
      {actionsMenu}
      {linkFeedback}
    </section>
  );

  return (
    <div className="relative flex min-h-0 flex-1 flex-col chat-container">
      {chat}
      {participants !== undefined ? (
        <ChatDetails
          open={details.open}
          title={title}
          avatar={groupAvatar}
          summary={<>{participants.length} bots</>}
          onBack={details.close}
          returnFocus={trigger}
        >
          <GroupParticipants participants={participants} status={status} />
        </ChatDetails>
      ) : null}
    </div>
  );
}
