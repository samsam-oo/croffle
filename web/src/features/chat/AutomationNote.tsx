import {
  Bell,
  BotMessageSquare,
  ClipboardCheck,
  type LucideIcon,
  Send,
  Zap,
} from "lucide-react";

import { cn } from "../../ui";
import { Arrival } from "./Arrival";
import { Disclosure } from "./Disclosure";
import { Lane } from "./Lane";
import { PlainText } from "./PlainText";
import { ReceiptTime } from "./ReceiptTime";
import { reveal } from "./text";
import type { Item } from "./timeline";

type Kind = Extract<Item, { type: "automation" }>["kind"];

const KINDS: Readonly<
  Record<
    Kind,
    {
      readonly title: string;
      readonly Icon: LucideIcon;
      /** The note is the user's own words, so its start names it. */
      readonly subject: boolean;
    }
  >
> = {
  check_back: { title: "Reminder", Icon: Bell, subject: true },
  reminder: { title: "Reminder", Icon: Bell, subject: false },
  scheduled: { title: "Scheduled prompt", Icon: Zap, subject: true },
  assignment: { title: "Delegated task", Icon: Send, subject: false },
  bot_message: {
    title: "Message from another bot",
    Icon: BotMessageSquare,
    subject: false,
  },
  report: { title: "Task results", Icon: ClipboardCheck, subject: false },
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
 * is, the start of a reminder or scheduled prompt, and when it arrived.
 * Opened, it shows the whole note as plain text. It opens by itself when
 * its automatic reply failed, and a reminder from before check-backs, which
 * nothing answers, is open from the start.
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
  /** When this device received it live; most events have none. */
  readonly time: number | undefined;
  /** Its automatic reply failed. */
  readonly failed: boolean;
  /** In a group chat, whose bots' lane is past an avatar column. */
  readonly group: boolean;
  /** Came in in sight, so it arrives softly, once. */
  readonly arriving: boolean;
}) {
  const { title, Icon, subject: named } = KINDS[kind];
  const subject = named ? subjectOf(text) : null;
  const suffix = failed ? "· reply failed" : null;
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
    ...(suffix === null ? [] : [suffix]),
  ].join(" ");
  return (
    <li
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
          summary={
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
              {suffix === null ? null : (
                <>
                  {" "}
                  <span className="min-w-0 truncate">{suffix}</span>
                </>
              )}
              {time === undefined ? null : (
                <span className="shrink-0 truncate">
                  <span aria-hidden="true">·</span>
                  <ReceiptTime time={time} />
                </span>
              )}
            </>
          }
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
    </li>
  );
}
