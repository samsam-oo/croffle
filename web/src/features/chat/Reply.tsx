import { ArrowRightLeft, CircleAlert, CircleStop } from "lucide-react";
import type { ReactNode } from "react";

import { useT } from "../../i18n";
import type { Bot, Engine } from "../connection";
import { cn } from "../../ui";
import { bubble } from "./bubble";
import type { Participant } from "./mention";
import { MessageTime, type MessageBar } from "./MessageFoot";
import { MessageRow, Sender } from "./MessageRow";
import { MessageText, type MessageMenuEvent } from "./MessageText";
import { usePacedLength } from "./paced";
import { RowAvatar, WithBotMenu } from "./RowAvatar";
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
  end,
  participants,
  live,
  linked,
  onQuickActions,
}: {
  readonly reply: ReplyData;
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
        writing={streaming}
        participants={participants}
        linked={linked}
        onQuickActions={onQuickActions}
        className={cn(bubble(false, end))}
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
        bubble(false, end),
        `
          flex h-10 items-center gap-1
          lg:h-8
        `,
      )}
    >
      {[0, 1, 2].map((dot) => (
        <span
          key={dot}
          className="
            h-2 w-2 typing-dot rounded-full bg-muted-foreground
            lg:h-1 lg:w-1
          "
        />
      ))}
    </span>
  ) : null;
}

/**
 * One AI reply: the pieces streaming in while the turn is open, the complete
 * text once stored, or what arrived before it was stopped or failed. Each
 * switch to another account of the bot's order is shown before the text.
 * A reply that continues the bot's messages leaves out its avatar, as does
 * every one of a chat with one bot from `lg` up (see Lane); the name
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
  last = end,
  prompted = false,
  named = false,
  participants,
  live = false,
  arriving = false,
  linked = false,
  note,
  reactions,
  onQuickActions,
  barOf,
  onSwipe,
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
  /** No other message of the bot follows before someone else's: has the time. */
  readonly last?: boolean;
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
  /** See MessageRow. */
  readonly note?: ReactNode;
  readonly reactions?: ReactNode;
  /** Opens the Quick actions of the reply's text. */
  readonly onQuickActions: (event: MessageMenuEvent, text: string) => void;
  /** See MessageRow; neither for a reply without a word. */
  readonly barOf?: (() => MessageBar) | undefined;
  readonly onSwipe?: (() => void) | undefined;
}) {
  const t = useT();
  const streaming = reply.state === "streaming";
  // Of a reply that failed, all that arrived shows.
  const wordless = reply.text.trim() === "";
  return (
    // The thread that glides up to it is its only motion.
    <MessageRow
      mine={false}
      start={start}
      prompted={prompted}
      named={named}
      avatar={<RowAvatar bot={bot} />}
      arriving={arriving}
      effect="fade"
      state={
        last && reply.endedAtMs !== 0 ? (
          <MessageTime time={reply.endedAtMs} mine={false} />
        ) : null
      }
      note={note}
      reactions={wordless ? undefined : reactions}
      barOf={wordless ? undefined : barOf}
      onSwipe={wordless ? undefined : onSwipe}
    >
      {start ? (
        <Sender mine={false} shown={named}>
          <WithBotMenu bot={bot}>{name}</WithBotMenu>
          {streaming ? (
            <span className="sr-only"> · {t("chat.reply.writing")}</span>
          ) : null}
        </Sender>
      ) : null}
      {reply.fallbacks.map((fallback, index) => {
        const account = accounts?.get(Number(fallback.account));
        return (
          <p
            // Fallbacks only ever grow at the end, so the index is stable.
            key={index}
            className="
              flex items-center gap-1 px-1 text-xs text-muted-foreground
            "
          >
            <ArrowRightLeft aria-hidden="true" className="size-4 shrink-0" />
            {account === undefined
              ? t("chat.fallback.other", {
                  provider: providerNames[fallback.provider],
                })
              : t("chat.fallback.to", { account })}
          </p>
        );
      })}
      <Words
        reply={reply}
        end={end}
        participants={participants}
        live={live}
        linked={linked}
        onQuickActions={onQuickActions}
      />
      {reply.state === "stopped" ? (
        <p
          className={cn(
            "flex items-center gap-1 px-1 text-sm text-muted-foreground",
          )}
        >
          <CircleStop aria-hidden="true" className="size-4 shrink-0" />
          {t(
            reply.actorId === engine.deviceId
              ? "chat.reply.stopped"
              : "chat.reply.stoppedElsewhere",
          )}
        </p>
      ) : null}
      {reply.state === "failed" ? (
        <p
          aria-current={(linked && wordless) || undefined}
          tabIndex={-1}
          className={cn(
            `
              flex items-start gap-2 rounded-sm px-1 text-sm text-destructive
              transition-shadow duration-300 select-text
              focus-visible:outline-none
            `,
            linked && wordless && "ring-2 ring-primary",
          )}
        >
          <CircleAlert aria-hidden="true" className="size-4 shrink-0" />
          <span>
            <span className="font-medium">{t("chat.reply.failed")}</span> ·{" "}
            {replyErrorMessage(reply.code)}
          </span>
        </p>
      ) : null}
    </MessageRow>
  );
}
