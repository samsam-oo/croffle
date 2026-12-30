import { ArrowDownLeft, ArrowLeftRight, ArrowUpRight } from "lucide-react";

import { t, tx, useLocale } from "../../i18n";
import { cn } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import type { Bot } from "../connection";
import { ownTitle, shownTitle } from "../labels";
import { chatHref, navigate } from "../shell/navigation";
import { Arrival } from "./Arrival";
import { Disclosure } from "./Disclosure";
import { Lane } from "./Lane";
import { LogItem } from "./LogItem";
import { PlainText } from "./PlainText";
import { reveal } from "./text";
import type { Notice } from "./timeline";

/** What the app's own list says of a chat. */
export interface Place {
  /** Null for a chat with one bot that has no title of its own. */
  readonly title: string | null;
  /** It can be opened: neither it nor a folder around it is archived. */
  readonly open: boolean;
}

/** What tells which chat is at the other end of a notice. */
interface Names {
  /** What each bot is called now. */
  readonly labels: ReadonlyMap<number, string>;
  /** The chats there are, also with several bots; null while they load. */
  readonly places: ReadonlyMap<number, Place> | null;
}

/** The chat at the other end, as called now or else when it was sent. */
function partyOf(notice: Notice, { labels, places }: Names) {
  const place = places?.get(notice.chatId);
  const bot = labels.get(notice.botId) ?? notice.botName;
  const title = place === undefined ? ownTitle(notice.chatTitle) : place.title;
  return {
    title:
      title === null ? t("chat.notice.chatWith", { bot }) : shownTitle(title),
    // Between chats of the same bot, the title alone.
    bot: title === null || BigInt(notice.botId) === notice.by ? null : bot,
    open: places === null || place?.open === true,
  };
}

const WAYS = { in: "chat.notice.in", out: "chat.notice.out" } as const;

/** In or out, for the eye: the words beside it say so too. */
function WayIcon({ notice }: { readonly notice: Notice }) {
  const Icon = notice.direction === "in" ? ArrowDownLeft : ArrowUpRight;
  return <Icon aria-hidden="true" className="size-4 shrink-0" />;
}

/**
 * Which chat a notice is from or to, and whether the reply it started failed,
 * before any of its text. The title opens that chat, unless `linked` is off or
 * the chat is gone.
 */
function Party({
  notice,
  names,
  linked = true,
}: {
  readonly notice: Notice;
  readonly names: Names;
  readonly linked?: boolean;
}) {
  useLocale();
  const { title, bot, open } = partyOf(notice, names);
  const shown = (
    <bdi>
      <PlainText text={title} />
    </bdi>
  );
  return (
    <>
      <span className="sr-only">{t("chat.notice")} </span>
      {tx(WAYS[notice.direction], {
        chat:
          linked && open ? (
            <a
              href={chatHref(notice.chatId)}
              onClick={(event) => {
                // The row it is in stays as it is.
                event.stopPropagation();
                if (
                  event.metaKey ||
                  event.ctrlKey ||
                  event.shiftKey ||
                  event.altKey
                ) {
                  return;
                }
                event.preventDefault();
                navigate("chat", String(notice.chatId));
              }}
              className="
                rounded-sm font-medium text-foreground underline-offset-2
                hover:underline
                focus-visible:outline-2 focus-visible:outline-ring
              "
            >
              {shown}
            </a>
          ) : (
            <span className="font-medium text-foreground">{shown}</span>
          ),
      })}
      {bot === null ? null : (
        <>
          {" · "}
          <bdi>
            <PlainText text={bot} />
          </bdi>
        </>
      )}
      {notice.replyFailed ? ` · ${t("chat.notice.replyFailed")}` : null}
    </>
  );
}

/** The whole text, as plain text only: a model wrote it. */
function Body({
  text,
  className,
}: {
  readonly text: string;
  readonly className?: string;
}) {
  return (
    <p
      className={cn(
        "text-sm wrap-anywhere whitespace-pre-wrap text-foreground",
        className,
      )}
    >
      <PlainText text={text.trim()} />
    </p>
  );
}

/**
 * Consecutive notices between this chat and others under one row in the bot's
 * lane, as quiet as a run of tool calls: how many there are and the start of
 * the latest one. It opens to all of them, whole, each with a link to its
 * chat; a single one has that link on its row. It opens by itself when the
 * reply the latest one started failed. Those a bot sent where several may
 * speak stand among its messages as its tool calls do, under its name.
 */
export function NoticeStack({
  notices,
  group,
  sender,
  start,
  prompted,
  arriving,
  ...names
}: Names & {
  readonly notices: readonly Notice[];
  /** In a group chat, whose bots' lane is past an avatar column. */
  readonly group: boolean;
  /** The bot that sent them all, where that has to show, and its label. */
  readonly sender: { readonly bot: Bot; readonly name: string } | null;
  /** They open the messages of `sender`, so its avatar and name show. */
  readonly start: boolean;
  /** `sender` answers the note right above, so they sit close to it. */
  readonly prompted: boolean;
  /** Came in in sight, so it arrives softly, once. */
  readonly arriving: boolean;
}) {
  useLocale();
  const latest = notices.at(-1);
  if (latest === undefined) {
    return null;
  }
  const several = notices.length > 1;
  const count = t("chat.notice.count", { count: notices.length });
  // On one line; U+FEFF is a hidden character to show, though `\s` matches it.
  const preview = (/^.{1,300}/su.exec(latest.text.trim())?.[0] ?? "").replace(
    /[^\S\uFEFF]+/gu,
    " ",
  );
  const { title, bot } = partyOf(latest, names);
  // The whole line, hidden characters spelled out, for a pointer on a cut one.
  const line = reveal(
    `${several ? `${count}. ` : ""}${t(WAYS[latest.direction], { chat: title })}${bot === null ? "" : ` · ${bot}`}: ${preview}`,
  )
    .map((segment) => (segment.hidden ? segment.code : segment.text))
    .join("");
  return (
    <LogItem
      data-slot="notices"
      className={cn(
        `
          flex gap-2
          sm:gap-3 sm:pr-24
          lg:gap-2 lg:pr-10
        `,
        sender === null && "mt-3",
        sender !== null && start && (prompted ? "mt-1" : "mt-4"),
        sender !== null && start && !prompted && "sm:max-lg:mt-6",
      )}
    >
      <Lane
        named={group || sender !== null}
        arriving={arriving}
        className="
          pt-1
          lg:pt-0
        "
      >
        {sender !== null && start ? (
          <BotAvatar
            name={sender.bot.name}
            botId={sender.bot.id}
            size="thread"
          />
        ) : null}
      </Lane>
      <Arrival
        arriving={arriving}
        className="flex min-w-0 flex-1 flex-col items-start gap-1"
      >
        {sender !== null && start ? (
          <span className="px-1 text-xs text-muted-foreground">
            {sender.name}
          </span>
        ) : null}
        <Disclosure
          quiet
          open={latest.replyFailed}
          icon={
            notices.every(({ direction }) => direction === latest.direction) ? (
              <WayIcon notice={latest} />
            ) : (
              <ArrowLeftRight aria-hidden="true" className="size-4 shrink-0" />
            )
          }
          title={line}
          summary={
            <>
              {several ? (
                <>
                  <span className="shrink-0 font-medium text-foreground">
                    {count}
                  </span>{" "}
                </>
              ) : null}
              <span
                className={cn(
                  "min-w-0 truncate",
                  several && "group-open:hidden",
                )}
              >
                <Party notice={latest} names={names} linked={!several} />
                <span className="group-open:hidden">
                  {": "}
                  <PlainText text={preview} />
                </span>
              </span>
            </>
          }
        >
          {several ? (
            <ul className="flex flex-col gap-3">
              {notices.map((notice) => (
                <li key={notice.key} className="flex min-w-0 gap-2">
                  <WayIcon notice={notice} />
                  <div className="min-w-0">
                    <p className="wrap-anywhere">
                      <Party notice={notice} names={names} />
                    </p>
                    <Body text={notice.text} />
                  </div>
                </li>
              ))}
            </ul>
          ) : (
            <Body text={latest.text} className="pl-6" />
          )}
        </Disclosure>
      </Arrival>
    </LogItem>
  );
}
