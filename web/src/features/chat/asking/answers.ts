/**
 * The rules a request's answers follow, as the engine checks them: which
 * questions show, what each may be answered with, and what is sent.
 */
import { byteLength, reveal } from "../text";
import type { Answer, Answers, Prompt, Question } from "./types";

/** The answers so far, by question ID; also of questions no longer shown. */
export type Draft = ReadonlyMap<string, Answer>;

/** Largest answers accepted together, as JSON in bytes of UTF-8. */
const MAX_ANSWERS_BYTES = 32 * 1024;
/** Most characters of an answer given instead of the options. */
export const MAX_OTHER_LENGTH = 500;
/** Largest answer a bot remembers, as JSON in bytes of UTF-8. */
const MAX_REMEMBERED_BYTES = 2048;
/** How far from a step a number may be, for steps a double cannot hold. */
const STEP_TOLERANCE = 1e-6;

/** Whether nothing was answered yet; a cleared field is no answer. */
export function isBlank(answer: Answer | undefined): boolean {
  if (answer === undefined) return true;
  if (answer.state !== "answered") return false;
  if ("option" in answer) return answer.option === "";
  if ("options" in answer) return answer.options.length === 0;
  if ("other" in answer) return answer.other.trim() === "";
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
  if (value === undefined || type === "file") return undefined;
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

const plural = (count: number, noun: string) =>
  `${String(count)} ${noun}${count === 1 ? "" : "s"}`;

function missing(question: Question): string {
  const skip = canSkip(question) ? " or skip it" : "";
  if (question.options !== undefined && question.type !== "ranking") {
    return `Choose an answer${skip}.`;
  }
  switch (question.type) {
    case "ranking":
      return `Put the options in order${skip}.`;
    case "file":
      return `Choose a file${skip}.`;
    case "date_range":
      return `Choose both dates${skip}.`;
    default:
      return `Answer this question${skip}.`;
  }
}

/** The engine refuses characters that make text look different from what it is. */
function hiddenProblem(value: string): string | null {
  return reveal(value).some(({ hidden }) => hidden)
    ? "Remove the hidden characters, often left by pasting."
    : null;
}

function textProblem(value: string, question: Question): string | null {
  if (question.type === "color") {
    return /^#[0-9a-f]{6}$/u.test(value)
      ? null
      : "Enter # and six characters, each 0 to 9 or a to f.";
  }
  const { min_length: min, max_length: max } = question.validation ?? {};
  // Code points, as the engine counts them.
  const length = Array.from(value).length;
  if (min !== undefined && length < min) {
    return `Enter at least ${plural(min, "character")}.`;
  }
  if (max !== undefined && length > max) {
    return `Enter at most ${plural(max, "character")}; this has ${String(length)}.`;
  }
  return hiddenProblem(value);
}

function numberProblem(value: number, question: Question): string | null {
  const { min, max, step } = question.validation ?? {};
  if (!Number.isFinite(value)) return "Enter a number.";
  if (min !== undefined && value < min) {
    return `Enter ${String(min)} or more.`;
  }
  if (max !== undefined && value > max) {
    return `Enter ${String(max)} or less.`;
  }
  if (step !== undefined && step > 0) {
    const steps = (value - (min ?? 0)) / step;
    if (Math.abs(steps - Math.round(steps)) > STEP_TOLERANCE) {
      return min === undefined || min === 0
        ? `Enter a multiple of ${String(step)}.`
        : `Enter ${String(min)} plus a multiple of ${String(step)}.`;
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
      return "Write your answer or choose an option.";
    }
    return question.required === false ? null : missing(question);
  }
  if (answer.state !== "answered" || "option" in answer) return null;
  if ("other" in answer) return hiddenProblem(answer.other);
  if ("options" in answer) {
    const count = answer.options.length;
    if (question.type === "ranking") {
      return count === question.options?.length
        ? null
        : "Put every option in order.";
    }
    const { min_selected: min, max_selected: max } = question.validation ?? {};
    if (min !== undefined && count < min) {
      return `Choose at least ${String(min)}.`;
    }
    return max !== undefined && count > max
      ? `Choose at most ${String(max)}.`
      : null;
  }
  const { value } = answer;
  if (typeof value === "string") return textProblem(value, question);
  if (typeof value === "number") return numberProblem(value, question);
  if (typeof value === "boolean") return null;
  // QuestionInput takes only files the engine accepts; one it has not read,
  // or could not, has no content.
  if ("content" in value) {
    return value.content === ""
      ? "This file is not ready. Wait until it is read, choose another, or remove it."
      : null;
  }
  if (value.start === "" || value.end === "") return "Choose both dates.";
  // ISO dates sort as text.
  return value.start > value.end
    ? "Choose an end date on or after the start date."
    : null;
}

/** Whether the bot may keep this answer for later chats. */
export function canRemember(
  question: Question,
  answer: Answer | undefined,
): boolean {
  return (
    question.type !== "file" &&
    answer?.state === "answered" &&
    !isBlank(answer) &&
    byteLength(JSON.stringify(answer)) <= MAX_REMEMBERED_BYTES
  );
}

/**
 * What is sent: the visible questions only, those left empty as skipped.
 * They must have no problem.
 */
export function answersToSend(
  questions: readonly Question[],
  draft: Draft,
): Answers {
  return Object.fromEntries(
    questions.map(({ id }): [string, Answer] => {
      const answer = draft.get(id);
      return [
        id,
        answer === undefined || isBlank(answer) ? { state: "skipped" } : answer,
      ];
    }),
  );
}

/** Whether the answers together are more than the engine accepts. */
export function tooLarge(answers: Answers): boolean {
  return byteLength(JSON.stringify(answers)) > MAX_ANSWERS_BYTES;
}
