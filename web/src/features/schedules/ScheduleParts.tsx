import { MessageCircle, MessageCirclePlus } from "lucide-react";
import { useId, type ReactNode, type Ref } from "react";

import { t } from "../../i18n";
import { Badge, Button } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import type { Bot, ChatRoom, ChatTree } from "../connection";
import { botLabels, directLabel, labelText, shownTitle } from "../labels";
import { KINDS, providerName } from "../settings/channels";
import type { Schedule } from "./api";
import { briefTime, firstLine, ruleWords } from "./words";

/** The page's ID in Settings and the DOM ID its search result jumps to. */
export const SCHEDULES_ID = "schedules";

/** The bots and chats that schedules name. */
export interface Places {
  readonly bots: readonly Bot[];
  /** What each bot is called in a list. */
  readonly names: ReadonlyMap<number, string>;
  /** Undefined until loaded. */
  readonly tree: ChatTree | undefined;
}

export function placesOf(
  bots: readonly Bot[],
  tree: ChatTree | undefined,
): Places {
  return { bots, names: botLabels(bots), tree };
}

export function botName({ names }: Places, id: number): string {
  return names.get(id) ?? t("schedules.bot.unknown");
}

export function chatOf(places: Places, id: number): ChatRoom | undefined {
  return places.tree?.chats.find((chat) => chat.id === id);
}

/** Its home chat as the chat list calls it, or its channel by platform. */
export function homeName(schedule: Schedule, places: Places): string {
  const { channel } = schedule;
  if (channel !== null) {
    const known = KINDS.find((kind) => kind === channel.provider);
    // Without its connection the engine no longer knows the platform.
    const platform =
      known === undefined ? t("schedules.place.channel") : providerName(known);
    return [platform, channel.name].filter((part) => part !== "").join(" · ");
  }
  const chat = chatOf(places, schedule.session_id);
  if (chat === undefined) {
    return places.tree === undefined
      ? t("schedules.place.existing")
      : t("schedules.place.unknown");
  }
  if (chat.members.length > 0) return shownTitle(chat.title);
  return labelText(directLabel(botName(places, chat.botId), chat.title));
}

/** Its bot and where it runs, without naming the bot twice. */
function whereText(schedule: Schedule, places: Places): string {
  const bot = botName(places, schedule.bot_id);
  if (schedule.new_chat) return `${bot} · ${t("schedules.place.new")}`;
  const home = homeName(schedule, places);
  // Only its own direct chat already names it. A channel or a group may be
  // called like the bot.
  const chat =
    schedule.channel === null ? chatOf(places, schedule.session_id) : undefined;
  return chat?.members.length === 0 && chat.botId === schedule.bot_id
    ? home
    : `${bot} · ${home}`;
}

/** One schedule; the whole row opens it. */
export function ScheduleRow({
  ref,
  schedule,
  places,
  now,
  grouped = false,
  onOpen,
}: {
  readonly ref?: Ref<HTMLButtonElement> | undefined;
  readonly schedule: Schedule;
  readonly places: Places;
  readonly now: number;
  /**
   * In the list of every chat, under a heading that says the day or that it is
   * paused; else in the list of its own chat.
   */
  readonly grouped?: boolean;
  readonly onOpen: () => void;
}) {
  const { bot_id, due_at_ms, last_run, new_chat, paused, text } = schedule;
  // A chat's own list says where only if it is somewhere else.
  const where = grouped || new_chat ? whereText(schedule, places) : null;
  const Where = new_chat ? MessageCirclePlus : MessageCircle;
  const time = paused
    ? t("schedules.paused")
    : briefTime(due_at_ms, now, !grouped);
  return (
    <Button
      ref={ref}
      variant="ghost"
      aria-haspopup="dialog"
      onClick={onOpen}
      className="
        w-full min-w-0 justify-start gap-3 rounded-xl px-3 py-2 text-left
        font-normal whitespace-normal text-foreground
        max-sm:items-start
      "
    >
      <BotAvatar name={botName(places, bot_id)} botId={bot_id} />
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="flex min-w-0 items-baseline gap-3">
          <span className="min-w-0 flex-1 truncate text-base font-medium">
            {firstLine(text)}
          </span>
          {grouped && paused ? null : (
            <span className="shrink-0 text-sm font-medium tabular-nums">
              {time}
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
          {last_run?.outcome === "failed" ? (
            <Badge variant="destructive" dot className="sm:ml-auto">
              {t("schedules.lastFailed")}
            </Badge>
          ) : last_run?.outcome === "waiting" ? (
            <Badge variant="warning" dot className="sm:ml-auto">
              {t("schedules.outcome.waiting")}
            </Badge>
          ) : null}
        </span>
      </span>
    </Button>
  );
}

/** Where a prompt runs; a reminder always comes back to its own chat. */
export function RunsIn({
  value,
  disabled = false,
  onChange,
  children,
}: {
  /** Whether every run opens a new chat. */
  readonly value: boolean;
  readonly disabled?: boolean;
  readonly onChange: (newChat: boolean) => void;
  /** Which chat, shown only while it runs in the existing one. */
  readonly children: ReactNode;
}) {
  const id = useId();
  return (
    <div className="flex min-w-0 flex-col items-start gap-1">
      <span id={id} className="text-sm font-medium">
        {t("schedules.place")}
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
            disabled={disabled}
            aria-pressed={value === newChat}
            onClick={() => {
              if (value !== newChat) onChange(newChat);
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
            {newChat ? t("schedules.place.new") : t("schedules.place.existing")}
          </Button>
        ))}
      </div>
      {value || children === null ? null : (
        <div className="mt-1 max-w-full text-sm wrap-anywhere">{children}</div>
      )}
    </div>
  );
}
