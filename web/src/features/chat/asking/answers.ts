/**
 * The rules a request's answers follow, as the engine checks them: which
 * questions show, what each may be answered with, and what is sent.
 */
import { t } from "../../../i18n";
import { byteLength, reveal } from "../text";
import type { Answer, Answers, Prompt, Question } from "./types";

/** The answers so far, by question ID; also of questions no longer shown. */
export type Draft = ReadonlyMap<string, Answer>;

/** Largest answers accepted together, as JSON in bytes of UTF-8. */
const MAX_ANSWERS_BYTES = 32 * 1024;
/** Most characters of an answer given instead of the options. */
export const MAX_OTHER_LENGTH = 500;
/** The engine fills these defaults into prepared prompts. Count code points. */
export function maxTextLength(question: Question): number {
  return (
    question.validation?.max_length ??
    Math.max(
      question.validation?.min_length ?? 0,
      question.type === "textarea"
        ? 4000
        : question.type === "location"
          ? 300
          : 500,
    )
  );
}

/** How far from a step a number may be, for steps a double cannot hold. */
const STEP_TOLERANCE = 1e-6;

/** Whether nothing was answered yet; a cleared field is no answer. */
export function isBlank(answer: Answer | undefined): boolean {
  if (answer === undefined) return true;
  if (answer.state !== "answered") return false;
  if ("option" in answer) return answer.option === "";
  if ("options" in answer) return answer.options.length === 0;
  if ("other" in answer) return answer.other.trim() === "";
  if ("photos" in answer) return answer.photos.length === 0;
  if ("image_ids" in answer) return answer.image_ids.length === 0;
  const { value } = answer;
  if (typeof value === "string") return value.trim() === "";
  return (
    typeof value === "object" &&
    "start" in value &&
    value.start === "" &&
    value.end === ""
  );
}

export function canSkip(question: Question): boolean {
  return question.allow_skip === true || question.required === false;
}

function matches(
  answer: Answer | undefined,
  equals: string | boolean | number,
): boolean {
  if (answer?.state !== "answered") return false;
  if ("option" in answer) return answer.option === equals;
  if ("options" in answer) {
    return typeof equals === "string" && answer.options.includes(equals);
  }
  return "value" in answer && answer.value === equals;
}

/** The questions to answer now, in order; a hidden one hides those after it. */
export function visibleQuestions(
  prompt: Prompt,
  draft: Draft,
): readonly Question[] {
  const shown = new Set<string>();
  return prompt.questions.filter(({ id, visible_when: when }) => {
    if (
      when !== undefined &&
      !(
        shown.has(when.question) &&
        matches(draft.get(when.question), when.equals)
      )
    ) {
      return false;
    }
    shown.add(id);
    return true;
  });
}

/** The answer a question's default stands for, for the user to confirm. */
function defaultAnswer(question: Question): Answer | undefined {
  const { type, default: value } = question;
  if (value === undefined || type === "file" || type === "photo") {
    return undefined;
  }
  if (Array.isArray(value)) {
    return { state: "answered", options: value as readonly string[] };
  }
  const single =
    type === "single_select" ||
    type === "image_select" ||
    type === "entity_select";
  if (single) {
    return typeof value === "string"
      ? { state: "answered", option: value }
      : undefined;
  }
  return {
    state: "answered",
    value: value as Exclude<typeof value, readonly string[]>,
  };
}

/** The answers a request starts with: its defaults. */
export function initialDraft(prompt: Prompt): Draft {
  const draft = new Map<string, Answer>();
  for (const question of prompt.questions) {
    const answer = defaultAnswer(question);
    if (answer !== undefined) draft.set(question.id, answer);
  }
  return draft;
}

function missing(question: Question): string {
  const skip = canSkip(question);
  if (question.options !== undefined && question.type !== "ranking") {
    return t(
      skip ? "chatAsking.problem.chooseOrSkip" : "chatAsking.problem.choose",
    );
  }
  switch (question.type) {
    case "ranking":
      return t(
        skip ? "chatAsking.problem.orderOrSkip" : "chatAsking.problem.order",
      );
    case "file":
      return t(
        skip ? "chatAsking.problem.fileOrSkip" : "chatAsking.problem.file",
      );
    case "photo":
      return t(
        skip ? "chatAsking.problem.photoOrSkip" : "chatAsking.problem.photo",
      );
    case "date_range":
      return t(
        skip ? "chatAsking.problem.datesOrSkip" : "chatAsking.problem.dates",
      );
    default:
      return t(
        skip ? "chatAsking.problem.answerOrSkip" : "chatAsking.problem.answer",
      );
  }
}

/** The engine refuses characters that make text look different from what it is. */
function hiddenProblem(value: string, lines = false): string | null {
  if (!lines && /[\n\r\u2028\u2029]/u.test(value)) {
    return t("chatAsking.problem.hidden");
  }
  // CR is a line break too, including CRLF received in a default.
  const shown =
    lines && value.includes("\r") ? value.replaceAll("\r", "") : value;
  return reveal(shown).some(({ hidden }) => hidden)
    ? t("chatAsking.problem.hidden")
    : null;
}

function textProblem(value: string, question: Question): string | null {
  if (question.type === "color") {
    return /^#[0-9a-f]{6}$/u.test(value) ? null : t("chatAsking.problem.color");
  }
  const { min_length: min } = question.validation ?? {};
  const max = maxTextLength(question);
  // Code points, as the engine counts them.
  const length = Array.from(value).length;
  if (min !== undefined && length < min) {
    return t("chatAsking.problem.tooShort", { count: min, min: String(min) });
  }
  if (length > max) {
    return t("chatAsking.problem.tooLong", {
      count: max,
      max: String(max),
      length: String(length),
    });
  }
  return hiddenProblem(
    value,
    question.type === "text" || question.type === "textarea",
  );
}

function numberProblem(value: number, question: Question): string | null {
  const { min, max, step } = question.validation ?? {};
  if (!Number.isFinite(value)) return t("chatAsking.problem.number");
  if (min !== undefined && value < min) {
    return t("chatAsking.problem.min", { min: String(min) });
  }
  if (max !== undefined && value > max) {
    return t("chatAsking.problem.max", { max: String(max) });
  }
  if (step !== undefined && step > 0) {
    const steps = (value - (min ?? 0)) / step;
    if (Math.abs(steps - Math.round(steps)) > STEP_TOLERANCE) {
      return min === undefined || min === 0
        ? t("chatAsking.problem.step", { step: String(step) })
        : t("chatAsking.problem.stepFrom", {
            min: String(min),
            step: String(step),
          });
    }
  }
  return null;
}

/** What keeps an answer from being sent, or null. */
export function answerProblem(
  question: Question,
  answer: Answer | undefined,
): string | null {
  if (answer === undefined || isBlank(answer)) {
    // Asked for in the user's own words, so not a skipped question.
    if (answer?.state === "answered" && "other" in answer) {
      return t("chatAsking.problem.other");
    }
    return question.required === false ? null : missing(question);
  }
  if (answer.state !== "answered" || "option" in answer) return null;
  if ("other" in answer) {
    const length = Array.from(answer.other).length;
    return length > MAX_OTHER_LENGTH
      ? t("chatAsking.problem.tooLong", {
          count: MAX_OTHER_LENGTH,
          max: String(MAX_OTHER_LENGTH),
          length: String(length),
        })
      : hiddenProblem(answer.other, true);
  }
  if ("options" in answer) {
    const count = answer.options.length;
    if (question.type === "ranking") {
      return count === question.options?.length
        ? null
        : t("chatAsking.problem.orderAll");
    }
    const { min_selected: min, max_selected: max } = question.validation ?? {};
    if (min !== undefined && count < min) {
      return t("chatAsking.choice.atLeast", { min: String(min) });
    }
    return max !== undefined && count > max
      ? t("chatAsking.choice.atMost", { max: String(max) })
      : null;
  }
  // The card takes no more photos than fit.
  if (!("value" in answer)) return null;
  const { value } = answer;
  if (typeof value === "string") return textProblem(value, question);
  if (typeof value === "number") return numberProblem(value, question);
  if (typeof value === "boolean") return null;
  // QuestionInput takes only files the engine accepts; one it has not read,
  // or could not, has no content.
  if ("content" in value) {
    return value.content === "" ? t("chatAsking.problem.fileNotReady") : null;
  }
  if (value.start === "" || value.end === "") {
    return t("chatAsking.problem.dates");
  }
  // ISO dates sort as text.
  return value.start > value.end ? t("chatAsking.problem.endFirst") : null;
}

/**
 * What is sent: the visible questions only, those left empty as skipped.
 * They must have no problem. `uploads` are those of the photos, by their ID.
 */
export function answersToSend(
  questions: readonly Question[],
  draft: Draft,
  uploads: ReadonlyMap<number, string> = new Map(),
): Answers {
  return Object.fromEntries(
    questions.map(({ id }): [string, Answer] => {
      const answer = draft.get(id);
      if (answer === undefined || isBlank(answer)) {
        return [id, { state: "skipped" }];
      }
      return answer.state === "answered" && "photos" in answer
        ? [
            id,
            {
              state: "answered",
              image_ids: answer.photos.flatMap(
                (photo) => uploads.get(photo.id) ?? [],
              ),
            },
          ]
        : [id, answer];
    }),
  );
}

/** Whether the answers together are more than the engine accepts. */
export function tooLarge(answers: Answers): boolean {
  return byteLength(JSON.stringify(answers)) > MAX_ANSWERS_BYTES;
}
