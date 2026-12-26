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

/** The engine writes `<title>: <answer>`. Later colons can be user text. */
function AnswerLine({ line }: { readonly line: string }) {
  const colon = line.indexOf(": ");
  if (colon <= 0 || colon + 2 === line.length) {
    return <PlainText text={line} />;
  }

  const question = line.slice(0, colon);
  const answer = line.slice(colon + 2);
  const standalone = question.endsWith("?") || question.endsWith("？");
  // A label with a colon of its own has no unambiguous split.
  if (!standalone && answer.includes(": ")) {
    return <PlainText text={line} />;
  }

  return (
    <>
      <PlainText text={question} />
      {standalone ? null : ":"}{" "}
      {answer === "Skipped" || answer === "Left to the bot" ? (
        <span
          className="
            ml-1 inline-block rounded-md bg-muted px-2 text-xs
            text-muted-foreground
          "
        >
          {answer}
        </span>
      ) : (
        <span
          className="
            inline-block max-w-full align-top font-medium text-foreground
          "
        >
          <PlainText text={answer} />
        </span>
      )}
    </>
  );
}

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
    <div
      className="
        flex max-w-full min-w-0 flex-col gap-2 rounded-xl bg-surface px-4 py-3
        text-sm wrap-anywhere text-muted-foreground
      "
    >
      <h3
        className="
          flex items-start gap-2 text-base font-semibold text-foreground
        "
      >
        <MessageCircleQuestionMark
          aria-hidden="true"
          className="mt-0.5 size-4 shrink-0 text-muted-foreground"
        />
        <span className="min-w-0">
          <PlainText text={title} />
        </span>
      </h3>
      {status === "answered" && summary !== "" ? (
        <ul className="flex flex-col gap-1 whitespace-pre-wrap">
          {summary.split("\n").map((line, index) => (
            // A closed summary never changes, and lines may repeat.
            <li key={index}>
              <AnswerLine line={line} />
            </li>
          ))}
        </ul>
      ) : null}
      <p className="text-xs">
        <PlainText
          text={
            status === "answered" ? `Answered by ${actor}` : endings[status]
          }
        />
      </p>
    </div>
  );
}
