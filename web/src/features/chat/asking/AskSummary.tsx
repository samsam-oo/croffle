import { MessageCircleQuestionMark } from "lucide-react";

import { useT, type PlainKey } from "../../../i18n";
import type { Engine } from "../../connection";
import { withChatTitles } from "../chatReferences";
import { ImageGallery } from "../ImageGallery";
import { PlainText } from "../PlainText";
import type { Resolved } from "./resolved";

/** How a question that got no answer ended. */
const endings: Readonly<
  Record<Exclude<Resolved["status"], "answered">, PlainKey>
> = {
  cancelled: "chatAsking.summary.cancelled",
  expired: "chatAsking.summary.expired",
  interrupted: "chatAsking.summary.interrupted",
};

/** What the engine writes for a question the user did not answer. */
const unanswered: ReadonlyMap<string, PlainKey> = new Map([
  ["Skipped", "chatAsking.summary.skipped"],
  ["Left to the bot", "chatAsking.summary.delegated"],
]);

/** The engine writes `<title>: <answer>`. Later colons can be user text. */
function AnswerLine({
  line,
  photos,
}: {
  readonly line: string;
  /** Whether any answer is photos, which the engine only counts. */
  readonly photos: boolean;
}) {
  const t = useT();
  const colon = line.indexOf(": ");
  if (colon <= 0 || colon + 2 === line.length) {
    return <PlainText text={line} />;
  }

  const question = line.slice(0, colon);
  const said = line.slice(colon + 2);
  const count = photos ? /^([1-6]) photos?$/u.exec(said)?.[1] : undefined;
  const answer =
    count === undefined
      ? said
      : t("chatAsking.summary.photos", { count: Number(count) });
  const standalone = question.endsWith("?") || question.endsWith("？");
  // A label with a colon of its own has no unambiguous split.
  if (!standalone && answer.includes(": ")) {
    return <PlainText text={line} />;
  }

  const without = unanswered.get(answer);
  return (
    <>
      <PlainText text={question} />
      {standalone ? null : ":"}{" "}
      {without !== undefined ? (
        <span
          className="
            ml-1 inline-block rounded-md bg-muted px-2 text-xs
            text-muted-foreground
          "
        >
          {t(without)}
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
  cursor,
  engine,
  actor,
}: {
  readonly resolved: Resolved;
  /** The event that closed it, which has the photos. */
  readonly cursor: bigint;
  readonly engine: Pick<Engine, "key" | "log">;
  /** Who answered, already named. */
  readonly actor: string;
}) {
  const t = useT();
  const { status, title, summary, photos } = resolved;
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
              <AnswerLine line={withChatTitles(line)} photos={photos > 0} />
            </li>
          ))}
        </ul>
      ) : null}
      <p className="text-xs">
        <PlainText
          text={
            status === "answered"
              ? t("chatAsking.summary.answeredBy", { actor })
              : t(endings[status])
          }
        />
      </p>
      {photos === 0 ? null : (
        <ImageGallery small engine={engine} cursor={cursor} count={photos} />
      )}
    </div>
  );
}
