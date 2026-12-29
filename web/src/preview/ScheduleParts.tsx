import { MessageCircle, MessageCirclePlus } from "lucide-react";
import { useId, type ReactNode } from "react";

import { BotAvatar } from "../features/bots/BotAvatar";
import type { Bot, ChatRoom } from "../features/connection";
import { Badge, Button } from "../ui";
import {
  briefTime,
  chatLabel,
  firstLine,
  nextRun,
  ruleWords,
  type Schedule,
} from "./schedules";

/** The bots and chats that schedules name. */
export interface Places {
  readonly bots: readonly Bot[];
  readonly chats: readonly ChatRoom[];
}

export function botName({ bots }: Places, id: number): string {
  return bots.find((bot) => bot.id === id)?.name ?? "Unknown bot";
}

/** What the chat list calls the chat with this ID. */
export function chatName({ bots, chats }: Places, id: number): string {
  const chat = chats.find((entry) => entry.id === id);
  return chat === undefined ? "Deleted chat" : chatLabel(chat, bots);
}

/** Its bot and where it runs, without naming the bot twice. */
function whereText(schedule: Schedule, places: Places): string {
  const bot = botName(places, schedule.bot);
  if (schedule.new_chat) return `${bot} · New chat each time`;
  const chat = chatName(places, schedule.chat);
  return chat === bot || chat.startsWith(`${bot} · `)
    ? chat
    : `${bot} · ${chat}`;
}

/** What the last run left to look at, if anything. */
function attention(schedule: Schedule): string | null {
  switch (schedule.runs[0]?.outcome) {
    case "failed":
      return "Last run failed";
    case "waiting":
      return "Waiting for approval";
    default:
      return null;
  }
}

/** One schedule; the whole row opens it. */
export function ScheduleRow({
  schedule,
  places,
  grouped = false,
  onOpen,
}: {
  readonly schedule: Schedule;
  readonly places: Places;
  /**
   * In the list of every chat, under a heading that says the day or that it is
   * paused; else in the list of its own chat.
   */
  readonly grouped?: boolean;
  readonly onOpen: () => void;
}) {
  const next = schedule.paused ? null : nextRun(schedule);
  const time = next === null ? null : briefTime(next, !grouped);
  // A chat's own list says where only if it is somewhere else.
  const where =
    grouped || schedule.new_chat ? whereText(schedule, places) : null;
  const problem = attention(schedule);
  const Where = schedule.new_chat ? MessageCirclePlus : MessageCircle;
  return (
    <Button
      variant="ghost"
      aria-haspopup="dialog"
      onClick={onOpen}
      className="
        w-full min-w-0 justify-start gap-3 rounded-xl px-3 py-2 text-left
        font-normal whitespace-normal text-foreground
        max-sm:items-start
      "
    >
      <BotAvatar name={botName(places, schedule.bot)} botId={schedule.bot} />
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="flex min-w-0 items-baseline gap-3">
          <span className="min-w-0 flex-1 truncate text-base font-medium">
            {firstLine(schedule.text)}
          </span>
          {grouped && schedule.paused ? null : (
            <span className="shrink-0 text-sm font-medium tabular-nums">
              {schedule.paused ? "Paused" : time}
            </span>
          )}
        </span>
        <span
          className="
            flex min-w-0 flex-col items-start gap-x-3 gap-y-0.5 text-sm
            text-muted-foreground
            sm:flex-row sm:flex-wrap sm:items-center
          "
        >
          <span className="min-w-0 wrap-anywhere">{ruleWords(schedule)}</span>
          {where === null ? null : (
            <span className="flex min-w-0 items-center gap-1">
              <Where aria-hidden="true" className="size-4 shrink-0" />
              <span className="min-w-0 wrap-anywhere">{where}</span>
            </span>
          )}
          {problem === null ? null : (
            <Badge
              variant={
                problem === "Last run failed" ? "destructive" : "warning"
              }
              dot
              className="sm:ml-auto"
            >
              {problem}
            </Badge>
          )}
        </span>
      </span>
    </Button>
  );
}

/** Where a prompt runs; a reminder always comes back to its own chat. */
export function RunsIn({
  value,
  onChange,
  children,
}: {
  /** Whether every run opens a new chat. */
  readonly value: boolean;
  readonly onChange: (newChat: boolean) => void;
  /** Which chat, shown only while it runs in the existing one. */
  readonly children: ReactNode;
}) {
  const id = useId();
  return (
    <div className="flex min-w-0 flex-col items-start gap-1">
      <span id={id} className="text-sm font-medium">
        Runs in
      </span>
      <div
        role="group"
        aria-labelledby={id}
        className="grid w-full grid-cols-2 gap-1 rounded-xl bg-muted p-1"
      >
        {[false, true].map((newChat) => (
          <Button
            key={String(newChat)}
            size="sm"
            variant="ghost"
            aria-pressed={value === newChat}
            onClick={() => {
              onChange(newChat);
            }}
            className="
              min-w-0 rounded-lg px-2 text-sm whitespace-normal
              aria-pressed:bg-surface-raised aria-pressed:font-semibold
              aria-pressed:text-foreground aria-pressed:shadow-sm
              aria-pressed:hover:bg-surface-raised
              aria-pressed:hover:text-foreground
              aria-pressed:active:bg-surface-raised
            "
          >
            {newChat ? "New chat each time" : "Existing chat"}
          </Button>
        ))}
      </div>
      {value || children === null ? null : (
        <div className="mt-1 max-w-full text-sm wrap-anywhere">{children}</div>
      )}
    </div>
  );
}
