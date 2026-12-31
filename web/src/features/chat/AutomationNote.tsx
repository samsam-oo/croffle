import {
  Bell,
  BotMessageSquare,
  MessageCircleReply,
  ClipboardCheck,
  type LucideIcon,
  Send,
  Zap,
} from "lucide-react";
import { Fragment } from "react";

import { t, useLocale, type PlainKey } from "../../i18n";
import { cn } from "../../ui";
import { Arrival } from "./Arrival";
import { Disclosure } from "./Disclosure";
import { Lane } from "./Lane";
import { LogItem } from "./LogItem";
import { clockTime, exactTime } from "./messageTime";
import { PlainText } from "./PlainText";
import { isResumed, reveal } from "./text";
import type { Item } from "./timeline";

type Kind = Extract<Item, { type: "automation" }>["kind"];

const KINDS: Readonly<
  Record<
    Kind,
    {
      readonly title: PlainKey;
      readonly Icon: LucideIcon;
      /** The note is the user's own words, so its start names it. */
      readonly subject: boolean;
    }
  >
> = {
  check_back: {
    title: "chatTools.automation.reminder",
    Icon: Bell,
    subject: true,
  },
  reminder: {
    title: "chatTools.automation.reminder",
    Icon: Bell,
    subject: false,
  },
  scheduled: {
    title: "chatTools.automation.scheduled",
    Icon: Zap,
    subject: true,
  },
  assignment: {
    title: "chatTools.automation.assignment",
    Icon: Send,
    subject: false,
  },
  bot_message: {
    title: "chatTools.automation.botMessage",
    Icon: BotMessageSquare,
    subject: false,
  },
  report: {
    title: "chatTools.automation.report",
    Icon: ClipboardCheck,
    subject: false,
  },
  friend_result: {
    title: "chatTools.automation.friendResult",
    Icon: MessageCircleReply,
    subject: false,
  },
};

/** Preview up to 48 code points without repeating a short, one-line note. */
function subjectOf(text: string): string | null {
  const whole = text.trim();
  const start = /^.{1,48}/u.exec(whole)?.[0];
  if (!start || start === whole) {
    return null;
  }
  return `${start.trimEnd()}…`;
}

/**
 * An event that started or fed an automatic turn, in the bot's lane with the
 * same disclosure as a tool call and a rule running on to the edge: what it
 * is, the start of a reminder or scheduled prompt, that work between bots
 * started once more after a restart, and when. Opened, it shows the
 * whole note as plain text. It opens by itself when its automatic reply
 * failed, and a reminder from before check-backs, which nothing answers, is
 * open from the start.
 */
export function AutomationNote({
  kind,
  text,
  time,
  failed,
  group,
  arriving,
  linked,
}: {
  readonly linked: boolean;
  readonly kind: Kind;
  readonly text: string;
  /** When it was logged, in Unix ms, or 0 if unknown. */
  readonly time: number;
  /** Its automatic reply failed. */
  readonly failed: boolean;
  /** In a group chat, whose bots' lane is past an avatar column. */
  readonly group: boolean;
  /** Came in in sight, so it arrives softly, once. */
  readonly arriving: boolean;
}) {
  useLocale();
  const { title: titleKey, Icon, subject: quoted } = KINDS[kind];
  const title = t(titleKey);
  const subject = quoted ? subjectOf(text) : null;
  const suffixes = [
    ...(isResumed(kind, text)
      ? [`· ${t("chatTools.automation.resumed")}`]
      : []),
    ...(failed ? [`· ${t("chatTools.suffix.replyFailed")}`] : []),
  ];
  // The whole line, hidden characters spelled out, for a pointer on a cut one.
  const line = [
    title,
    ...(subject === null
      ? []
      : [
          reveal(subject)
            .map((segment) => (segment.hidden ? segment.code : segment.text))
            .join(""),
        ]),
    ...suffixes,
  ].join(" ");
  const summary = (
    <>
      <span className="min-w-0 truncate font-medium text-foreground">
        {title}
      </span>
      {subject === null ? null : (
        <>
          {" "}
          <span className="min-w-0 truncate">
            <PlainText text={subject} />
          </span>
        </>
      )}
      {suffixes.map((suffix) => (
        <Fragment key={suffix}>
          {" "}
          <span className="min-w-0 truncate">{suffix}</span>
        </Fragment>
      ))}
      {time === 0 ? null : (
        <span className="shrink-0 truncate">
          <span aria-hidden="true">·</span>
          <time
            dateTime={new Date(time).toISOString()}
            title={exactTime(time)}
            className="px-2"
          >
            {clockTime(time)}
          </time>
        </span>
      )}
    </>
  );
  return (
    <LogItem
      className="
        mt-6 flex gap-3
        lg:mt-4 lg:gap-2
      "
    >
      <Lane named={group} />
      <Arrival
        arriving={arriving}
        className="flex min-w-0 flex-1 items-center gap-3"
      >
        <Disclosure
          quiet
          className="peer"
          open={failed || kind === "reminder"}
          icon={<Icon aria-hidden="true" className="size-4 shrink-0" />}
          title={line}
          summary={summary}
        >
          <p
            tabIndex={linked ? -1 : undefined}
            aria-current={linked || undefined}
            className={cn(
              "text-sm wrap-break-word whitespace-pre-wrap text-foreground",
              linked && "outline-2 outline-ring",
            )}
          >
            <PlainText text={text} />
          </p>
        </Disclosure>
        <span
          aria-hidden="true"
          className="
            min-w-4 flex-1 border-t border-border
            peer-open:hidden
          "
        />
      </Arrival>
    </LogItem>
  );
}
