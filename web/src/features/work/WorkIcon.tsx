import { MessageCircleQuestionMark, ShieldAlert } from "lucide-react";
import { useLocale, t, type PlainKey } from "../../i18n";
import { cn } from "../../ui";
import { duration } from "../jobs/duration";
import { JobIcon } from "../jobs/JobIcon";
import type { JobState } from "../jobs/jobs";
import { Elapsed } from "../jobs/JobTime";
import { isOver, type Work, type WorkState } from "./work";

const LIKE_JOBS: Readonly<
  Record<Exclude<WorkState, "approval" | "question">, JobState>
> = {
  starting: "running",
  running: "running",
  bot_question: "running",
  stopping: "stopping",
  done: "succeeded",
  failed: "failed",
  stopped: "stopped",
};

/** The state of a session as a picture, like that of a background command. */
export function WorkIcon({
  state,
  className,
}: {
  readonly state: WorkState;
  readonly className?: string | undefined;
}) {
  if (state === "approval" || state === "question") {
    const Icon = state === "approval" ? ShieldAlert : MessageCircleQuestionMark;
    return (
      <Icon
        aria-hidden="true"
        className={cn("size-4 shrink-0 text-waiting", className)}
      />
    );
  }
  return <JobIcon state={LIKE_JOBS[state]} className={cn(className)} />;
}

const WORDS: Readonly<Partial<Record<WorkState, PlainKey>>> = {
  approval: "work.state.approval",
  question: "work.state.question",
  stopping: "jobs.stopping",
  done: "work.state.done",
  failed: "jobs.failed",
  stopped: "jobs.stopped",
};

/** The state in a word or two; null where the time says it all. */
export function stateWord(state: WorkState): string | null {
  const word = WORDS[state];
  return word === undefined ? null : t(word);
}

/** The time it has run so far, or took. */
export function WorkTime({ work }: { readonly work: Work }) {
  useLocale();
  return isOver(work.state) ? (
    <span className="tabular-nums">{duration(work.elapsedMs)}</span>
  ) : (
    <Elapsed key={work.startedAtMs} startedAtMs={work.startedAtMs} />
  );
}

/** Lines that came and went, as in `+2 −1`; nothing where none did. */
export function Counts({
  added,
  removed,
}: {
  readonly added: number | null;
  readonly removed: number | null;
}) {
  useLocale();
  const shown = [
    { count: added ?? 0, sign: "+", color: "text-success", key: "added" },
    {
      count: removed ?? 0,
      sign: "−",
      color: "text-destructive",
      key: "removed",
    },
  ] as const;
  return (
    <span className="flex shrink-0 gap-2 font-mono text-xs tabular-nums">
      {shown.map(({ count, sign, color, key }) =>
        count === 0 ? null : (
          <span key={key} className={cn(color)}>
            <span aria-hidden="true">{t("work.signed", { sign, count })}</span>
            <span className="sr-only">{t(`work.lines.${key}`, { count })}</span>
          </span>
        ),
      )}
    </span>
  );
}
