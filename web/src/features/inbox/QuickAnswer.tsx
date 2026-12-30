import { ArrowUp } from "lucide-react";
import { useState } from "react";

import { Button } from "../../ui";
import { answerProblem, isBlank, tooLarge } from "../chat/asking/answers";
import { TextInput } from "../chat/asking/FieldInputs";
import { QuickOptions } from "../chat/asking/QuickOptions";
import type { Answer, AskRequest, Question } from "../chat/asking/types";
import type { AskingView } from "../chat/asking/useAsking";
import type { Item } from "./api";
import type { InboxState } from "./useInbox";

/** Only a question whose entire context fits beside its answer. Never infer
 * the request from the chat alone: it may already have a different question. */
export function inlineQuestion(item: Item, requests: readonly AskRequest[]) {
  if (!item.pending || item.kind !== "question") return null;
  // Like an action of a hidden chat, read only in the channel approvals.
  if (item.session === "0") return null;
  const request = requests.find(
    ({ request_id, session_id }) =>
      request_id === item.target && session_id === item.session,
  );
  if (!request) return null;
  const {
    title,
    presentation = "form",
    description,
    questions,
  } = request.prompt;
  const [question] = questions;
  if (
    questions.length !== 1 ||
    !question ||
    (presentation !== "form" && presentation !== "quick_reply") ||
    description !== undefined ||
    question.description !== undefined ||
    question.reason !== undefined ||
    question.recommended !== undefined ||
    question.recommendation_reason !== undefined ||
    question.default !== undefined ||
    question.unit !== undefined ||
    question.screen === true ||
    question.take_control === true ||
    question.allow_other === true
  ) {
    return null;
  }
  const { type, options = [] } = question;
  if (type === "single_select") {
    if (
      options.length < 2 ||
      options.length > 5 ||
      options.some(
        (option) =>
          option.description !== undefined ||
          option.details !== undefined ||
          option.image !== undefined,
      )
    )
      return null;
  } else if (type !== "boolean" && type !== "text" && type !== "textarea") {
    return null;
  }
  return {
    requestId: request.request_id,
    question,
    body: title === question.title ? title : `${title} · ${question.title}`,
  };
}

export function QuickAnswer({
  requestId,
  question,
  labelId,
  item,
  state,
  submit,
  online,
}: {
  readonly requestId: string;
  readonly question: Question;
  readonly labelId: string;
  readonly item: Item;
  readonly state: InboxState;
  readonly submit: AskingView["submit"];
  readonly online: boolean;
}) {
  const [draft, setDraft] = useState<Answer>();
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  async function send(answer: Answer) {
    const answers = { [question.id]: answer };
    const invalid = answerProblem(question, answer);
    if (invalid !== null || tooLarge(answers)) {
      setProblem(invalid ?? "Shorten your answer and try again.");
      return;
    }
    setBusy(true);
    setProblem(null);
    try {
      await submit({ request_id: requestId, status: "answered", answers });
      if (!item.read) state.markRead([item.id]);
    } catch (error) {
      setBusy(false);
      setProblem(
        error instanceof Error ? error.message : "Could not send your answer.",
      );
    } finally {
      // A conflict also closes this question (answered on another device).
      state.refresh();
    }
  }

  return (
    <fieldset
      aria-labelledby={labelId}
      disabled={!online || busy}
      className="flex min-w-0 flex-col gap-2"
    >
      {question.type === "text" || question.type === "textarea" ? (
        <form
          className="flex items-end gap-2"
          onSubmit={(event) => {
            event.preventDefault();
            if (online && !busy && draft && !isBlank(draft)) void send(draft);
          }}
        >
          <div className="min-w-0 flex-1">
            <TextInput
              question={question}
              answer={draft}
              presentation="form"
              onChange={(next) => {
                setDraft(next);
                setProblem(null);
              }}
            />
          </div>
          <Button
            type="submit"
            size="icon"
            aria-label="Send answer"
            disabled={isBlank(draft)}
            className="
              mb-1
              pointer-coarse:mb-0
            "
          >
            <ArrowUp aria-hidden="true" className="size-4" />
          </Button>
        </form>
      ) : (
        <QuickOptions
          compact
          question={question}
          onAnswer={(answer) => {
            void send(answer);
          }}
        />
      )}
      {busy && (
        <p role="status" className="text-xs text-muted-foreground">
          Sending…
        </p>
      )}
      {problem !== null && (
        <p role="alert" className="text-sm wrap-anywhere text-destructive">
          {problem}
        </p>
      )}
    </fieldset>
  );
}
