import { ArrowRightLeft, CircleAlert, CircleStop } from "lucide-react";

import type { Bot, Engine } from "../connection";
import { BotAvatar } from "../bots/BotAvatar";
import { cn } from "../../ui";
import { actorName } from "./actors";
import { Arrival } from "./Arrival";
import type { Participant } from "./mention";
import { MessageText, type MessageMenuEvent } from "./MessageText";
import { usePacedLength } from "./paced";
import { ReceiptTime } from "./ReceiptTime";
import { providerNames, replyErrorMessage } from "./text";
import type { Reply as ReplyData } from "./timeline";

/** A character that shows on its own, not as white space or a block mark. */
const VISIBLE = /[^\s#>*+`~=_|-]/u;

/**
 * The words of a reply as they flow in, or the dots before the first of them.
 * Apart from the rest of the reply, which no frame of that renders again.
 */
function Words({
  reply,
  start,
  end,
  participants,
  live,
  linked,
  onQuickActions,
}: {
  readonly reply: ReplyData;
  readonly start: boolean;
  readonly end: boolean;
  readonly participants: readonly Participant[] | undefined;
  readonly live: boolean;
  readonly linked: boolean;
  readonly onQuickActions: (event: MessageMenuEvent, text: string) => void;
}) {
  const streaming = reply.state === "streaming";
  const shown = usePacedLength(
    reply.text,
    (streaming || reply.state === "done") && !reply.beforeStep,
    live && streaming,
    !streaming,
  );
  // Until a character that is neither white space nor a block mark (a
  // heading's `#`, a list's `-`, a fence) shows, the bubble would be empty.
  // Marks alone wait while more may come, so the dots never return after a
  // bubble, and show once the reply is complete.
  const first = reply.text.search(VISIBLE);
  const written = reply.text.trim() !== "";
  const blank =
    first === -1
      ? streaming || !written || shown < reply.text.length
      : shown <= first;
  if (!blank) {
    return (
      <MessageText
        text={reply.text}
        length={shown}
        participants={participants}
        linked={linked}
        onQuickActions={onQuickActions}
        className={cn(
          `
            max-w-full rounded-2xl bg-bubble-other px-3 py-2 text-lg
            leading-normal wrap-break-word whitespace-pre-wrap text-foreground
            sm:text-base
            lg:px-4
          `,
          // Bubbles of one group meet with tighter corners.
          start ? "max-lg:rounded-tl-md" : "rounded-tl-md",
          end ? null : "rounded-bl-md",
        )}
      />
    );
  }
  // Still waiting for words, or for the first of them to show; an ended
  // reply without any waits for nothing.
  return streaming || written ? (
    <span
      data-slot="reply-waiting"
      aria-hidden="true"
      className={cn(
        `
          flex h-10 items-center gap-1 rounded-2xl bg-bubble-other px-3
          lg:px-4
        `,
        start ? "max-lg:rounded-tl-md" : "rounded-tl-md",
        end ? null : "rounded-bl-md",
      )}
    >
      {[0, 1, 2].map((dot) => (
        <span
          key={dot}
          className="h-2 w-2 typing-dot rounded-full bg-muted-foreground"
        />
      ))}
    </span>
  ) : null;
}

/**
 * One AI reply: the pieces streaming in while the turn is open, the complete
 * text once stored, or what arrived before it was stopped or failed. Each
 * switch to another account of the bot's order is shown before the text.
 * A reply that continues the bot's messages leaves out its avatar; the name
 * is for assistive technology only, as the header already shows it, unless
 * `named`, as in a group chat or for a guest, where it shows over each bot's
 * messages.
 *
 * Text that comes in while the reply is shown, including the rest that the
 * stored text adds, shows as a steady flow shortly behind it, unless motion
 * is reduced; text already there when it appears shows at once, so an
 * earlier reply never plays again, and a stopped or failed reply shows all
 * that arrived at once. Words that a tool call or approval follows show in
 * full at once, also those that arrive for them after it, so no step shows
 * below a sentence still being written.
 *
 * Until its first word shows, an open reply shows three dots moving in a
 * wave (`typing-dot`). They give way to the words, or go when the turn ends
 * without any.
 *
 * In a group, given its `participants`, each mention of them (or `@all`)
 * that starts the reply shows highlighted once revealed.
 */
export function Reply({
  reply,
  bot,
  name = bot.name,
  accounts,
  engine,
  start,
  end,
  prompted = false,
  time,
  named = false,
  participants,
  live = false,
  arriving = false,
  linked = false,
  onQuickActions,
}: {
  readonly reply: ReplyData;
  /** The bot that speaks. */
  readonly bot: Bot;
  /** What it is called, told apart from bots of the same name. */
  readonly name?: string;
  /** What each AI account is called, by its ID; without those not known. */
  readonly accounts?: ReadonlyMap<number, string>;
  readonly engine: Pick<Engine, "deviceId">;
  /** Opens a group of the bot's consecutive messages. */
  readonly start: boolean;
  /** Closes a group of the bot's consecutive messages. */
  readonly end: boolean;
  /** Answers the automation note right above it, so it sits close to it. */
  readonly prompted?: boolean;
  /** Local receipt time to show below, when it arrived live. */
  readonly time: number | undefined;
  /** Shows the bot's name over its messages, not to assistive technology only. */
  readonly named?: boolean;
  /** The group's bots; left out in a direct chat, whose replies name none. */
  readonly participants?: readonly Participant[] | undefined;
  /**
   * Came in while this view was open, so an open reply's first words flow
   * in too instead of showing at once.
   */
  readonly live?: boolean;
  /** Came in in sight, so it arrives softly, once, not again as it grows. */
  readonly arriving?: boolean;
  /** The message a link just opened. */
  readonly linked?: boolean;
  /** Opens the Quick actions of the reply's text. */
  readonly onQuickActions: (event: MessageMenuEvent, text: string) => void;
}) {
  const streaming = reply.state === "streaming";
  // Of a reply that failed, all that arrived shows.
  const wordless = reply.text.trim() === "";
  return (
    <li
      className={cn(
        `
          flex gap-2 pr-8
          sm:gap-3 sm:pr-24
        `,
        start && (prompted ? "mt-1" : "mt-4"),
        start && !prompted && "sm:mt-6",
      )}
    >
      {/* Centered on a one-line bubble. */}
      <Arrival arriving={arriving} effect="fade" className="w-8 shrink-0 pt-1">
        {start ? <BotAvatar name={bot.name} botId={bot.id} /> : null}
      </Arrival>
      {/* The thread that glides up to it is its only motion. */}
      <Arrival
        arriving={arriving}
        effect="fade"
        className="flex min-w-0 flex-col items-start gap-1"
      >
        {start ? (
          <span
            className={cn(
              named ? "px-1 text-xs text-muted-foreground" : "sr-only",
            )}
          >
            {name}
            {streaming ? <span className="sr-only"> · replying</span> : null}
          </span>
        ) : null}
        {reply.fallbacks.map((fallback, index) => (
          <p
            // Fallbacks only ever grow at the end, so the index is stable.
            key={index}
            className="
              flex items-center gap-1 px-1 text-xs text-muted-foreground
            "
          >
            <ArrowRightLeft aria-hidden="true" className="size-4 shrink-0" />
            Switched to{" "}
            {accounts?.get(Number(fallback.account)) ??
              `another ${providerNames[fallback.provider]} account`}
          </p>
        ))}
        <Words
          reply={reply}
          start={start}
          end={end}
          participants={participants}
          live={live}
          linked={linked}
          onQuickActions={onQuickActions}
        />
        {reply.state === "stopped" ? (
          <p
            className="
              flex items-center gap-1 px-1 text-sm text-muted-foreground
            "
          >
            <CircleStop aria-hidden="true" className="size-4 shrink-0" />
            Reply stopped by {actorName(reply.actorId, engine)}
          </p>
        ) : null}
        {reply.state === "failed" ? (
          <p
            aria-current={(linked && wordless) || undefined}
            tabIndex={linked && wordless ? -1 : undefined}
            className={cn(
              "flex items-start gap-2 px-1 text-sm text-destructive",
              linked && wordless && "outline-2 outline-ring",
            )}
          >
            <CircleAlert aria-hidden="true" className="size-4 shrink-0" />
            <span>
              <span className="font-medium">Reply failed</span> ·{" "}
              {replyErrorMessage(reply.code)}
            </span>
          </p>
        ) : null}
        {time === undefined ? null : <ReceiptTime time={time} />}
      </Arrival>
    </li>
  );
}
