import { ArrowRightLeft, CircleAlert, CircleStop } from "lucide-react";

import type { Bot, Engine } from "../connection";
import { BotAvatar } from "../bots/BotAvatar";
import { actorName } from "./actors";
import { PlainText } from "./PlainText";
import { providerNames, replyErrorMessage } from "./text";
import type { Reply as ReplyData } from "./timeline";

/**
 * One AI reply: the pieces streaming in while the turn is open, the complete
 * text once stored, or what arrived before it was stopped or failed. Each
 * switch to another account of the bot's order is shown before the text.
 */
export function Reply({
  reply,
  bot,
  engine,
}: {
  readonly reply: ReplyData;
  readonly bot: Bot;
  readonly engine: Engine;
}) {
  return (
    <li className="flex gap-3 pr-12">
      <BotAvatar name={bot.name} />
      <div className="flex min-w-0 flex-col gap-1">
        <span className="text-xs text-muted-foreground">
          <span className="font-medium text-foreground">{bot.name}</span>
          {reply.state === "streaming" ? " · replying" : null}
        </span>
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
        {reply.text === "" ? null : (
          <p
            className="
              text-base leading-normal wrap-break-word whitespace-pre-wrap
              text-foreground
            "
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
      </div>
    </li>
  );
}
