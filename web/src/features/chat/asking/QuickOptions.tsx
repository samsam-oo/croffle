import { Badge, Button, cn } from "../../../ui";
import { PlainText } from "../PlainText";
import type { Answer, Question } from "./types";

interface Choice {
  readonly key: string;
  readonly label: string;
  readonly description?: string | undefined;
  readonly answer: Answer;
  /** What the bot leans to, as a word beside the label. */
  readonly mark: string | null;
}

function choicesOf(question: Question): readonly Choice[] {
  const { recommended, default: preset } = question;
  const markOf = (value: string | boolean) =>
    value === recommended
      ? "Recommended"
      : value === preset
        ? "Suggested"
        : null;
  return question.type === "boolean"
    ? [true, false].map((value) => ({
        key: String(value),
        label: value ? "Yes" : "No",
        answer: { state: "answered", value },
        mark: markOf(value),
      }))
    : (question.options ?? []).map(({ id, label, description }) => ({
        key: id,
        label,
        description,
        answer: { state: "answered", option: id },
        mark: markOf(id),
      }));
}

/** The answers of a quick reply as buttons: one tap answers and sends. */
export function QuickOptions({
  question,
  onAnswer,
}: {
  readonly question: Question;
  readonly onAnswer: (answer: Answer) => void;
}) {
  const choices = choicesOf(question);
  // Descriptions need the width; bare labels sit side by side.
  const stacked = choices.some(({ description }) => description !== undefined);
  return (
    <div className={cn("flex gap-2", stacked ? "flex-col" : "flex-wrap")}>
      {choices.map(({ key, label, description, answer, mark }) => (
        <Button
          key={key}
          variant="outline"
          className={cn(
            "max-w-full py-2 whitespace-normal",
            stacked && "justify-between text-left",
          )}
          onClick={() => {
            onAnswer(answer);
          }}
        >
          <span className="flex min-w-0 flex-col wrap-anywhere">
            <span>
              <PlainText text={label} />
            </span>{" "}
            {description === undefined ? null : (
              <span className="text-xs font-normal text-muted-foreground">
                <PlainText text={description} />
              </span>
            )}
          </span>{" "}
          {mark === null ? null : <Badge variant="secondary">{mark}</Badge>}
        </Button>
      ))}
    </div>
  );
}
