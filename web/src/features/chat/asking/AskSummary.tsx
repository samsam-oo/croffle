import { MessageCircleQuestionMark } from "lucide-react";

import { PlainText } from "../PlainText";
import type { Resolved } from "./resolved";

/** How a question that got no answer ended. */
const endings: Readonly<
  Record<Exclude<Resolved["status"], "answered">, string>
> = {
  cancelled: "Closed without an answer",
  expired: "Not answered in time",
  interrupted: "The bot stopped before an answer",
};

/**
 * The engine writes one `<title>: <answer>` line per question. A title that
 * is a question by itself needs no colon after it. Only a line's first `: `
 * can be told to end the title; a later one may be the user's own text.
 */
const QUESTION_COLON = /^((?:(?!: ).)*[?？]): /gmu;

/** A question once it is closed: what was asked, and what was answered. */
export function AskSummary({
  resolved,
  actor,
}: {
  readonly resolved: Resolved;
  /** Who answered, already named. */
  readonly actor: string;
}) {
  const { status, title, summary } = resolved;
  return (
    <div className="flex max-w-full min-w-0 items-start gap-2 text-sm">
      <MessageCircleQuestionMark
        aria-hidden="true"
        className="size-4 shrink-0 text-muted-foreground"
      />
      <div className="flex min-w-0 flex-col gap-0.5">
        <p className="font-medium wrap-break-word text-foreground">
          <PlainText text={title} />
        </p>
        {status === "answered" && summary !== "" ? (
          <p className="wrap-break-word whitespace-pre-wrap text-foreground">
            <PlainText text={summary.replace(QUESTION_COLON, "$1 ")} />
          </p>
        ) : null}
        <p className="text-xs text-muted-foreground">
          {status === "answered" ? `Answered by ${actor}` : endings[status]}
        </p>
      </div>
    </div>
  );
}
