import { Globe } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";

import { useT } from "../../../i18n";
import { Button, cn } from "../../../ui";
import { PlainText } from "../PlainText";
import { canSkip } from "./answers";
import { AnswerField } from "./FieldInputs";
import type { PhotoField } from "./photos";
import { QuestionInput } from "./QuestionInput";
import { QuestionPictures } from "./QuestionPictures";
import { QuickOptions } from "./QuickOptions";
import type { Answer, Presentation, Question } from "./types";

/** How a question is answered: with its own input, or one of the ways around it. */
function wayOf(
  answer: Answer | undefined,
): "input" | "other" | "delegated" | "skipped" {
  if (answer === undefined) return "input";
  if (answer.state !== "answered") return answer.state;
  return "other" in answer ? "other" : "input";
}

interface Props {
  readonly question: Question;
  readonly answer: Answer | undefined;
  readonly onChange: (answer: Answer | undefined) => void;
  /** Sends an answer at once: the question then shows as a quick reply. */
  readonly onQuickAnswer?: ((answer: Answer) => void) | undefined;
  readonly botName: string;
  /** What keeps the answer from being sent, once the user tried. */
  readonly problem: string | null;
  /** The card's title already says it; it stays the accessible name. */
  readonly titleHidden: boolean;
  /** A new object moves the focus here. */
  readonly focus: object | null;
  readonly presentation: Presentation;
  readonly deviceKey: string;
  readonly screenshot?: string | undefined;
  /** Shows the bot's default browser; it answers nothing. */
  readonly onOpenBrowser: () => void;
  /** For a question answered with photos. */
  readonly photos?: PhotoField | undefined;
}

/** One question: why it is asked, its input, and the ways to not use that. */
export function AskQuestion({
  question,
  answer,
  onChange,
  onQuickAnswer,
  botName,
  problem,
  titleHidden,
  focus,
  presentation,
  deviceKey,
  screenshot,
  onOpenBrowser,
  photos,
}: Props) {
  const t = useT();
  const id = useId();
  const titleId = `${id}-title`;
  const descriptionId = `${id}-description`;
  const problemId = `${id}-problem`;
  const newlineId = `${id}-newline`;
  const group = useRef<HTMLDivElement>(null);
  /** The input's answer from before another way was chosen, to come back to. */
  const [kept, setKept] = useState<Answer | undefined>(undefined);

  useEffect(() => {
    if (focus !== null) group.current?.focus();
  }, [focus]);

  const way = wayOf(answer);
  const toggle = (chosen: boolean, next: Answer) => {
    if (chosen) {
      onChange(kept);
      return;
    }
    if (way === "input") setKept(answer);
    onChange(next);
  };
  const other = question.allow_other === true;
  const skip = canSkip(question);
  const delegate = question.allow_delegate === true;
  const free =
    way === "other" ||
    (way === "input" &&
      (question.type === "text" || question.type === "textarea"));
  // Its input has a line for it, so that nothing below moves.
  const tells = question.type === "photo" && way === "input";
  const described = [
    question.description === undefined ? null : descriptionId,
    problem === null && !tells ? null : problemId,
    free ? newlineId : null,
  ].filter((part) => part !== null);

  /** A button that settles the question without its input. */
  const around = (state: "delegated" | "skipped", label: string) => (
    <Button
      variant="ghost"
      size="sm"
      aria-pressed={onQuickAnswer === undefined ? way === state : undefined}
      onClick={() => {
        if (onQuickAnswer === undefined) {
          toggle(way === state, { state });
        } else {
          onQuickAnswer({ state });
        }
      }}
    >
      {label}
    </Button>
  );

  return (
    <div
      ref={group}
      role="group"
      tabIndex={-1}
      aria-labelledby={titleId}
      aria-describedby={
        described.length === 0 ? undefined : described.join(" ")
      }
      className="
        flex min-w-0 flex-col gap-2 rounded-md
        focus-visible:outline-2 focus-visible:outline-offset-2
        focus-visible:outline-ring
      "
    >
      <div
        className={cn(
          "flex flex-wrap items-baseline gap-x-2",
          titleHidden && "sr-only",
        )}
      >
        <p
          id={titleId}
          className="
            min-w-0 text-base font-medium wrap-anywhere text-foreground
          "
        >
          <PlainText text={question.title} />
        </p>
        {question.required === false ? (
          <span className="text-xs text-muted-foreground">
            {t("chatAsking.question.optional")}
          </span>
        ) : null}
      </div>
      {question.description === undefined ? null : (
        <p
          id={descriptionId}
          className="
            text-sm wrap-anywhere whitespace-pre-wrap text-muted-foreground
          "
        >
          <PlainText text={question.description} />
        </p>
      )}
      {question.reason === undefined ? null : (
        <p className="text-xs wrap-anywhere text-muted-foreground">
          <span className="font-medium text-foreground">
            {t("chatAsking.question.reason")}
          </span>{" "}
          <PlainText text={question.reason} />
        </p>
      )}

      {question.images === undefined || question.images.length === 0 ? null : (
        <QuestionPictures question={question} deviceKey={deviceKey} />
      )}

      {question.take_control === true ? (
        <Button
          variant="secondary"
          className="self-start"
          onClick={onOpenBrowser}
        >
          <Globe aria-hidden="true" className="size-4" />
          {t("chatAsking.question.browser")}
        </Button>
      ) : null}
      {way === "delegated" ? (
        <p role="status" className="text-sm wrap-anywhere text-foreground">
          {t("chatAsking.question.delegated", { bot: botName })}
        </p>
      ) : way === "skipped" ? (
        <p role="status" className="text-sm text-foreground">
          {t("chatAsking.question.skipped")}
        </p>
      ) : onQuickAnswer === undefined ? (
        <QuestionInput
          question={question}
          // Another answer stands instead of the options.
          answer={way === "other" ? undefined : answer}
          onChange={onChange}
          deviceKey={deviceKey}
          screenshot={screenshot}
          presentation={presentation}
          photos={photos && { ...photos, lineId: problemId, missing: problem }}
        />
      ) : (
        <QuickOptions question={question} onAnswer={onQuickAnswer} />
      )}
      {question.recommendation_reason === undefined ||
      way === "delegated" ||
      way === "skipped" ? null : (
        <p className="text-xs wrap-anywhere text-muted-foreground">
          <span className="font-medium text-foreground">
            {t("chatAsking.question.recommendation", { bot: botName })}
          </span>{" "}
          <PlainText text={question.recommendation_reason} />
        </p>
      )}

      {other || delegate || skip ? (
        <div className="flex flex-wrap gap-1">
          {other ? (
            <Button
              variant="ghost"
              size="sm"
              aria-pressed={way === "other"}
              onClick={() => {
                toggle(way === "other", { state: "answered", other: "" });
              }}
            >
              {t("chatAsking.question.other")}
            </Button>
          ) : null}
          {delegate
            ? around(
                "delegated",
                t("chatAsking.question.delegate", { bot: botName }),
              )
            : null}
          {skip ? around("skipped", t("chatAsking.question.skip")) : null}
        </div>
      ) : null}
      {answer?.state === "answered" && "other" in answer ? (
        <AnswerField
          // It appears because the user asked to write.
          autoFocus
          long
          aria-label={t("chatAsking.question.otherField")}
          aria-invalid={problem !== null}
          aria-describedby={
            problem === null ? newlineId : `${newlineId} ${problemId}`
          }
          placeholder={t("chatAsking.question.otherField")}
          value={answer.other}
          onChange={(event) => {
            onChange({ state: "answered", other: event.target.value });
          }}
        />
      ) : null}

      {free ? (
        <p id={newlineId} className="text-xs text-muted-foreground">
          {t("chatAsking.field.newline")}
        </p>
      ) : null}

      {problem === null || tells ? null : (
        <p id={problemId} className="text-sm text-destructive">
          {problem}
        </p>
      )}
    </div>
  );
}
