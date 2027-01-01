import { MessageCircleQuestionMark } from "lucide-react";
import { use, useId, useRef, useState } from "react";

import { useT, type PlainKey } from "../../../i18n";
import { cn } from "../../../ui";
import { withChatTitles } from "../chatReferences";
import { PlainText } from "../PlainText";
import { AskingContext } from "./cards";
import { QuickOptions } from "./QuickOptions";
import type { FriendAsk, Question } from "./types";

const YES = "yes";

/** What became of a card that takes no answer any more. */
const STATES: Readonly<
  Record<Exclude<FriendAsk["state"], "open">, PlainKey | "named">
> = {
  waiting: "named",
  answered: "named",
  not_asked: "chatAsking.friend.notAsked",
  closed: "chatAsking.friend.closed",
};

/**
 * A friend's bot offers to pass a question on to the friend, who gets it only
 * once the user says yes. It takes nothing but a yes or a no, and stays as a
 * record of what came of it. Key it by the request.
 */
export function FriendCard({
  ask,
  disabled = false,
}: {
  readonly ask: FriendAsk;
  /** The chat is archived, which takes no answers. */
  readonly disabled?: boolean;
}) {
  const t = useT();
  const asking = use(AskingContext);
  const titleId = useId();
  const card = useRef<HTMLElement>(null);
  /** What was said here; the list tells of it a moment later. */
  const [said, setSaid] = useState<"waiting" | "not_asked" | null>(null);
  const [problem, setProblem] = useState<Error | null>(null);
  const state = ask.state === "open" ? (said ?? "open") : ask.state;
  const { name } = ask;

  const answer = async (value: boolean) => {
    if (asking === null) return;
    setProblem(null);
    setSaid(value ? "waiting" : "not_asked");
    // The buttons go; the card keeps the keyboard's place.
    card.current?.focus();
    try {
      await asking.submit({
        request_id: ask.request_id,
        status: "answered",
        answers: { [YES]: { state: "answered", value } },
      });
    } catch (error) {
      setSaid(null);
      setProblem(error instanceof Error ? error : new Error(String(error)));
    }
  };

  const title = t("chatAsking.friend.title", { name });
  const question: Question = { id: YES, type: "boolean", title };
  const status =
    state === "open"
      ? null
      : STATES[state] === "named"
        ? t(
            state === "waiting"
              ? "chatAsking.friend.waiting"
              : "chatAsking.friend.answered",
            { name },
          )
        : t(STATES[state]);
  return (
    <article
      ref={card}
      data-slot="friend-ask"
      tabIndex={-1}
      aria-labelledby={titleId}
      className="
        flex w-full min-w-0 flex-col gap-3 rounded-xl bg-surface-raised px-4
        py-3 select-text
        focus-visible:outline-2 focus-visible:outline-offset-2
        focus-visible:outline-ring
      "
    >
      <header className="flex items-start gap-3">
        <MessageCircleQuestionMark
          aria-hidden="true"
          className={cn(
            "size-5 shrink-0",
            state === "open" ? "text-warning" : "text-muted-foreground",
          )}
        />
        <div className="flex min-w-0 flex-col gap-0.5">
          <p className="text-xs wrap-anywhere text-muted-foreground">
            <PlainText text={t("chatAsking.card.asks", { bot: ask.bot })} />
          </p>
          <h3
            id={titleId}
            className="text-base font-semibold wrap-anywhere text-foreground"
          >
            <PlainText text={title} />
          </h3>
          {state === "open" ? (
            <p className="text-sm wrap-anywhere text-muted-foreground">
              {t("chatAsking.friend.shares")}
              {ask.shared ? ` ${t("chatAsking.friend.everyone")}` : null}
            </p>
          ) : null}
        </div>
      </header>
      {/* It has none once the question was deleted. */}
      {ask.question === "" ? null : (
        <blockquote
          className="
            rounded-lg bg-surface px-3 py-2 text-sm wrap-anywhere
            whitespace-pre-wrap
          "
        >
          <PlainText text={withChatTitles(ask.question)} />
        </blockquote>
      )}
      {problem === null ? null : (
        <p role="alert" className="text-sm wrap-anywhere text-destructive">
          {problem.message}
        </p>
      )}
      {status === null ? (
        <fieldset disabled={disabled} className="min-w-0">
          <QuickOptions
            question={question}
            onAnswer={(choice) => {
              void answer(
                choice.state === "answered" &&
                  "value" in choice &&
                  choice.value === true,
              );
            }}
          />
        </fieldset>
      ) : (
        <p role="status" className="text-xs text-muted-foreground">
          <PlainText text={status} />
        </p>
      )}
    </article>
  );
}
