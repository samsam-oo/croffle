import { useEffect, useId, useRef, useState } from "react";

import { Button, Checkbox, Input, cn } from "../../../ui";
import { PlainText } from "../PlainText";
import { MAX_OTHER_LENGTH, canSkip } from "./answers";
import { QuestionInput } from "./QuestionInput";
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
  /** Whether the bot is to remember the answer, or null if it cannot. */
  readonly remember: boolean | null;
  readonly onRemember: (remember: boolean) => void;
  readonly presentation: Presentation;
  readonly deviceKey: string;
  readonly screenshot?: string | undefined;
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
  remember,
  onRemember,
  presentation,
  deviceKey,
  screenshot,
}: Props) {
  const id = useId();
  const titleId = `${id}-title`;
  const descriptionId = `${id}-description`;
  const problemId = `${id}-problem`;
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
  const described = [
    question.description === undefined ? null : descriptionId,
    problem === null ? null : problemId,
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
          <span className="text-xs text-muted-foreground">Optional</span>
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
          <span className="font-medium text-foreground">Why it matters:</span>{" "}
          <PlainText text={question.reason} />
        </p>
      )}

      {way === "delegated" ? (
        <p role="status" className="text-sm wrap-anywhere text-foreground">
          {botName} will decide this.
        </p>
      ) : way === "skipped" ? (
        <p role="status" className="text-sm text-foreground">
          Skipped. {botName} gets no answer to this.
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
        />
      ) : (
        <QuickOptions question={question} onAnswer={onQuickAnswer} />
      )}
      {question.recommendation_reason === undefined ||
      way === "delegated" ||
      way === "skipped" ? null : (
        <p className="text-xs wrap-anywhere text-muted-foreground">
          <span className="font-medium text-foreground">
            Why {botName} suggests it:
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
              Something else
            </Button>
          ) : null}
          {delegate ? around("delegated", `Let ${botName} decide`) : null}
          {skip ? around("skipped", "Skip") : null}
        </div>
      ) : null}
      {answer?.state === "answered" && "other" in answer ? (
        <Input
          // It appears because the user asked to write.
          autoFocus
          aria-label="Your own answer"
          aria-invalid={problem !== null}
          aria-describedby={problem === null ? undefined : problemId}
          placeholder="Your own answer"
          maxLength={MAX_OTHER_LENGTH}
          value={answer.other}
          onChange={(event) => {
            onChange({ state: "answered", other: event.target.value });
          }}
        />
      ) : null}

      {problem === null ? null : (
        <p id={problemId} className="text-sm text-destructive">
          {problem}
        </p>
      )}
      {remember === null ? null : (
        <Checkbox
          checked={remember}
          label={`Remember my answer for later chats with ${botName}`}
          className="self-start"
          onCheckedChange={onRemember}
        />
      )}
    </div>
  );
}
