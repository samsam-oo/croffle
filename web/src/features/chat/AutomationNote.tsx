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
import { ActivityRow, type InRun } from "./ActivityRow";
import { Arrival } from "./Arrival";
import { Disclosure } from "./Disclosure";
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
 * An event that started or fed an automatic turn, as a row of activity: what
 * it is, the start of a reminder or scheduled prompt, that work between bots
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
  arriving,
  linked,
  ...run
}: InRun & {
  readonly linked: boolean;
  readonly kind: Kind;
  readonly text: string;
  /** When it was logged, in Unix ms, or 0 if unknown. */
  readonly time: number;
  /** Its automatic reply failed. */
  readonly failed: boolean;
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
      <span className="min-w-0 truncate">
        <span className="font-medium text-foreground">{title}</span>
        {subject === null ? null : (
          <>
            {" "}
            <PlainText text={subject} />
          </>
        )}
      </span>
      {suffixes.map((suffix) => (
        <Fragment key={suffix}>
          {" "}
          <span className="shrink-0">{suffix}</span>
        </Fragment>
      ))}
    </>
  );
  return (
    <ActivityRow {...run}>
      <Arrival arriving={arriving} effect="fade">
        <Disclosure
          row
          open={failed || kind === "reminder"}
          icon={<Icon aria-hidden="true" className="size-4 shrink-0" />}
          title={line}
          summary={summary}
          end={
            time === 0 ? undefined : (
              <time
                dateTime={new Date(time).toISOString()}
                title={exactTime(time)}
                className="tabular-nums"
              >
                {clockTime(time)}
              </time>
            )
          }
        >
          <p
            tabIndex={-1}
            aria-current={linked || undefined}
            className={cn(
              `
                rounded-sm text-sm wrap-break-word whitespace-pre-wrap
                text-foreground transition-shadow duration-300 select-text
                focus-visible:outline-none
              `,
              linked && "ring-2 ring-primary",
            )}
          >
            <PlainText text={text} />
          </p>
        </Disclosure>
      </Arrival>
    </ActivityRow>
  );
}
