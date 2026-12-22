import {
  ArrowDown,
  CircleAlert,
  Copy,
  Link2,
  MessageSquareQuote,
  Users,
} from "lucide-react";
import {
  useCallback,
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
import type { Bot, ChatEvent, ChatRoom, Engine } from "../connection";
import { BotAvatar } from "../bots/BotAvatar";
import { botLabels, displayLabels } from "../labels";
import { StepShots } from "../screen/shots";
import { messageUrl, navigate, useMessageCursor } from "../shell/navigation";
import { Button, cn, useQuickActions } from "../../ui";
import { AccountChoiceCard } from "./AccountChoiceCard";
import { actorName } from "./actors";
import { captureAnchors, restoreAnchors, type Anchor } from "./anchor";
import { settleArchive } from "./archive";
import { ApprovalCard } from "./ApprovalCard";
import { AutomationNote } from "./AutomationNote";
import { unanswered, useAccountChoices } from "./choices";
import { Composer, type ComposerHandle } from "./Composer";
import { DayDivider } from "./DayDivider";
import { dayBreaks, dayKey } from "./days";
import { messageAt } from "./linked";
import {
  participantsOf,
  recipientsOf,
  shownMentions,
  type Participant,
} from "./mention";
import { MessageText, type MessageMenuEvent } from "./MessageText";
import { Outcome } from "./Outcome";
import { PlainText } from "./PlainText";
import { ReceiptTime } from "./ReceiptTime";
import { Receipts } from "./receipts";
import { Reply } from "./Reply";
import type { ChatHistories } from "./histories";
import { GroupLeads, placeShots, rowsOf, type Tool } from "./rows";
import { ShotStrip } from "./ShotStrip";
import {
  activityOf,
  buildTimeline,
  openReplies,
  type Activity,
  type Item,
} from "./timeline";
import { ToolCall, ToolCallGroup } from "./ToolCall";
import { handoffText, providerNames, reveal } from "./text";
import { useChatHistory } from "./useChatHistory";
import { useMessageLink } from "./useMessageLink";

/**
 * The header's status line while the bot is busy: a quiet label beside a dot
 * in the state color. An idle bot shows none.
 */
const activityStates: Readonly<
  Record<
    Exclude<Activity, "idle">,
    { readonly label: string; readonly dot: string }
  >
> = {
  replying: { label: "Replying", dot: "bg-thinking" },
  running: { label: "Running", dot: "bg-working" },
  waiting: { label: "Needs approval", dot: "bg-waiting" },
};

/** Distance from the bottom, in pixels, that still counts as following the conversation. */
const FOLLOW_SLACK = 48;

/** Distance from an end of the log, in pixels, at which more past it loads. */
const EDGE = 160;

/** How long the message a link opened stays marked once in sight, in milliseconds. */
const LINK_MARKED = 4000;

const NONE_CLIPPED: ReadonlySet<string> = new Set();

/** For a chat without a screen, where nothing ever turns them on. */
const NO_SHOTS = new StepShots();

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

/** Pixels between the bottom of the view and the end of the log. */
function bottomGap(element: HTMLElement): number {
  return element.scrollHeight - element.scrollTop - element.clientHeight;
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
 * Who an item speaks for; consecutive messages of one author form a group.
 * A device's messages to another bot of a group start a group of their own.
 */
function authorOf(item: Item): string | null {
  switch (item.type) {
    case "user":
      return `user:${item.actorId.toString()}:${item.botId.toString()}`;
    case "reply":
    case "tool":
      return `bot:${item.botId.toString()}`;
    default:
      return null;
  }
}

/** A group chat's icon: several bots answer there, not one. */
function GroupAvatar({ size = "md" }: { readonly size?: "md" | "lg" }) {
  return (
    <span
      aria-hidden="true"
      className={cn(
        `
          flex shrink-0 items-center justify-center rounded-full bg-muted
          text-muted-foreground
        `,
        size === "md" ? "h-8 w-8" : "h-10 w-10",
      )}
    >
      <Users className={cn(size === "md" ? "size-4" : "size-5")} />
    </span>
  );
}

function Entry({
  item,
  tools,
  bot,
  speaker,
  nameOf,
  labels,
  group,
  participants,
  accounts,
  engine,
  start,
  end,
  prompted,
  cutoff,
  receipts,
  clipped,
  linked,
  onQuickActions,
}: {
  readonly item: Item;
  /** The tool calls shown as one group, `item` the first; null for `item` alone. */
  readonly tools: readonly Tool[] | null;
  readonly bot: Bot;
  /** The bot of the chat with this ID: the one asked or answering. */
  readonly speaker: (botId: bigint) => Bot;
  /** What that bot is called, told apart from others of the same name. */
  readonly nameOf: (botId: bigint) => string;
  /** What each bot is called, told apart from others of the same name. */
  readonly labels: ReadonlyMap<number, string>;
  /** A group chat: each message names the bot it is to or from. */
  readonly group: boolean;
  /** The group's bots, whose leading mentions show highlighted; none direct. */
  readonly participants: readonly Participant[] | undefined;
  /** What each AI account is called, by its ID; without those not known. */
  readonly accounts: ReadonlyMap<number, string>;
  readonly engine: Engine;
  /** First of its author's consecutive messages, or a card of its own. */
  readonly start: boolean;
  /** Last of its author's consecutive messages, or a card of its own. */
  readonly end: boolean;
  /** Answers the automation note right above it, so it sits close to it. */
  readonly prompted: boolean;
  /** Entries after this cursor arrived live; null while not online. */
  readonly cutoff: bigint | null;
  /** When entries that arrived live came in. */
  readonly receipts: Receipts;
  /**
   * Keys of the items whose end may lie past the loaded older messages: no
   * progress, no decision.
   */
  readonly clipped: ReadonlySet<string>;
  /** The message a link just opened. */
  readonly linked: boolean;
  /** Opens the Quick actions of the text of the message with that key. */
  readonly onQuickActions: (
    event: MessageMenuEvent,
    text: string,
    key: string,
  ) => void;
}) {
  const openActions = (event: MessageMenuEvent, text: string) => {
    onQuickActions(event, text, item.key);
  };
  // An entry that arrived live shows when this device received it.
  const [time] = useState(() =>
    receipts.at(item.key, cutoff !== null && BigInt(item.key) > cutoff),
  );
  switch (item.type) {
    case "user": {
      const actor = actorName(item.actorId, engine);
      // A node command stays plain text, exactly as the engine reads it.
      const { command } = item;
      // In a group the bots asked show: those its leading mentions name, else
      // the lead.
      const to =
        participants === undefined
          ? null
          : (recipientsOf(item.text, participants)
              ?.map((participant) => participant.label)
              .join(", ") ?? nameOf(item.botId));
      return (
        <li
          className={cn(
            `
              flex flex-col items-end gap-1 pl-8
              sm:pl-24
            `,
            start && "mt-4",
            start && "sm:mt-6",
          )}
        >
          {/* This device's own messages need no visible name; other devices do. */}
          {start ? (
            actor === "you" ? (
              <>
                <span className="sr-only">You</span>
                {to === null ? null : (
                  <span className="px-4 text-xs text-muted-foreground">
                    To {to}
                  </span>
                )}
              </>
            ) : (
              <span className="px-4 text-xs text-muted-foreground">
                From {actor}
                {to === null ? null : ` to ${to}`}
              </span>
            )
          ) : null}
          <MessageText
            text={item.text}
            literal={command}
            participants={participants}
            linked={linked}
            onQuickActions={openActions}
            className={cn(
              `
                max-w-full rounded-2xl bg-bubble-self px-4 py-2 text-lg
                leading-normal wrap-break-word whitespace-pre-wrap
                text-bubble-self-foreground
                sm:text-base
              `,
              // Bubbles of one group meet with tighter corners.
              start ? null : "rounded-tr-md",
              end ? null : "rounded-br-md",
              command ? "font-mono" : null,
            )}
          />
          {end && time !== undefined ? <ReceiptTime time={time} /> : null}
        </li>
      );
    }
    case "reply":
      return (
        <Reply
          reply={item}
          bot={group ? speaker(item.botId) : bot}
          name={group ? nameOf(item.botId) : bot.name}
          accounts={accounts}
          engine={engine}
          start={start}
          end={end}
          prompted={prompted}
          time={end ? time : undefined}
          named={group}
          participants={participants}
          live={cutoff !== null && BigInt(item.key) > cutoff}
          linked={linked}
          onQuickActions={openActions}
        />
      );
    // Everything else sits in the bot's lane, past the avatar column. A tool
    // call that opens the bot's messages shows who speaks, as a reply does.
    case "tool": {
      const by = group ? speaker(item.botId) : bot;
      return (
        <li
          data-slot={tools === null ? undefined : "tool-calls"}
          className={cn(
            `
              flex gap-3
              sm:pr-24
            `,
            // A group's line and the calls in it need a phone's full width.
            tools === null && "pr-8",
            start && (prompted ? "mt-1" : "mt-4"),
            start && !prompted && "sm:mt-6",
          )}
        >
          {/* Beside the name in a group, else centered on the call's line. */}
          <span
            className={cn(
              "w-8 shrink-0",
              group
                ? "pt-1"
                : `
                  flex h-8 items-center
                  pointer-coarse:h-11
                `,
            )}
          >
            {start ? <BotAvatar name={by.name} /> : null}
          </span>
          <div className="flex min-w-0 flex-1 flex-col items-start gap-1">
            {start ? (
              <span
                className={cn(
                  group ? "px-1 text-xs text-muted-foreground" : "sr-only",
                )}
              >
                {group ? nameOf(item.botId) : by.name}
              </span>
            ) : null}
            {tools === null ? (
              <ToolCall tool={item} clipped={clipped.has(item.key)} />
            ) : (
              <ToolCallGroup tools={tools} clipped={clipped} />
            )}
          </div>
        </li>
      );
    }
    case "approval":
      return (
        <li
          className="
            mt-4 flex gap-3
            sm:mt-6 sm:pr-12
          "
        >
          <span aria-hidden="true" className="w-8 shrink-0" />
          <div className="flex min-w-0 flex-1 flex-col">
            <ApprovalCard
              approval={item}
              engine={engine}
              clipped={clipped.has(item.key)}
            />
          </div>
        </li>
      );
    case "outcome":
      // A result follows the command that asked for it, so it sits close.
      return (
        <li
          className="
            mt-2 flex gap-3 pr-8
            sm:pr-24
          "
        >
          <span aria-hidden="true" className="w-8 shrink-0" />
          <div className="flex min-w-0 flex-1 flex-col items-start">
            <Outcome outcome={item} actor={actorName(item.actorId, engine)} />
          </div>
        </li>
      );
    case "automation":
      return (
        <AutomationNote
          kind={item.kind}
          text={handoffText(item.kind, item.text, labels)}
          time={time}
          failed={item.replyFailed}
        />
      );
    case "note":
      return (
        <li
          className="
            mt-4 self-center px-4 text-center text-xs wrap-break-word
            text-muted-foreground
            sm:mt-6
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
}

/**
 * The conversation of one chat's session: the shared event log as messages,
 * node results, approval cards, and AI replies streaming in, and the
 * composer. Chat messages render as safe Markdown (see Markdown); node
 * commands and every other text from the engine render as plain text. A
 * group chat (a `room` with members) names each bot it speaks with and
 * offers mentions to ask one; everything else works as in a direct chat,
 * for the bot the draft is to: its AI controls and model choices, and its
 * commands, read after the mention.
 */
export function Conversation({
  engine,
  bot,
  room,
  drafts,
  histories,
  navigation,
  actions,
  ai,
  models,
  compose = false,
  unsent = false,
  shots: stepShots = NO_SHOTS,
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
  /** Shown last in the header, such as the screen of this chat. */
  readonly actions?: ReactNode;
  /** The engine's AI state; without it the chat shows no AI controls. */
  readonly ai?: AiView;
  /** This page's per-chat model picks, kept above the chat so they outlive it. */
  readonly models?: ChatModels;
  /**
   * A chat just created by its first message, which is on its way unless
   * `unsent`: the message field opens focused.
   */
  readonly compose?: boolean;
  /** The kept draft is a message the engine did not take. */
  readonly unsent?: boolean;
  /** Screenshots of the bots' steps, which the chat's screen takes. */
  readonly shots?: StepShots;
}) {
  const headingId = useId();
  const scroller = useRef<HTMLDivElement>(null);
  const log = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLOListElement>(null);
  const following = useRef(true);
  // The entries at the top of the view, kept in place when others come or go.
  const anchors = useRef<readonly Anchor[]>([]);
  const shownKeys = useRef<readonly string[]>([]);
  const lastTop = useRef(0);
  // The way the reader last paged; more pages load on their own only that way.
  const heading = useRef<"older" | "newer">("older");
  // The events shown when more was last asked for: one view asks only once.
  const asked = useRef<readonly ChatEvent[] | null>(null);
  // Asked back to the latest messages, which may still have to load.
  const jumping = useRef(false);
  // The message the address names, and whether the log has yet to go to it.
  const named = useRef<bigint | null>(null);
  const landing = useRef(false);
  // Scrolling into an edge asks once, then again only after leaving it.
  const armed = useRef({ older: true, newer: true });
  const [receipts] = useState(() => new Receipts());
  const [leads] = useState(() => new GroupLeads());
  const [awayFrom, setAwayFrom] = useState<bigint | null>(null);
  const away = awayFrom === bot.sessionId;
  const title = room?.title ?? bot.name;
  // The group's bots by name, the lead first; none in a direct chat.
  const participants = useMemo(
    () =>
      room === undefined
        ? undefined
        : participantsOf(bot.id, room.members, engine.bots),
    [room, bot.id, engine.bots],
  );
  const group = participants !== undefined;
  const labels = useMemo(() => botLabels(engine.bots), [engine.bots]);
  const accounts = ai?.state?.accounts;
  const accountLabels = useMemo(
    () =>
      displayLabels(
        accounts ?? [],
        ({ provider, label }) => `${providerNames[provider]} account ${label}`,
      ),
    [accounts],
  );
  // The bot a group message is to or from; in a direct chat, always its bot.
  const speaker = (botId: bigint): Bot => {
    const id = Number(botId);
    if (participants === undefined || id === bot.id) {
      return bot;
    }
    const name =
      engine.bots.find((entry) => entry.id === id)?.name ?? "Unknown bot";
    return { id, name, sessionId: bot.sessionId };
  };
  const nameOf = (botId: bigint): string => {
    if (participants === undefined) {
      return bot.name;
    }
    const id = Number(botId);
    return (
      participants.find((participant) => participant.id === id)?.label ??
      labels.get(id) ??
      "Unknown bot"
    );
  };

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
  // The latest events say what is under way now, even while older messages
  // show: the status, Stop, and which approvals still take a decision.
  const live = useMemo(
    () => buildTimeline(engine.events, bot.sessionId, participants),
    [engine.events, bot.sessionId, participants],
  );
  const loaded = useMemo(
    () => buildTimeline(history.events, bot.sessionId, participants),
    [history.events, bot.sessionId, participants],
  );
  const { items, clipped } = useMemo(
    () =>
      history.newer
        ? settleArchive(loaded, live)
        : { items: loaded, clipped: NONE_CLIPPED },
    [history.newer, loaded, live],
  );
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
  // A chat opened by the link shows nothing before its message, so the
  // latest ones never flash by.
  const veiled = seeking === "loading" && !visit.opened;
  const linkedKey = linked?.key ?? null;
  // Where a new local day starts, dated by each entry's event.
  const breaks = useMemo(
    () => dayBreaks(items, history.events),
    [items, history.events],
  );
  const rows = useMemo(
    () => rowsOf(items, breaks, leads),
    [items, breaks, leads],
  );
  const { shots } = useSyncExternalStore(stepShots.subscribe, stepShots.get);
  const placed = useMemo(() => placeShots(rows, shots), [rows, shots]);
  const newestShots = [...placed.keys()].at(-1);
  // One key per child of the list, its dates included, for the anchors. A
  // group goes by its first call here: one that grows upward is no anchor,
  // so the entries below it stay put.
  const keys = useMemo(
    () =>
      rows.flatMap(({ item: { key } }) => [
        ...(breaks.has(key) ? [dayKey(key)] : []),
        key,
        ...(placed.has(key) ? [`shots:${key}`] : []),
      ]),
    [rows, breaks, placed],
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
  // Before the log's first replay (`tail` null) nothing is known of the chat.
  const empty =
    items.length === 0 &&
    !history.older &&
    !history.newer &&
    engine.tail !== null &&
    seeking !== "loading" &&
    expecting === null;
  // The bot the draft is to, as the composer reads it: in a group, the
  // participant it mentions, else the lead. Its AI is the one to connect and
  // pick a model for, in this chat's session, as in its direct chat.
  const [addressed, setAddressed] = useState<{
    readonly sessionId: bigint;
    readonly id: number;
  } | null>(null);
  const address = useCallback(
    (id: number) => {
      setAddressed({ sessionId: bot.sessionId, id });
    },
    [bot.sessionId],
  );
  const target =
    group && addressed?.sessionId === bot.sessionId
      ? speaker(BigInt(addressed.id))
      : bot;
  const chatAi = useChatAi({
    engineKey: engine.key,
    bot: target,
    online,
    ai,
    models,
    empty,
  });
  const composer = useRef<ComposerHandle>(null);
  const quickActions = useQuickActions();
  const messageLink = useMessageLink();
  const openMessageActions = (
    event: MessageMenuEvent,
    source: string,
    key: string,
  ) => {
    quickActions.open(event, () => {
      // The Markdown as written, with leading mentions named and hidden
      // characters spelled out as code points the way the bubble shows them.
      const text = reveal(shownMentions(source, participants))
        .map((segment) => (segment.hidden ? segment.code : segment.text))
        .join("");
      // Of two parts of a cut reply that read as the same cursor, the link
      // would open the later one: the other has none.
      const cursor = BigInt(key);
      const own = messageAt(items, history.events, cursor)?.key === key;
      return [
        { label: "Copy message", icon: Copy, copy: text },
        ...(own
          ? [
              {
                label: "Copy message link",
                icon: Link2,
                onSelect: () => {
                  messageLink.copyLink(messageUrl(bot.sessionId, cursor));
                },
              },
            ]
          : []),
        {
          label: "Quote reply",
          icon: MessageSquareQuote,
          onSelect: () => {
            composer.current?.quote(text);
          },
        },
      ];
    });
  };

  const activity = activityOf(live);
  // The replies open at once: one per bot a message went to.
  const replies = openReplies(live);
  const reply = replies.at(-1) ?? null;
  const choices = useAccountChoices(engine, bot.sessionId, replies, cutoff);
  // A call held until the user picks one of the bot's accounts.
  const held = choices.choices.find(unanswered);
  const state =
    held !== undefined && activity !== "waiting"
      ? { label: "Needs an account", dot: "bg-waiting" }
      : activity === "idle"
        ? null
        : activityStates[activity];
  // A group says which of its bots are replying.
  const status =
    state !== null &&
    group &&
    activity === "replying" &&
    held === undefined &&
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
  const pinBottom = items.length > 0 && !veiled;
  const pinned = useRef(pinBottom);

  useEffect(() => {
    pinned.current = pinBottom;
  }, [pinBottom]);

  const jumpToLatest = () => {
    heading.current = "older";
    asked.current = null;
    setAwayFrom(null);
    const element = scroller.current;
    if (history.newer) {
      // Followed once the latest messages take their place.
      jumping.current = true;
      history.jumpToLatest();
    } else if (element !== null) {
      following.current = true;
      element.scrollTop = element.scrollHeight;
      lastTop.current = element.scrollTop;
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

  // Another chat opens at its latest message.
  useLayoutEffect(() => {
    named.current = null;
    landing.current = false;
    following.current = true;
    anchors.current = [];
    heading.current = "older";
    asked.current = null;
    jumping.current = false;
    armed.current = { older: true, newer: true };
  }, [bot.sessionId]);

  // Another message named in the address is gone to once it shows; the chat
  // named without one, as when picked in the list or on Back, opens at its
  // latest message again. "Jump to latest" is already on its way there.
  useLayoutEffect(() => {
    if (named.current !== linkCursor) {
      named.current = linkCursor;
      landing.current = linkCursor !== null;
      if (linkCursor === null && !following.current && !jumping.current) {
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
    if (landing.current && linkedKey !== null && entries !== undefined) {
      const entry = entries.item(keys.indexOf(linkedKey));
      if (entry !== null) {
        landing.current = false;
        jumping.current = false;
        following.current = false;
        armed.current = { older: true, newer: true };
        // In the middle, or from its start when taller than the view.
        const { top, height } = entry.getBoundingClientRect();
        element.scrollTop +=
          top -
          element.getBoundingClientRect().top -
          Math.max(0, (element.clientHeight - height) / 2);
        const gap = bottomGap(element);
        // A view that ends with the loaded messages fills from below.
        heading.current =
          history.newer &&
          gap < EDGE &&
          (!history.older || element.scrollTop >= EDGE)
            ? "newer"
            : "older";
        setAwayFrom(gap > EDGE ? bot.sessionId : null);
        lastTop.current = element.scrollTop;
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
            .querySelector<HTMLElement>("[aria-current]")
            ?.focus({ preventScroll: true });
        }
        return;
      }
    }
    if (history.newer) {
      following.current = false;
    } else if (jumping.current) {
      jumping.current = false;
      following.current = true;
    }
    if (following.current && pinBottom) {
      element.scrollTop = element.scrollHeight;
    } else if (entries !== undefined) {
      // With the entries above the view as they were, nothing moved it but
      // the reader, whose scrolling under way a correction would stop.
      const shown = shownKeys.current;
      const top = shown.indexOf(anchors.current[0]?.key ?? "");
      if (
        top !== -1 &&
        shown.every((key, at) => at > top || keys[at] === key)
      ) {
        shownKeys.current = keys;
        if (!history.newer && bottomGap(element) <= FOLLOW_SLACK) {
          following.current = true;
        }
        return;
      }
      restoreAnchors(element, entries, keys, anchors.current);
      // Paged back to the latest message while at the end: follow again.
      if (!history.newer && bottomGap(element) <= FOLLOW_SLACK) {
        following.current = true;
      }
    }
    lastTop.current = element.scrollTop;
    shownKeys.current = keys;
    anchors.current =
      entries === undefined ? [] : captureAnchors(element, entries, keys);
  }, [
    keys,
    pinBottom,
    history.newer,
    history.older,
    linkedKey,
    linkCursor,
    bot.sessionId,
  ]);

  // A short log or a small page leaves the reader at the end they paged
  // toward, where scrolling no longer moves: the next page loads by itself.
  // Only that way, so it never pages back and forth, and once per edge.
  // Asked before the page just loaded paints, so its progress goes on
  // instead of leaving and coming back between two pages.
  useLayoutEffect(() => {
    const element = scroller.current;
    if (
      element === null ||
      seeking === "loading" ||
      history.loading !== null ||
      asked.current === history.events
    ) {
      return;
    }
    if (!history.newer) {
      heading.current = "older";
    }
    if (heading.current === "older") {
      if (
        history.older &&
        history.failed !== "older" &&
        element.scrollTop < EDGE
      ) {
        asked.current = history.events;
        armed.current.older = false;
        history.loadOlder();
      }
    } else if (
      history.newer &&
      history.failed !== "newer" &&
      bottomGap(element) < EDGE
    ) {
      asked.current = history.events;
      armed.current.newer = false;
      history.loadNewer();
    }
  }, [history, seeking]);

  // Keeps the latest message in view when the pane appears or changes size,
  // such as when the message field grows.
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
    // one: that is no new message, so the line they used stays in view.
    let toggled = false;
    let frame = 0;
    // The click comes before the line opens, `toggle` before its calls first
    // render; a frame may pass between them. Past the frame after either, a
    // resize is about something else.
    const onToggle = (event: Event) => {
      const part = event.type === "toggle" ? "details" : "summary";
      if (
        event.target instanceof Element &&
        event.target.closest(`[data-slot="tool-calls"] ${part}`) !== null
      ) {
        toggled = true;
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
      if (following.current && pinned.current && !toggled) {
        element.scrollTop = element.scrollHeight;
      } else if (entries !== undefined) {
        restoreAnchors(element, entries, shownKeys.current, anchors.current);
      }
      if (toggled) {
        // The end moved without a scroll.
        const gap = bottomGap(element);
        following.current = gap <= FOLLOW_SLACK && !history.newer;
        setAwayFrom(gap > EDGE ? bot.sessionId : null);
      }
      lastTop.current = element.scrollTop;
      if (entries !== undefined) {
        anchors.current = captureAnchors(element, entries, shownKeys.current);
      }
    });
    content.addEventListener("click", onToggle);
    // `toggle` does not bubble.
    content.addEventListener("toggle", onToggle, true);
    observer.observe(element);
    observer.observe(content);
    return () => {
      content.removeEventListener("click", onToggle);
      content.removeEventListener("toggle", onToggle, true);
      cancelAnimationFrame(frame);
      observer.disconnect();
    };
  }, [bot.sessionId, history.newer]);

  return (
    <section
      aria-labelledby={headingId}
      className="flex min-h-0 flex-1 flex-col bg-background"
    >
      {/* 72px on desktop: py-4 around a 40px row, level with the rail brand.
          A phone, or a touch screen that shows the chat alone, such as a
          phone on its side, keeps 56px for the messages: a row as tall as
          its touch buttons. */}
      <div
        className="
          shrink-0 px-3 py-1
          sm:px-6
          lg:py-4
          sm:pointer-fine:py-4
        "
      >
        <header
          className="
            flex min-h-12 items-center gap-2
            sm:gap-3
            lg:min-h-10
            sm:pointer-fine:min-h-10
          "
        >
          {navigation}
          {/* A phone keeps the width for the name and status. */}
          <span
            className="
              flex
              sm:hidden
            "
          >
            {group ? <GroupAvatar /> : <BotAvatar name={bot.name} />}
          </span>
          <span
            className="
              hidden
              sm:flex
            "
          >
            {group ? (
              <GroupAvatar size="lg" />
            ) : (
              <BotAvatar name={bot.name} size="lg" />
            )}
          </span>
          {/* Takes the free width, so the actions keep their own and sit at
              the end; a long name truncates first. */}
          <div className="flex min-w-0 flex-1 flex-col">
            <h2
              id={headingId}
              className="truncate text-lg font-semibold text-foreground"
            >
              {group ? title : bot.name}
            </h2>
            {/* The chat's title beside its bot, or who takes part in a group. */}
            {participants !== undefined || room !== undefined ? (
              <div
                className="
                  flex min-w-0 items-center gap-2 text-xs text-muted-foreground
                "
              >
                {participants === undefined ? (
                  <span className="truncate">{title}</span>
                ) : (
                  <ul
                    aria-label="Participants"
                    className="flex min-w-0 gap-2 overflow-hidden"
                  >
                    {participants.map((participant) => (
                      <li key={participant.id} className="min-w-0 truncate">
                        {participant.label}
                        {participant.id === bot.id ? " (lead)" : null}
                      </li>
                    ))}
                  </ul>
                )}
                {/* The status keeps its room before the names, cut only when
                    it alone is wider than the line. */}
                {status === null ? null : (
                  <span className="flex max-w-full shrink-0 items-center gap-2">
                    <span
                      aria-hidden="true"
                      className={cn(
                        "h-2 w-2 shrink-0 rounded-full",
                        status.dot,
                      )}
                    />
                    <span className="truncate">{status.label}</span>
                  </span>
                )}
              </div>
            ) : status === null ? null : (
              <p
                className="
                  flex items-center gap-2 text-xs text-muted-foreground
                "
              >
                <span
                  aria-hidden="true"
                  className={cn("h-2 w-2 shrink-0 rounded-full", status.dot)}
                />
                <span className="truncate">{status.label}</span>
              </p>
            )}
          </div>
          {actions}
        </header>
      </div>
      {/* The AI's dialogs portal out; they stay out of the header. */}
      {chatAi.dialogs}
      {/* The room between the header and the composer, which keeps its full
          height: on a short view, such as a phone with its keyboard open,
          the card and the log give way, never the message field. */}
      <div className="flex min-h-0 flex-1 flex-col">
        {/* With messages the Connect AI card waits under the header; an
            empty chat shows it in place. It takes at most half of the room
            and scrolls, so the log always keeps the rest. */}
        {chatAi.card === null || empty ? null : (
          <div
            className="
              max-h-1/2 shrink-0 overflow-y-auto overscroll-contain px-3 pb-2
              sm:px-6
            "
          >
            <div className="mx-auto thread-width">{chatAi.card}</div>
          </div>
        )}

        {/* Paging state floats over the log's edges, so the composer never
            moves; what floats over the log stays within it. */}
        <div className="relative flex min-h-0 flex-1 flex-col overflow-hidden">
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
            aria-busy={reply !== null || seeking === "loading"}
            onScroll={(event) => {
              const element = event.currentTarget;
              const gap = bottomGap(element);
              const moved = element.scrollTop - lastTop.current;
              lastTop.current = element.scrollTop;
              // Without a move the event is of a position set here, not the
              // reader's: the log may have grown since, which the observer
              // has yet to follow or correct.
              if (moved !== 0) {
                following.current = gap <= FOLLOW_SLACK && !history.newer;
                const entries = list.current?.children;
                if (entries !== undefined) {
                  anchors.current = captureAnchors(element, entries, keys);
                }
              }
              setAwayFrom(
                !following.current && gap > EDGE ? bot.sessionId : null,
              );
              if (element.scrollTop >= EDGE) {
                armed.current.older = true;
              }
              if (gap >= EDGE) {
                armed.current.newer = true;
              }
              if (
                seeking === "loading" ||
                history.loading !== null ||
                asked.current === history.events
              ) {
                return;
              }
              if (
                moved < 0 &&
                element.scrollTop < EDGE &&
                armed.current.older &&
                history.older &&
                history.failed !== "older"
              ) {
                heading.current = "older";
                asked.current = history.events;
                armed.current.older = false;
                history.loadOlder();
              } else if (
                moved > 0 &&
                gap < EDGE &&
                armed.current.newer &&
                history.newer &&
                history.failed !== "newer"
              ) {
                heading.current = "newer";
                asked.current = history.events;
                armed.current.newer = false;
                history.loadNewer();
              }
            }}
            className="
              relative flex min-h-0 flex-1 flex-col overflow-y-auto
              overscroll-contain px-3
              focus-visible:inset-ring-2 focus-visible:inset-ring-ring
              focus-visible:outline-none
              sm:px-6
            "
          >
            {/* A touch screen that shows the chat alone at sm and up, such
                as a phone on its side, has little height once the keyboard
                is up: the last message sits almost at the log's bottom. */}
            <div
              ref={log}
              className="
                mx-auto flex w-full thread-width flex-1 flex-col py-3
                lg:py-6
                sm:max-lg:pointer-coarse:pb-1
                sm:pointer-fine:py-6
              "
            >
              {items.length === 0 ? (
                empty ? (
                  <div className="flex flex-1 items-center justify-center">
                    {chatAi.card !== null ? (
                      chatAi.card
                    ) : (
                      <div
                        className="
                          flex max-w-full flex-col items-center gap-3
                          text-center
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
                              <BotAvatar name={bot.name} size="lg" />
                              <span
                                className="
                                  absolute -top-3 -right-5 flex gap-1
                                  rounded-full rounded-bl-sm bg-muted px-2 py-2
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
                            <span className="flex -space-x-2">
                              {participants.slice(0, 3).map((participant) => (
                                <span
                                  key={participant.id}
                                  className="
                                    flex chat-greeting rounded-full ring-2
                                    ring-background
                                  "
                                >
                                  <BotAvatar
                                    name={speaker(BigInt(participant.id)).name}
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
                          {group ? (
                            <p className="text-sm text-muted-foreground">
                              The lead answers and can bring in others. Start
                              with @ and a participant&apos;s name to choose.
                            </p>
                          ) : null}
                        </div>
                      </div>
                    )}
                  </div>
                ) : null
              ) : (
                <ol
                  ref={list}
                  className={cn(
                    "mt-auto flex flex-col gap-1",
                    veiled && "invisible",
                  )}
                >
                  {rows.flatMap(({ item, index, tools, id }) => {
                    const author = authorOf(item);
                    const before = items[index - 1];
                    const after = items[index + 1];
                    const day = breaks.get(item.key);
                    const taken = placed.get(item.key);
                    const entry = (
                      <Entry
                        key={id}
                        item={item}
                        tools={tools}
                        bot={bot}
                        speaker={speaker}
                        nameOf={nameOf}
                        labels={labels}
                        group={group}
                        participants={participants}
                        accounts={accountLabels}
                        engine={engine}
                        // A new day starts a new group.
                        start={
                          author === null ||
                          before === undefined ||
                          authorOf(before) !== author ||
                          day !== undefined
                        }
                        end={
                          author === null ||
                          after === undefined ||
                          authorOf(after) !== author ||
                          breaks.has(after.key)
                        }
                        // A plain reminder only notifies; the others start the
                        // turn that follows them.
                        prompted={
                          before?.type === "automation" &&
                          before.kind !== "reminder"
                        }
                        cutoff={cutoff}
                        receipts={receipts}
                        clipped={clipped}
                        linked={item.key === linkedKey}
                        onQuickActions={openMessageActions}
                      />
                    );
                    return [
                      day === undefined ? null : (
                        <DayDivider key={dayKey(item.key)} time={day} />
                      ),
                      entry,
                      taken === undefined ? null : (
                        <ShotStrip
                          key={`shots:${item.key}`}
                          shots={taken}
                          onTurnOff={
                            item.key === newestShots
                              ? () => {
                                  stepShots.clear();
                                  // The button goes away; the log keeps the
                                  // keyboard's place.
                                  scroller.current?.focus({
                                    preventScroll: true,
                                  });
                                }
                              : null
                          }
                        />
                      ),
                    ];
                  })}
                </ol>
              )}
            </div>
          </div>
          <p role="status" className="sr-only">
            {seeking === "loading"
              ? "Opening the linked message"
              : history.loading === "older"
                ? "Loading earlier messages"
                : history.loading === "newer"
                  ? "Loading newer messages"
                  : held !== undefined
                    ? `${nameOf(held.botId)} needs to know which account to use`
                    : null}
          </p>
          {history.loading === "older" || seeking === "loading" ? (
            <div
              aria-hidden="true"
              className="
                absolute inset-x-0 top-0 z-sticky progress-strip text-primary
              "
            />
          ) : null}
          {history.loading === "newer" ? (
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
                    heading.current = "older";
                    asked.current = history.events;
                    history.loadOlder();
                  }}
                />
              ) : null}
            </div>
          ) : null}
          {history.failed === "newer" || history.newer || away ? (
            <div
              className="
                pointer-events-none absolute inset-x-0 bottom-4 z-sticky flex
                flex-wrap items-center justify-center gap-2 px-4
              "
            >
              {history.failed === "newer" ? (
                <LoadFailed
                  what="newer"
                  onRetry={() => {
                    heading.current = "newer";
                    asked.current = history.events;
                    history.loadNewer();
                  }}
                />
              ) : null}
              {history.newer || away ? (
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
                    // The button goes away; the log keeps the keyboard's place.
                    scroller.current?.focus({ preventScroll: true });
                  }}
                >
                  <ArrowDown aria-hidden="true" className="size-4" />
                  Jump to latest
                </Button>
              ) : null}
            </div>
          ) : null}
        </div>

        {/* Account choices wait above the message field, in reach wherever
            the log is scrolled; like the card above it, never past half. */}
        {choices.choices.length === 0 && !choices.failed ? null : (
          <div
            role="region"
            aria-label="Account choices"
            className="
              max-h-1/2 shrink-0 overflow-y-auto overscroll-contain px-3 py-1
              sm:px-6
            "
          >
            <div className="mx-auto flex thread-width flex-col gap-2">
              {choices.choices.map((choice) => (
                <AccountChoiceCard
                  key={choice.id}
                  choice={choice}
                  bot={nameOf(choice.botId)}
                  engine={engine}
                  reload={choices.reload}
                />
              ))}
              {choices.failed ? (
                <div className="flex flex-wrap items-center gap-2">
                  <p role="alert" className="text-sm text-destructive">
                    Could not check whether a bot needs an account.
                  </p>
                  <Button
                    variant="outline"
                    size="sm"
                    aria-label="Retry checking account choices"
                    onClick={() => {
                      void choices.reload();
                    }}
                  >
                    Retry
                  </Button>
                </div>
              ) : null}
            </div>
          </div>
        )}
      </div>

      <div
        className="
          flex shrink-0 flex-col px-3 pt-2 safe-bottom
          sm:px-6
        "
      >
        <Composer
          ref={composer}
          engine={engine}
          bot={bot}
          name={group ? title : bot.name}
          participants={participants}
          drafts={drafts}
          turn={reply?.turn ?? 0n}
          replies={replies.length}
          model={chatAi.model}
          modelLoading={models !== undefined && ai?.state === null}
          override={chatAi.override}
          onRecipient={address}
          autoFocus={compose}
          unsent={unsent}
        />
      </div>
      {quickActions.menu}
      {messageLink.feedback}
    </section>
  );
}
