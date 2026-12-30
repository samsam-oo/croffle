import { useId, useState, type ComponentProps } from "react";

import { t, useLocale, useT } from "../../../i18n";
import { Button, Input, Slider, Textarea, cn } from "../../../ui";
import { maxTextLength } from "./answers";
import type { Presentation, Question, QuestionType } from "./types";
import { textAnswer, textOf, valueOf, type WidgetProps } from "./widget";

/** Later years have more than four digits, which no date here takes. */
const LAST_DATE = "9999-12-31";
const LAST_DATETIME = "9999-12-31T23:59";
/** Share of the longest text from which its length shows. */
const NEARLY_FULL = 0.8;
const HEX = /^#[0-9a-f]{6}$/u;

function Hint({
  id,
  children,
}: {
  readonly id: string;
  readonly children: string | null;
}) {
  return children === null ? null : (
    <p id={id} className="text-xs text-muted-foreground">
      {children}
    </p>
  );
}

/** How long the text is, once that starts to matter. */
function lengthHint(text: string, question: Question): string | null {
  const max = maxTextLength(question);
  // Code points, as the engine counts them.
  const length = Array.from(text).length;
  if (length < max * NEARLY_FULL) return null;
  return t("chatAsking.field.length", {
    length: String(length),
    max: String(max),
  });
}

/** Native line breaks and IME behavior: typing never sends an answer. */
export function AnswerField({
  long = false,
  ...props
}: ComponentProps<typeof Textarea> & { readonly long?: boolean }) {
  const t = useT();
  return (
    <Textarea
      {...props}
      className={cn("asking-text", long && "asking-text-long")}
      aria-description={t("chatAsking.field.newline")}
      enterKeyHint="enter"
    />
  );
}

/** Text in the user's own words, or a single-line place. */
export function TextInput({
  question,
  answer,
  onChange,
  presentation,
}: WidgetProps & { readonly presentation: Presentation }) {
  const t = useT();
  const hintId = useId();
  const text = textOf(answer);
  const hint = lengthHint(text, question);
  const place = question.type === "location";
  const shared = {
    "aria-label": question.title,
    "aria-describedby": hint === null ? undefined : hintId,
    "aria-required": question.required !== false,
    placeholder:
      question.placeholder ?? (place ? t("chatAsking.field.place") : undefined),
    value: text,
  };
  return (
    <div className="flex min-w-0 flex-col gap-1">
      {!place ? (
        <AnswerField
          {...shared}
          long
          rows={
            question.type === "textarea"
              ? presentation === "review"
                ? 6
                : 3
              : 1
          }
          onChange={(event) => {
            onChange(textAnswer(event.target.value));
          }}
        />
      ) : (
        <Input
          {...shared}
          autoComplete="street-address"
          onChange={(event) => {
            onChange(textAnswer(event.target.value));
          }}
        />
      )}
      <Hint id={hintId}>{hint}</Hint>
    </div>
  );
}

function parseNumber(text: string): number | undefined {
  const value = text.trim() === "" ? NaN : Number(text);
  return Number.isFinite(value) ? value : undefined;
}

function withUnit(number: number, { unit }: Question): string {
  return unit === undefined ? String(number) : `${String(number)} ${unit}`;
}

function rangeHint(question: Question): string | null {
  const { min, max } = question.validation ?? {};
  if (min !== undefined && max !== undefined) {
    return t("chatAsking.field.range", {
      min: String(min),
      max: withUnit(max, question),
    });
  }
  if (min !== undefined) {
    return t("chatAsking.field.orMore", { min: withUnit(min, question) });
  }
  return max === undefined
    ? null
    : t("chatAsking.field.orLess", { max: withUnit(max, question) });
}

export function NumberInput({ question, answer, onChange }: WidgetProps) {
  // `rangeHint` is in the language of the app.
  useLocale();
  const hintId = useId();
  const unitId = useId();
  const value = valueOf(answer);
  const number = typeof value === "number" ? value : undefined;
  // As typed ("1.50"), while it still stands for the answer.
  const [draft, setDraft] = useState("");
  const text =
    parseNumber(draft) === number
      ? draft
      : number === undefined
        ? ""
        : String(number);
  const { min, max, step } = question.validation ?? {};
  const hint = rangeHint(question);
  const described = [
    question.unit === undefined ? "" : unitId,
    hint === null ? "" : hintId,
  ]
    .filter(Boolean)
    .join(" ");
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <div
        className="
          flex min-w-0 items-center gap-2
          sm:w-1/2
        "
      >
        <Input
          type="number"
          aria-label={question.title}
          aria-describedby={described === "" ? undefined : described}
          aria-required={question.required !== false}
          placeholder={question.placeholder}
          min={min}
          max={max}
          step={step ?? "any"}
          value={text}
          onChange={(event) => {
            const typed = event.target.value;
            const next = parseNumber(typed);
            setDraft(typed);
            onChange(
              next === undefined
                ? undefined
                : { state: "answered", value: next },
            );
          }}
        />
        {question.unit === undefined ? null : (
          <span id={unitId} className="shrink-0 text-sm text-muted-foreground">
            {question.unit}
          </span>
        )}
      </div>
      <Hint id={hintId}>{hint}</Hint>
    </div>
  );
}

/** A step near the middle, for a slider nobody moved yet. */
function middle(min: number, max: number, step: number): number {
  const steps = Math.floor((max - min) / 2 / step);
  // Without the noise of adding decimals, such as 0.30000000000000004.
  return Number((min + steps * step).toPrecision(12));
}

/**
 * A slider always stands somewhere, so until it is moved or its place
 * confirmed it counts as no answer.
 */
export function SliderInput({ question, answer, onChange }: WidgetProps) {
  const t = useT();
  const id = useId();
  const { min = 0, max = 100, step = 1 } = question.validation ?? {};
  const value = valueOf(answer);
  const set = typeof value === "number";
  const shown = set ? value : middle(min, max, step);
  const label = (number: number) => withUnit(number, question);
  const change = (next: number) => {
    onChange({ state: "answered", value: next });
  };
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <div className="flex min-h-8 flex-wrap items-center gap-2">
        <output
          htmlFor={id}
          className="text-base font-medium text-foreground tabular-nums"
        >
          {set ? label(shown) : t("chatAsking.field.notSet")}
        </output>
        {set ? null : (
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              change(shown);
              // The button goes away with this answer.
              document.getElementById(id)?.focus();
            }}
          >
            {t("chatAsking.field.use", { value: label(shown) })}
          </Button>
        )}
      </div>
      <Slider
        id={id}
        aria-label={question.title}
        aria-valuetext={
          set
            ? label(shown)
            : t("chatAsking.field.notSetAt", { value: label(shown) })
        }
        min={min}
        max={max}
        step={step}
        value={shown}
        onChange={(event) => {
          change(event.target.valueAsNumber);
        }}
      />
      <div
        aria-hidden="true"
        className="flex justify-between gap-2 text-xs text-muted-foreground"
      >
        <span>{label(min)}</span>
        <span>{label(max)}</span>
      </div>
    </div>
  );
}

const MOMENTS: Partial<
  Record<QuestionType, { readonly type: string; readonly max?: string }>
> = {
  date: { type: "date", max: LAST_DATE },
  time: { type: "time" },
  datetime: { type: "datetime-local", max: LAST_DATETIME },
};

/** A date, a time, or both, without a time zone. */
export function MomentInput({ question, answer, onChange }: WidgetProps) {
  return (
    <Input
      {...MOMENTS[question.type]}
      aria-label={question.title}
      aria-required={question.required !== false}
      value={textOf(answer)}
      onChange={(event) => {
        onChange(textAnswer(event.target.value));
      }}
      className="sm:w-1/2"
    />
  );
}

export function DateRangeInput({ question, answer, onChange }: WidgetProps) {
  const t = useT();
  const id = useId();
  const value = valueOf(answer);
  const range =
    typeof value === "object" && "start" in value
      ? value
      : { start: "", end: "" };
  const change = (start: string, end: string) => {
    onChange(
      start === "" && end === ""
        ? undefined
        : { state: "answered", value: { start, end } },
    );
  };
  const required = question.required !== false;
  return (
    <div
      className="
        grid min-w-0 gap-2
        sm:grid-cols-2
      "
    >
      <div className="flex min-w-0 flex-col gap-1">
        <label htmlFor={`${id}-start`} className="text-sm text-foreground">
          {t("chatAsking.field.start")}
        </label>
        <Input
          id={`${id}-start`}
          type="date"
          max={LAST_DATE}
          aria-required={required}
          value={range.start}
          onChange={(event) => {
            change(event.target.value, range.end);
          }}
        />
      </div>
      <div className="flex min-w-0 flex-col gap-1">
        <label htmlFor={`${id}-end`} className="text-sm text-foreground">
          {t("chatAsking.field.end")}
        </label>
        <Input
          id={`${id}-end`}
          type="date"
          min={range.start === "" ? undefined : range.start}
          max={LAST_DATE}
          aria-required={required}
          value={range.end}
          onChange={(event) => {
            change(range.start, event.target.value);
          }}
        />
      </div>
    </div>
  );
}

/** A typed color as the engine takes it: lowercase, with its `#`. */
function normalColor(text: string): string {
  const color = text.trim().toLowerCase();
  return /^[0-9a-f]{6}$/u.test(color) ? `#${color}` : color;
}

/** A color by its hex code, typed or taken from the system's picker. */
export function ColorInput({ question, answer, onChange }: WidgetProps) {
  const t = useT();
  const color = textOf(answer);
  const [draft, setDraft] = useState("");
  const change = (text: string) => {
    setDraft(text);
    onChange(textAnswer(normalColor(text)));
  };
  return (
    <div
      className="
        flex min-w-0 items-center gap-2
        sm:w-1/2
      "
    >
      <Input
        type="color"
        aria-label={t("chatAsking.field.color", { question: question.title })}
        // The picker needs a full code, so without one it starts at black.
        value={HEX.test(color) ? color : "#".padEnd(7, "0")}
        onChange={(event) => {
          change(event.target.value);
        }}
        className="w-12 shrink-0 cursor-pointer p-1"
      />
      <Input
        aria-label={question.title}
        aria-required={question.required !== false}
        placeholder={question.placeholder ?? "#rrggbb"}
        autoCapitalize="none"
        autoComplete="off"
        autoCorrect="off"
        spellCheck={false}
        value={normalColor(draft) === color ? draft : color}
        onChange={(event) => {
          change(event.target.value);
        }}
        className="font-mono"
      />
    </div>
  );
}
