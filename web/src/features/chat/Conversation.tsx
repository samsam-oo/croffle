import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { useChatAi, type AiView } from "../ai/ChatAi";
import type { Bot, Engine } from "../connection";
import { BotAvatar } from "../bots/BotAvatar";
import { Badge, cn, type BadgeProps } from "../../ui";
import { actorName } from "./actors";
import { ApprovalCard } from "./ApprovalCard";
import { AutomationNote } from "./AutomationNote";
import { ChannelEntry } from "./ChannelEntry";
import { CommandHelp } from "./CommandHelp";
import { Composer } from "./Composer";
import { Outcome } from "./Outcome";
import { PlainText } from "./PlainText";
import { ReceiptTime } from "./ReceiptTime";
import { Reply } from "./Reply";
import {
  activityOf,
  buildTimeline,
  openReply,
  type Activity,
  type Item,
} from "./timeline";
import { ToolCall } from "./ToolCall";
import { parseAction } from "./text";

const activityBadges: Readonly<
  Record<Activity, { label: string; variant: BadgeProps["variant"] }>
> = {
  idle: { label: "Idle", variant: "idle" },
  replying: { label: "Replying", variant: "thinking" },
  running: { label: "Running", variant: "working" },
  waiting: { label: "Needs approval", variant: "waiting" },
};

/** Distance from the bottom, in pixels, that still counts as following the conversation. */
const FOLLOW_SLACK = 48;

/** Who an item speaks for; consecutive messages of one author form a group. */
function authorOf(item: Item): string | null {
  switch (item.type) {
    case "user":
      return `user:${item.actorId.toString()}`;
    case "reply":
    case "tool":
      return "bot";
    default:
      return null;
  }
}

function Entry({
  item,
  bot,
  engine,
  start,
  end,
  cutoff,
}: {
  readonly item: Item;
  readonly bot: Bot;
  readonly engine: Engine;
  /** First of its author's consecutive messages, or a card of its own. */
  readonly start: boolean;
  /** Last of its author's consecutive messages, or a card of its own. */
  readonly end: boolean;
  /** Entries after this cursor arrived live; null while not online. */
  readonly cutoff: bigint | null;
}) {
  // Events carry no time: an entry that arrived live keeps when it came in.
  const [time] = useState(() =>
    cutoff !== null && BigInt(item.key) > cutoff ? Date.now() : undefined,
  );
  switch (item.type) {
    case "user": {
      const actor = actorName(item.actorId, engine);
      return (
        <li
          className={cn(
            `
              flex flex-col items-end gap-1 pl-12
              sm:pl-24
            `,
            start && "mt-5",
          )}
        >
          {start ? (
            <span className="px-2 text-xs text-muted-foreground">
              {actor === "you" ? "You" : `From ${actor}`}
            </span>
          ) : null}
          <p
            className={cn(
              `
                max-w-full rounded-2xl bg-bubble-self px-4 py-2 leading-normal
                wrap-break-word whitespace-pre-wrap text-primary-foreground
              `,
              start ? null : "rounded-tr-md",
              parseAction(item.text) ? "font-mono text-sm" : "text-lg",
            )}
          >
            <PlainText text={item.text} />
          </p>
          {end && time !== undefined ? <ReceiptTime time={time} /> : null}
        </li>
      );
    }
    case "reply":
      return (
        <Reply
          reply={item}
          bot={bot}
          engine={engine}
          start={start}
          time={end ? time : undefined}
        />
      );
    case "tool":
      return (
        <li className={cn("flex gap-3", start && "mt-5")}>
          <span aria-hidden="true" className="w-8 shrink-0" />
          <div className="flex min-w-0 flex-1 flex-col">
            <ToolCall tool={item} bot={bot} engine={engine} />
          </div>
        </li>
      );
    case "approval":
      return (
        <li className="mt-5 flex flex-col">
          <ApprovalCard approval={item} engine={engine} />
        </li>
      );
    case "channel":
      return (
        <li className="mt-5 flex flex-col pr-12">
          <ChannelEntry message={item} />
        </li>
      );
    case "outcome":
      return (
        <li className="mt-5 flex flex-col">
          <Outcome outcome={item} actor={actorName(item.actorId, engine)} />
        </li>
      );
    case "automation":
      return (
        <AutomationNote
          kind={item.kind}
          text={item.text}
          time={time}
          failed={item.replyFailed}
        />
      );
    case "note":
      return (
        <li
          className="
            mt-5 self-center text-center text-xs wrap-break-word
            text-muted-foreground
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
 * The conversation of one bot's session: the shared event log as messages,
 * node results, approval cards, and AI replies streaming in, and the
 * composer. Every text from the engine is rendered as plain text.
 */
export function Conversation({
  engine,
  bot,
  navigation,
  ai,
}: {
  readonly engine: Engine;
  readonly bot: Bot;
  /** Shown first in the header, such as a way back to the bot list. */
  readonly navigation?: ReactNode;
  /** The engine's AI state; without it the chat shows no AI controls. */
  readonly ai?: AiView;
}) {
  const headingId = useId();
  const scroller = useRef<HTMLDivElement>(null);
  const log = useRef<HTMLDivElement>(null);
  const following = useRef(true);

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
  const chatAi = useChatAi({ engineKey: engine.key, bot, online, ai });

  const items = useMemo(
    () => buildTimeline(engine.events, bot.sessionId),
    [engine.events, bot.sessionId],
  );
  const activity = activityOf(items);
  const reply = openReply(items);
  const badge = activityBadges[activity];
  // An empty chat reads from the top; it follows the end only once there is
  // a message or a sign-in success to show there.
  const noticeShown = chatAi.notice !== null;
  const pinBottom = items.length > 0 || noticeShown;
  const pinned = useRef(pinBottom);

  useEffect(() => {
    pinned.current = pinBottom;
  }, [pinBottom]);

  // A new sign-in success is always brought into view.
  useEffect(() => {
    if (noticeShown) following.current = true;
  }, [bot.sessionId, noticeShown]);

  useEffect(() => {
    following.current = true;
  }, [bot.sessionId]);

  useEffect(() => {
    const element = scroller.current;
    if (element && following.current && pinBottom) {
      element.scrollTop = element.scrollHeight;
    }
  }, [items, bot.sessionId, pinBottom, noticeShown]);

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
    const observer = new ResizeObserver(() => {
      if (following.current && pinned.current) {
        element.scrollTop = element.scrollHeight;
      }
    });
    observer.observe(element);
    observer.observe(content);
    return () => {
      observer.disconnect();
    };
  }, []);

  return (
    <section
      aria-labelledby={headingId}
      className="flex min-h-0 flex-1 flex-col bg-background"
    >
      <div
        className="
          shrink-0 px-4
          sm:px-6
        "
      >
        <header className="mx-auto flex thread-width items-center gap-3 py-3">
          {navigation}
          <BotAvatar name={bot.name} size="lg" />
          <div className="flex min-w-0 flex-col items-start gap-0.5">
            <h2
              id={headingId}
              className="
                max-w-full truncate text-lg font-semibold text-foreground
              "
            >
              {bot.name}
            </h2>
            <Badge variant={badge.variant} dot>
              {badge.label}
            </Badge>
          </div>
          {chatAi.status}
        </header>
        {chatAi.card === null ? null : (
          <div className="mx-auto thread-width pb-3">{chatAi.card}</div>
        )}
      </div>

      {/* The scrolling log takes focus, so the keyboard can scroll it too. */}
      <div
        ref={scroller}
        role="log"
        tabIndex={0}
        aria-label={`Conversation with ${bot.name}`}
        aria-busy={reply !== null}
        onScroll={(event) => {
          const element = event.currentTarget;
          following.current =
            element.scrollHeight - element.scrollTop - element.clientHeight <=
            FOLLOW_SLACK;
        }}
        className="
          flex min-h-24 flex-1 flex-col overflow-y-auto px-4
          focus-visible:inset-ring-2 focus-visible:inset-ring-ring
          focus-visible:outline-none
          sm:px-6
        "
      >
        <div
          ref={log}
          className="mx-auto flex w-full thread-width flex-1 flex-col py-6"
        >
          {items.length === 0 ? (
            <div
              className="
                flex flex-1 flex-col items-center justify-center gap-6 py-12
              "
            >
              <div className="flex flex-col items-center gap-1 text-center">
                <p className="text-lg font-semibold text-foreground">
                  No messages with {bot.name} yet
                </p>
                <p className="text-sm text-muted-foreground">
                  Chat, or act on a node with a command.
                </p>
              </div>
              {/* The Connect AI card comes first; "Command help" stays below. */}
              {chatAi.card === null ? (
                <div className="w-full rounded-2xl bg-surface p-5">
                  <CommandHelp botName={bot.name} />
                </div>
              ) : null}
            </div>
          ) : (
            <ol className="mt-auto flex flex-col gap-1">
              {items.map((item, index) => {
                const author = authorOf(item);
                const before = items[index - 1];
                const after = items[index + 1];
                return (
                  <Entry
                    key={item.key}
                    item={item}
                    bot={bot}
                    engine={engine}
                    start={
                      author === null ||
                      before === undefined ||
                      authorOf(before) !== author
                    }
                    end={
                      author === null ||
                      after === undefined ||
                      authorOf(after) !== author
                    }
                    cutoff={cutoff}
                  />
                );
              })}
            </ol>
          )}
          {chatAi.notice}
        </div>
      </div>

      <div
        className="
          flex min-h-0 flex-col px-4 pt-2 safe-bottom
          sm:px-6
        "
      >
        <Composer
          engine={engine}
          bot={bot}
          replying={reply !== null || activity === "replying"}
          turn={reply?.turn ?? 0n}
        />
      </div>
    </section>
  );
}
