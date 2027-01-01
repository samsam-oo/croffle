import { ArrowUp, MessageCircleQuestionMark } from "lucide-react";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";

import { useT, type PlainKey } from "../../../i18n";
import { Button, cn } from "../../../ui";
import { PlainText } from "../PlainText";
import {
  answerProblem,
  answersToSend,
  initialDraft,
  tooLarge,
  visibleQuestions,
  type Draft,
} from "./answers";
import { AskQuestion } from "./AskQuestion";
import type { Answer, AskRequest, Prompt, Submission } from "./types";

const MINUTE_MS = 60_000;

/** How long the bot still waits, by this device's clock. */
function TimeLeft({ until }: { readonly until: number }) {
  const t = useT();
  const [now, setNow] = useState(() => Date.now());
  const left = until - now;
  useEffect(() => {
    if (left <= 0) return undefined;
    // Again when the shown minute changes.
    const timer = window.setTimeout(
      () => {
        setNow(Date.now());
      },
      left % MINUTE_MS || MINUTE_MS,
    );
    return () => {
      window.clearTimeout(timer);
    };
  }, [left]);
  // Only the engine closes a request: this clock may be wrong.
  if (left <= 0) return t("chatAsking.card.overdue");
  return left <= MINUTE_MS
    ? t("chatAsking.card.lastMinute")
    : t("chatAsking.card.minutes", {
        minutes: String(Math.ceil(left / MINUTE_MS)),
      });
}

/** How far a wizard is. */
function Progress({
  step,
  total,
}: {
  readonly step: number;
  readonly total: number;
}) {
  const t = useT();
  return (
    <div className="flex flex-col gap-1">
      <p className="text-xs text-muted-foreground">
        {t("chatAsking.card.progress", {
          step: String(step + 1),
          total: String(total),
        })}
      </p>
      <div aria-hidden="true" className="flex gap-1">
        {Array.from({ length: total }, (_, index) => (
          <span
            key={index}
            className={cn(
              "h-1 flex-1 rounded-full",
              index <= step ? "bg-primary" : "bg-muted",
            )}
          />
        ))}
      </div>
    </div>
  );
}

/** One plain choice that is answered with a single tap. */
function isQuick({ presentation, questions }: Prompt): boolean {
  const [question] = questions;
  return (
    presentation === "quick_reply" &&
    questions.length === 1 &&
    (question?.type === "single_select" || question?.type === "boolean") &&
    // Its options need the picture of the screen beside them.
    question.screen !== true &&
    // Next to the button that opens the browser, a tap must not answer yet.
    question.take_control !== true
  );
}

interface Props {
  readonly request: AskRequest;
  /** Name of the bot that asks. */
  readonly botName: string;
  readonly deviceKey: string;
  /** Rejects with an error whose message the user can read. */
  readonly onSubmit: (submission: Submission) => Promise<void>;
  /** The latest picture of the bot's screen, if this page has it. */
  readonly screenshot?: string | undefined;
  /** Shows the bot's default browser, where the user can take control. */
  readonly onOpenBrowser: () => void;
  /** The chat is archived, which takes no answers. */
  readonly disabled?: boolean;
}

/**
 * What a bot asks while its turn waits: the user answers, lets the bot
 * decide, skips, or declines to answer at all. Defaults only fill in the
 * inputs; nothing is sent before the user does so. Any paired device may
 * answer; the first one wins. Key it by the request: the draft lives here.
 */
export function AskCard({
  request,
  botName,
  deviceKey,
  onSubmit,
  screenshot,
  onOpenBrowser,
  disabled = false,
}: Props) {
  const t = useT();
  const { prompt } = request;
  const quick = isQuick(prompt);
  const wizard = prompt.presentation === "wizard";
  const titleId = useId();
  const card = useRef<HTMLElement>(null);
  const [draft, setDraft] = useState<Draft>(() =>
    // A quick reply only marks its default: every tap there is an answer.
    quick ? new Map() : initialDraft(prompt),
  );
  /** The questions the user tried to go on from; only they show problems. */
  const [tried, setTried] = useState<ReadonlySet<string>>(new Set());
  /** The question last moved to: it takes the focus, and a wizard shows it. */
  const [place, setPlace] = useState<{ readonly id: string } | null>(null);
  const [phase, setPhase] = useState<
    "open" | "sending" | "answered" | "cancelled"
  >("open");
  /** An error tells itself what is wrong, each time it is shown. */
  const [problem, setProblem] = useState<Error | PlainKey | null>(null);

  const shown = visibleQuestions(prompt, draft);
  const step = Math.max(
    0,
    shown.findIndex(({ id }) => id === place?.id),
  );
  const current = wizard ? shown.slice(step, step + 1) : shown;
  const next = wizard ? shown[step + 1] : undefined;
  const previous = wizard ? shown[step - 1] : undefined;
  const free = shown.some(({ id, type }) => {
    const answer = draft.get(id);
    return (
      type === "text" ||
      type === "textarea" ||
      (answer?.state === "answered" && "other" in answer)
    );
  });
  const arrow = free && next === undefined;

  const change = (id: string, answer: Answer | undefined) => {
    setDraft((before) => {
      const after = new Map(before);
      if (answer === undefined) after.delete(id);
      else after.set(id, answer);
      return after;
    });
    setProblem(null);
  };

  const submit = async (submission: Submission) => {
    setPhase("sending");
    setProblem(null);
    // The controls are off now; the card keeps the keyboard's place.
    card.current?.focus();
    try {
      await onSubmit(submission);
      setPhase(submission.status);
    } catch (error) {
      setPhase("open");
      setProblem(
        error instanceof Error && error.message !== ""
          ? error
          : "chatAsking.send.notSent",
      );
    }
  };

  const send = (from: Draft) => {
    const answers = answersToSend(shown, from);
    if (tooLarge(answers)) {
      setProblem("chatAsking.send.tooLong");
      return;
    }
    void submit({
      request_id: request.request_id,
      status: "answered",
      answers,
    });
  };

  /** Goes to the next question, or sends after the last one. */
  const proceed = () => {
    if (phase !== "open") return;
    const checked = next === undefined ? shown : current;
    const bad = checked.find(
      (question) => answerProblem(question, draft.get(question.id)) !== null,
    );
    if (bad !== undefined) {
      setTried(new Set([...tried, ...checked.map(({ id }) => id)]));
      setPlace({ id: bad.id });
    } else if (next === undefined) {
      send(draft);
    } else {
      setPlace({ id: next.id });
    }
  };

  const busy = phase !== "open";
  const only = prompt.questions.length === 1;
  const sendLabel = only
    ? t("chatAsking.card.send")
    : t("chatAsking.card.sendAll");
  // A quick reply sends itself, except an answer in the user's own words.
  const sends = !quick || draft.size > 0;
  const until = request.expires_at_ms;
  let status: ReactNode = until === null ? null : <TimeLeft until={until} />;
  if (phase === "sending") status = t("chatAsking.card.sending");
  else if (phase === "answered") status = t("chatAsking.card.answered");
  else if (phase === "cancelled") status = t("chatAsking.card.closed");

  return (
    <article
      ref={card}
      tabIndex={-1}
      aria-labelledby={titleId}
      aria-busy={phase === "sending"}
      className="
        flex min-w-0 flex-col gap-4 rounded-xl bg-surface-raised px-4 py-3
        select-text
        focus-visible:outline-2 focus-visible:outline-offset-2
        focus-visible:outline-ring
      "
    >
      <header className="flex items-start gap-3">
        <MessageCircleQuestionMark
          aria-hidden="true"
          className="size-5 shrink-0 text-warning"
        />
        <div className="flex min-w-0 flex-col gap-0.5">
          <p className="text-xs wrap-anywhere text-muted-foreground">
            {t("chatAsking.card.asks", { bot: botName })}
          </p>
          <h3
            id={titleId}
            className="text-base font-semibold wrap-anywhere text-foreground"
          >
            <PlainText text={prompt.title} />
          </h3>
          {prompt.description === undefined ? null : (
            <p
              className="
                text-sm wrap-anywhere whitespace-pre-wrap text-muted-foreground
              "
            >
              <PlainText text={prompt.description} />
            </p>
          )}
        </div>
      </header>

      <form
        noValidate
        className="min-w-0"
        onSubmit={(event) => {
          event.preventDefault();
          // A single-line field in a mixed form must not send free answers.
          // Wizard Next and forms without free answers keep their behavior.
          if (!arrow) proceed();
        }}
      >
        <fieldset
          disabled={busy || disabled}
          className="flex min-w-0 flex-col gap-5"
        >
          {wizard && shown.length > 1 ? (
            <Progress step={step} total={shown.length} />
          ) : null}
          {current.map((question) => {
            const { id } = question;
            const answer = draft.get(id);
            return (
              <AskQuestion
                key={id}
                question={question}
                answer={answer}
                onChange={(value) => {
                  change(id, value);
                }}
                onQuickAnswer={
                  quick
                    ? (value) => {
                        send(new Map([[id, value]]));
                      }
                    : undefined
                }
                botName={botName}
                problem={tried.has(id) ? answerProblem(question, answer) : null}
                titleHidden={only && question.title === prompt.title}
                focus={place?.id === id ? place : null}
                presentation={prompt.presentation ?? "form"}
                deviceKey={deviceKey}
                screenshot={screenshot}
                onOpenBrowser={onOpenBrowser}
              />
            );
          })}

          {problem === null ? null : (
            <p role="alert" className="text-sm wrap-anywhere text-destructive">
              {typeof problem === "string" ? t(problem) : problem.message}
            </p>
          )}

          <div className="flex flex-wrap items-center gap-2">
            <p
              // The minutes counting down are not announced.
              role={busy ? "status" : undefined}
              className="mr-auto min-w-0 text-xs text-muted-foreground"
            >
              {status}
            </p>
            <div className="ml-auto flex flex-wrap justify-end gap-2">
              <Button
                variant="ghost"
                onClick={() => {
                  void submit({
                    request_id: request.request_id,
                    status: "cancelled",
                  });
                }}
              >
                {t("chatAsking.card.cancel")}
              </Button>
              {previous === undefined ? null : (
                <Button
                  variant="outline"
                  onClick={() => {
                    setPlace({ id: previous.id });
                  }}
                >
                  {t("chatAsking.card.back")}
                </Button>
              )}
              {sends ? (
                arrow ? (
                  <Button
                    size="icon"
                    aria-label={sendLabel}
                    className="rounded-lg"
                    onClick={proceed}
                  >
                    <ArrowUp aria-hidden="true" className="size-4" />
                  </Button>
                ) : (
                  <Button type="submit">
                    {next !== undefined ? t("chatAsking.card.next") : sendLabel}
                  </Button>
                )
              ) : null}
            </div>
          </div>
        </fieldset>
      </form>
    </article>
  );
}
