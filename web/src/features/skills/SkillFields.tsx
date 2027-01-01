import { useRef, useState, type ReactNode, type RefObject } from "react";

import { t } from "../../i18n";
import { Input, Textarea } from "../../ui";
import { exceedsBytes, MAX_ENABLED_SKILL_BYTES } from "../profile/api";
import {
  MAX_SUMMARY_BYTES,
  MAX_TITLE_CHARS,
  type Edit,
  type SkillText,
} from "./api";

function Field({
  id,
  label,
  hint,
  problem,
  children,
}: {
  readonly id: string;
  readonly label: string;
  readonly hint?: string;
  readonly problem: string | null;
  readonly children: ReactNode;
}) {
  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={id} className="text-sm font-medium">
        {label}
      </label>
      {children}
      {problem !== null ? (
        <p id={`${id}-note`} role="alert" className="text-xs text-destructive">
          {problem}
        </p>
      ) : hint === undefined ? null : (
        <p id={`${id}-note`} className="text-xs text-muted-foreground">
          {hint}
        </p>
      )}
    </div>
  );
}

type Words = Pick<SkillText, "title" | "summary" | "content">;

const NO_WORDS: Words = { title: "", summary: "", content: "" };

/** The texts of a skill as typed over those of `base`, or of a new one. */
export interface SkillWords {
  readonly shown: Words;
  /** As it would be saved. */
  readonly wanted: Words;
  /** What differs from the skill once saved. */
  readonly edit: Edit;
  readonly dirty: boolean;
  /** Why each cannot be saved, from the first try on. */
  readonly problems: Readonly<Record<keyof Words, string | null>>;
  readonly change: (next: Edit) => void;
  /** Takes back what was typed. */
  readonly reset: () => void;
  /** Whether it may be saved; otherwise the first field that is wrong gets the focus. */
  readonly check: () => boolean;
  readonly title: RefObject<HTMLInputElement | null>;
  readonly summary: RefObject<HTMLTextAreaElement | null>;
  readonly content: RefObject<HTMLTextAreaElement | null>;
}

/**
 * A text that is over the limits may stay, unless `strict`: a skill that is
 * off and not shared keeps one, as long as it is not touched.
 */
export function useSkillWords(
  base: SkillText | null,
  strict: boolean,
): SkillWords {
  const title = useRef<HTMLInputElement>(null);
  const summary = useRef<HTMLTextAreaElement>(null);
  const content = useRef<HTMLTextAreaElement>(null);
  // Without what was not touched, which then shows the skill's own.
  const [typed, setTyped] = useState<Edit>({});
  const [tried, setTried] = useState(false);
  const own = base ?? NO_WORDS;
  const shown: Words = {
    title: typed.title ?? own.title,
    summary: typed.summary ?? own.summary,
    content: typed.content ?? own.content,
  };
  const wanted: Words = {
    title: shown.title.trim(),
    summary: shown.summary.trim(),
    content: shown.content,
  };
  const edit: Edit = {
    ...(typed.title === undefined || wanted.title === own.title
      ? {}
      : { title: wanted.title }),
    ...(typed.summary === undefined || wanted.summary === own.summary
      ? {}
      : { summary: wanted.summary }),
    ...(typed.content === undefined || wanted.content === own.content
      ? {}
      : { content: wanted.content }),
  };
  const checks = (field: keyof Words) => strict || edit[field] !== undefined;
  const found = {
    title: !checks("title")
      ? null
      : wanted.title === ""
        ? t("skills.title.missing")
        : Array.from(wanted.title).length > MAX_TITLE_CHARS
          ? t("skills.title.long", { max: MAX_TITLE_CHARS })
          : null,
    summary: !checks("summary")
      ? null
      : wanted.summary === ""
        ? t("skills.summary.missing")
        : exceedsBytes(wanted.summary, MAX_SUMMARY_BYTES)
          ? t("skills.shorten", { size: MAX_SUMMARY_BYTES })
          : null,
    content: !checks("content")
      ? null
      : wanted.content.trim() === ""
        ? t("skills.content.missing")
        : exceedsBytes(wanted.content, MAX_ENABLED_SKILL_BYTES)
          ? t("skills.shorten", { size: MAX_ENABLED_SKILL_BYTES })
          : null,
  };
  return {
    shown,
    wanted,
    edit,
    dirty:
      shown.title !== own.title ||
      shown.summary !== own.summary ||
      shown.content !== own.content,
    problems: tried ? found : { title: null, summary: null, content: null },
    change: (next) => {
      setTyped((before) => ({ ...before, ...next }));
    },
    reset: () => {
      setTyped({});
      setTried(false);
    },
    check: () => {
      setTried(true);
      const wrong =
        found.title !== null
          ? title
          : found.summary !== null
            ? summary
            : found.content !== null
              ? content
              : null;
      wrong?.current?.focus();
      return wrong === null;
    },
    title,
    summary,
    content,
  };
}

/** The fields of these texts, in the order of reading. */
export function SkillFields({
  id,
  words,
}: {
  /** Starts the DOM IDs of the fields. */
  readonly id: string;
  readonly words: SkillWords;
}) {
  const { shown, problems, change, title, summary, content } = words;
  return (
    <>
      <Field
        id={`${id}-title`}
        label={t("skills.title")}
        problem={problems.title}
      >
        <Input
          ref={title}
          id={`${id}-title`}
          autoComplete="off"
          value={shown.title}
          aria-invalid={problems.title !== null}
          aria-describedby={
            problems.title === null ? undefined : `${id}-title-note`
          }
          onChange={(event) => {
            change({ title: event.currentTarget.value });
          }}
        />
      </Field>
      <Field
        id={`${id}-summary`}
        label={t("skills.summary")}
        hint={t("skills.summary.hint")}
        problem={problems.summary}
      >
        <Textarea
          ref={summary}
          id={`${id}-summary`}
          value={shown.summary}
          aria-invalid={problems.summary !== null}
          aria-describedby={`${id}-summary-note`}
          onChange={(event) => {
            change({ summary: event.currentTarget.value });
          }}
        />
      </Field>
      <Field
        id={`${id}-content`}
        label={t("skills.content")}
        problem={problems.content}
      >
        {/* The page scrolls, not the field. */}
        <Textarea
          ref={content}
          id={`${id}-content`}
          rows={6}
          className="max-h-max min-h-24"
          value={shown.content}
          aria-invalid={problems.content !== null}
          aria-describedby={
            problems.content === null ? undefined : `${id}-content-note`
          }
          onChange={(event) => {
            change({ content: event.currentTarget.value });
          }}
        />
      </Field>
    </>
  );
}
