import { t, useT, type PlainKey } from "../../../i18n";
import { Badge, Button, cn } from "../../../ui";
import { PlainText } from "../PlainText";
import type { Answer, Question } from "./types";

interface Choice {
  readonly key: string;
  readonly label: string;
  readonly description?: string | undefined;
  readonly answer: Answer;
  /** What the bot leans to, as a word beside the label. */
  readonly mark: PlainKey | null;
}

function choicesOf(question: Question): readonly Choice[] {
  const { recommended, default: preset } = question;
  const markOf = (value: string | boolean) =>
    value === recommended
      ? "chatAsking.choice.recommended"
      : value === preset
        ? "chatAsking.choice.suggested"
        : null;
  return question.type === "boolean"
    ? [true, false].map((value) => ({
        key: String(value),
        label: t(value ? "chatAsking.choice.yes" : "chatAsking.choice.no"),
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
  compact = false,
  onAnswer,
}: {
  readonly question: Question;
  /** For a row of a list. */
  readonly compact?: boolean;
  readonly onAnswer: (answer: Answer) => void;
}) {
  const t = useT();
  const choices = choicesOf(question);
  // Descriptions need the width; bare labels sit side by side.
  const stacked = choices.some(({ description }) => description !== undefined);
  return (
    <div className={cn("flex gap-2", stacked ? "flex-col" : "flex-wrap")}>
      {choices.map(({ key, label, description, answer, mark }) => (
        <Button
          key={key}
          variant="outline"
          size={compact ? "sm" : "md"}
          className={cn(
            "max-w-full whitespace-normal",
            compact
              ? `
                rounded-lg py-1
                max-lg:text-base
              `
              : "py-2",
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
          {mark === null ? null : <Badge variant="secondary">{t(mark)}</Badge>}
        </Button>
      ))}
    </div>
  );
}
