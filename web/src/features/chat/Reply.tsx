import { ArrowRightLeft, CircleAlert, CircleStop } from "lucide-react";

import type { Bot, Engine } from "../connection";
import { BotAvatar } from "../bots/BotAvatar";
import { cn } from "../../ui";
import { actorName } from "./actors";
import { PlainText } from "./PlainText";
import { ReceiptTime } from "./ReceiptTime";
import { providerNames, replyErrorMessage } from "./text";
import type { Reply as ReplyData } from "./timeline";

/**
 * One AI reply: the pieces streaming in while the turn is open, the complete
 * text once stored, or what arrived before it was stopped or failed. Each
 * switch to another account of the bot's order is shown before the text.
 * A reply that continues the bot's messages leaves out its avatar and name.
 */
export function Reply({
  reply,
  bot,
  engine,
  start,
  time,
}: {
  readonly reply: ReplyData;
  readonly bot: Bot;
  readonly engine: Engine;
  /** Opens a group of the bot's consecutive messages. */
  readonly start: boolean;
  /** Local receipt time to show below, when it arrived live. */
  readonly time: number | undefined;
}) {
  const streaming = reply.state === "streaming";
  return (
    <li
      className={cn(
        `
          flex gap-3 pr-12
          sm:pr-24
        `,
        start && "mt-5",
      )}
    >
      {start ? (
        <BotAvatar name={bot.name} />
      ) : (
        <span aria-hidden="true" className="w-8 shrink-0" />
      )}
      <div className="flex min-w-0 flex-col items-start gap-1">
        {start ? (
          <span className="text-xs text-muted-foreground">
            <span className="font-medium text-foreground">{bot.name}</span>
            {streaming ? " · replying" : null}
          </span>
        ) : streaming ? (
          <span className="text-xs text-muted-foreground">Replying</span>
        ) : null}
        {reply.fallbacks.map((fallback, index) => (
          <p
            // Fallbacks only ever grow at the end, so the index is stable.
            key={index}
            className="flex items-center gap-1 text-xs text-muted-foreground"
          >
            <ArrowRightLeft aria-hidden="true" className="size-4 shrink-0" />
            Switched to {providerNames[fallback.provider]} account{" "}
            {fallback.account}
          </p>
        ))}
        {reply.text === "" ? (
          streaming ? (
            <span
              aria-hidden="true"
              className="
                flex items-center gap-1 rounded-2xl bg-bubble-other p-4
              "
            >
              <span className="h-2 w-2 rounded-full bg-muted-foreground" />
              <span className="h-2 w-2 rounded-full bg-muted-foreground/60" />
              <span className="h-2 w-2 rounded-full bg-muted-foreground/30" />
            </span>
          ) : null
        ) : (
          <p
            className={cn(
              `
                rounded-2xl bg-bubble-other px-4 py-2 text-lg leading-normal
                wrap-break-word whitespace-pre-wrap text-foreground
              `,
              start ? null : "rounded-tl-md",
            )}
          >
            <PlainText text={reply.text} />
          </p>
        )}
        {reply.state === "stopped" ? (
          <p className="flex items-center gap-1 text-sm text-muted-foreground">
            <CircleStop aria-hidden="true" className="size-4 shrink-0" />
            Reply stopped by {actorName(reply.actorId, engine)}
          </p>
        ) : null}
        {reply.state === "failed" ? (
          <p className="flex items-start gap-2 text-sm text-destructive">
            <CircleAlert aria-hidden="true" className="size-4 shrink-0" />
            <span>
              <span className="font-medium">Reply failed</span> ·{" "}
              {replyErrorMessage(reply.code)}
            </span>
          </p>
        ) : null}
        {time === undefined ? null : <ReceiptTime time={time} />}
      </div>
    </li>
  );
}
