import type { Answer, DateRange, FileValue, Question } from "./types";

/** What every input for a question gets. */
export interface WidgetProps {
  readonly question: Question;
  /** Undefined until the user answers. */
  readonly answer: Answer | undefined;
  /** Hands on what was entered, also out of bounds; undefined for nothing. */
  readonly onChange: (answer: Answer | undefined) => void;
}

/** The plain value of an answer that is no pick from options. */
export function valueOf(
  answer: Answer | undefined,
): string | number | boolean | DateRange | FileValue | undefined {
  return answer?.state === "answered" && "value" in answer
    ? answer.value
    : undefined;
}

/** The value of a typed or picked text, empty for none. */
export function textOf(answer: Answer | undefined): string {
  const value = valueOf(answer);
  return typeof value === "string" ? value : "";
}

/** The IDs of the options an answer picks, in its order. */
export function picksOf(answer: Answer | undefined): readonly string[] {
  if (answer?.state !== "answered") return [];
  if ("option" in answer) return [answer.option];
  return "options" in answer ? answer.options : [];
}

export function textAnswer(value: string): Answer | undefined {
  return value === "" ? undefined : { state: "answered", value };
}
