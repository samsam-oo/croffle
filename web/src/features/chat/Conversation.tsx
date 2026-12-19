import { useEffect, useId, useMemo, useRef } from "react";

import type { Bot, Engine } from "../connection";
import { BotAvatar } from "../bots/BotAvatar";
import { Badge, cn, type BadgeProps } from "../../ui";
import { actorName } from "./actors";
import { ApprovalCard } from "./ApprovalCard";
import { ChannelEntry } from "./ChannelEntry";
import { CommandHelp } from "./CommandHelp";
import { Composer } from "./Composer";
import { Outcome } from "./Outcome";
import { PlainText } from "./PlainText";
import {
  activityOf,
  buildTimeline,
  type Activity,
  type Item,
} from "./timeline";
import { parseAction, parseChannelCommand } from "./text";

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

function Entry({
  item,
  bot,
  engine,
}: {
  readonly item: Item;
  readonly bot: Bot;
  readonly engine: Engine;
}) {
  switch (item.type) {
    case "user": {
      const actor = actorName(item.actorId, engine);
      return (
        <li className="flex flex-col items-end gap-1 pl-12">
          <span className="text-xs text-muted-foreground">
            {actor === "you" ? "You" : `From ${actor}`}
          </span>
          <p
            className={cn(
              `
                max-w-full rounded-lg bg-muted px-4 py-2 leading-normal
                wrap-break-word whitespace-pre-wrap text-foreground
              `,
              parseAction(item.text) || parseChannelCommand(item.text)
                ? "font-mono text-sm"
                : "text-base",
            )}
          >
            <PlainText text={item.text} />
          </p>
        </li>
      );
    }
    case "assistant":
      return (
        <li className="flex gap-3 pr-12">
          <BotAvatar name={bot.name} />
          <div className="flex min-w-0 flex-col gap-1">
            <span className="text-xs font-medium text-foreground">
              {bot.name}
            </span>
            <p
              className="
                text-base leading-normal wrap-break-word whitespace-pre-wrap
                text-foreground
              "
            >
              <PlainText text={item.text} />
            </p>
          </div>
        </li>
      );
    case "approval":
      return (
        <li className="flex flex-col">
          <ApprovalCard approval={item} engine={engine} />
        </li>
      );
    case "channel":
      return (
        <li className="flex flex-col pr-12">
          <ChannelEntry message={item} />
        </li>
      );
    case "outcome":
      return (
        <li className="flex flex-col">
          <Outcome outcome={item} actor={actorName(item.actorId, engine)} />
        </li>
      );
    case "note":
      return (
        <li
          className="
            self-center text-center text-xs wrap-break-word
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
 * node results, and approval cards, the reply streaming in, and the
 * composer. Every text from the engine is rendered as plain text.
 */
export function Conversation({
  engine,
  bot,
}: {
  readonly engine: Engine;
  readonly bot: Bot;
}) {
  const headingId = useId();
  const scroller = useRef<HTMLDivElement>(null);
  const following = useRef(true);

  const items = useMemo(
    () => buildTimeline(engine.events, bot.sessionId),
    [engine.events, bot.sessionId],
  );
  const activity = activityOf(items);
  // The stream belongs to the open turn; once the stored reply arrives it
  // is shown from the log instead, never twice.
  const stream =
    engine.stream?.sessionId === bot.sessionId && activity === "replying"
      ? engine.stream.text
      : "";
  const badge = activityBadges[activity];

  useEffect(() => {
    following.current = true;
  }, [bot.sessionId]);

  useEffect(() => {
    const element = scroller.current;
    if (element && following.current) {
      element.scrollTop = element.scrollHeight;
    }
  }, [items, stream, bot.sessionId]);

  return (
    <section
      aria-labelledby={headingId}
      className="flex min-h-0 flex-1 flex-col"
    >
      <header
        className="
          flex items-center gap-3 border-b border-border px-4 py-3
          sm:px-6
        "
      >
        <BotAvatar name={bot.name} size="lg" />
        <h2
          id={headingId}
          className="min-w-0 truncate text-lg font-semibold text-foreground"
        >
          {bot.name}
        </h2>
        <Badge variant={badge.variant} dot className="ml-auto">
          {badge.label}
        </Badge>
      </header>

      <div
        ref={scroller}
        onScroll={(event) => {
          const element = event.currentTarget;
          following.current =
            element.scrollHeight - element.scrollTop - element.clientHeight <=
            FOLLOW_SLACK;
        }}
        className="
          flex flex-1 flex-col px-4 py-6
          sm:px-6
          lg:min-h-0 lg:overflow-y-auto
        "
      >
        <div
          role="log"
          aria-label={`Conversation with ${bot.name}`}
          aria-busy={stream !== ""}
          className="
            mx-auto flex w-full flex-1 flex-col gap-6
            xl:w-5/6
          "
        >
          {items.length === 0 ? (
            <div
              className="
                flex flex-1 flex-col items-center justify-center gap-4 py-12
              "
            >
              <div className="flex flex-col items-center gap-1 text-center">
                <p className="text-base font-medium text-foreground">
                  No messages with {bot.name} yet
                </p>
                <p className="text-sm text-muted-foreground">
                  Chat, or act on a node with a command.
                </p>
              </div>
              <div
                className="
                  w-full rounded-lg border border-border bg-card p-4 shadow-sm
                "
              >
                <CommandHelp botName={bot.name} />
              </div>
            </div>
          ) : (
            <ol className="flex flex-col gap-4">
              {items.map((item) => (
                <Entry key={item.key} item={item} bot={bot} engine={engine} />
              ))}
              {stream === "" ? null : (
                <li className="flex gap-3 pr-12">
                  <BotAvatar name={bot.name} />
                  <div className="flex min-w-0 flex-col gap-1">
                    <span className="text-xs text-muted-foreground">
                      <span className="font-medium text-foreground">
                        {bot.name}
                      </span>{" "}
                      · replying
                    </span>
                    <p
                      className="
                        text-base leading-normal wrap-break-word
                        whitespace-pre-wrap text-foreground
                      "
                    >
                      <PlainText text={stream} />
                    </p>
                  </div>
                </li>
              )}
            </ol>
          )}
        </div>
      </div>

      <div
        className="
          sticky bottom-0 z-sticky border-t border-border bg-background px-4
          py-4
          sm:px-6
          lg:static
        "
      >
        <Composer engine={engine} bot={bot} activity={activity} />
      </div>
    </section>
  );
}
