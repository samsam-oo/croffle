import { ArrowDown, ArrowUp, MessageCircleQuestionMark } from "lucide-react";

import { useT } from "../../../i18n";
import { Button } from "../../../ui";
import { Arrival } from "../Arrival";
import { PlainText } from "../PlainText";
import type { AskPlace } from "../useMessageLog";

/**
 * The ways between an open question and what the bot said before it, which
 * shows first: a row over the end of the log while the question goes on below
 * it, and a button over the card for the way back.
 */
export function AskGuide({
  place,
  title,
  arriving,
  onAnswer,
  onBefore,
}: {
  readonly place: AskPlace;
  /** What the question is about. */
  readonly title: string;
  /** The chat is in sight, so what comes arrives softly. */
  readonly arriving: boolean;
  readonly onAnswer: () => void;
  readonly onBefore: () => void;
}) {
  const t = useT();
  if (place === "within") {
    return (
      <div
        className="
          pointer-events-none absolute inset-x-0 top-16 z-sticky flex
          justify-center px-4
          chat-narrow:top-24
        "
      >
        <Arrival arriving={arriving} className="flex">
          <Button
            variant="secondary"
            size="sm"
            className="pointer-events-auto rounded-full shadow-sm"
            onClick={onBefore}
          >
            <ArrowUp aria-hidden="true" className="size-4" />
            {t("chatAsking.guide.before")}
          </Button>
        </Arrival>
      </div>
    );
  }
  return place === "ahead" ? (
    <div
      className="
        pointer-events-none absolute inset-x-0 bottom-0 z-sticky px-3
        sm:px-6
      "
    >
      <Arrival arriving={arriving} className="mx-auto thread-width">
        <div
          data-slot="ask-guide"
          className="
            pointer-events-auto flex items-center gap-3 rounded-xl
            bg-surface-raised py-2 pr-2 pl-4 shadow-md
          "
        >
          <MessageCircleQuestionMark
            aria-hidden="true"
            className="size-5 shrink-0 text-warning"
          />
          <p className="min-w-0 flex-1 truncate text-sm font-medium">
            <PlainText text={title} />
          </p>
          <Button size="sm" className="rounded-lg text-sm" onClick={onAnswer}>
            {t("chatAsking.guide.answer")}
            <ArrowDown aria-hidden="true" className="size-4" />
          </Button>
        </div>
      </Arrival>
    </div>
  ) : null;
}
