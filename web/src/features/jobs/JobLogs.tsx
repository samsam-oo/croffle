import {
  useCallback,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { useT } from "../../i18n";
import { Button, DetailDialog, DialogExit } from "../../ui";
import { nearEnd } from "../chat/followEnd";
import { PlainText } from "../chat/PlainText";
import type { JobLog } from "./api";
import { StopButton, StopProblem } from "./JobButtons";
import { JobIcon } from "./JobIcon";
import { hasEnded, type Job } from "./jobs";
import { JobTime, STATES } from "./JobTime";
import { useJobLog } from "./useJobLog";
import { OpenLogContext, useStopJob } from "./useJobs";

/** What a command wrote, at its end until the reader scrolls up. */
function Output({ text }: { readonly text: string }) {
  const t = useT();
  const box = useRef<HTMLPreElement>(null);
  const following = useRef(true);
  useLayoutEffect(() => {
    if (following.current && box.current !== null) {
      box.current.scrollTop = box.current.scrollHeight;
    }
  }, [text]);
  return (
    <pre
      ref={box}
      // Focusable, so that the arrow keys scroll it too.
      tabIndex={0}
      role="region"
      aria-label={t("jobs.log.output")}
      onScroll={(event) => {
        following.current = nearEnd(event.currentTarget);
      }}
      className="
        absolute inset-x-0 top-0 max-h-full overflow-y-auto overscroll-contain
        rounded-lg bg-surface-sunken px-3 py-2 font-mono text-xs leading-normal
        wrap-anywhere whitespace-pre-wrap text-foreground
        focus-visible:outline-2 focus-visible:outline-offset-2
        focus-visible:outline-ring
      "
    >
      <PlainText text={text} />
    </pre>
  );
}

/** Why there is no output to show. */
function missing({ job, output, withheld, online }: JobLog) {
  const ended = hasEnded(job.state);
  if (withheld) return "jobs.log.withheld";
  if (output !== null) return ended ? "jobs.log.none" : "jobs.log.waiting";
  return ended || online ? "jobs.log.gone" : "jobs.log.offline";
}

/** The command and its output, or why that is not there. */
export function LogBody({
  log,
  problem,
  onRetry,
}: {
  readonly log: JobLog | null;
  readonly problem: "failed" | "gone" | null;
  readonly onRetry: () => void;
}) {
  const t = useT();
  return (
    <div className="flex min-w-0 flex-1 flex-col gap-3">
      {log === null ? null : (
        <>
          <pre
            tabIndex={0}
            role="region"
            aria-label={t("jobs.log.command")}
            className="
              max-h-24 overflow-y-auto font-mono text-xs leading-normal
              wrap-anywhere whitespace-pre-wrap text-muted-foreground
              focus-visible:outline-2 focus-visible:outline-offset-2
              focus-visible:outline-ring
            "
          >
            <PlainText text={log.command} strict />
          </pre>
          {log.output === null || log.output === "" ? (
            <p className="text-sm text-muted-foreground">{t(missing(log))}</p>
          ) : (
            <div className="flex min-w-0 flex-1 flex-col gap-1">
              {log.cut ? (
                <p className="text-xs text-muted-foreground">
                  {t("jobs.log.cut")}
                </p>
              ) : null}
              {/* What is left of the drawer, so that only the output scrolls. */}
              <div className="relative min-h-24 flex-1">
                <Output text={log.output} />
              </div>
            </div>
          )}
        </>
      )}
      {problem === "failed" ? (
        <p role="alert" className="flex items-center gap-2 text-sm">
          <span className="min-w-0 text-destructive">
            {t(log === null ? "jobs.log.loadFailed" : "jobs.log.updateFailed")}
          </span>
          <Button variant="outline" size="sm" onClick={onRetry}>
            {t("common.tryAgain")}
          </Button>
        </p>
      ) : log === null ? (
        <p role="status" className="text-sm text-muted-foreground">
          {t(problem === "gone" ? "jobs.log.gone" : "common.loading")}
        </p>
      ) : null}
    </div>
  );
}

function LogDialog({
  id,
  opener,
  onClose,
}: {
  readonly id: number;
  readonly opener: { readonly current: HTMLElement | null };
  readonly onClose: () => void;
}) {
  const t = useT();
  const { job, log, problem, retry } = useJobLog(id);
  const stopping = useStopJob({ id, state: job?.state ?? "lost" });
  const name = job?.name ?? t("jobs.unnamed", { id: String(id) });
  return (
    <DetailDialog
      size="drawer"
      title={<PlainText text={name} />}
      description={t("jobs.log.description")}
      onClose={onClose}
      returnFocus={opener}
      footer={
        job === undefined || hasEnded(job.state) ? null : (
          <StopButton name={name} stopping={stopping} size="md" />
        )
      }
    >
      {job === undefined ? null : <LogState job={job} />}
      <LogBody log={log} problem={problem} onRetry={retry} />
      <StopProblem failed={stopping.failed} />
    </DetailDialog>
  );
}

function LogState({ job }: { readonly job: Job }) {
  const t = useT();
  return (
    <span className="flex items-center gap-2 text-sm text-muted-foreground">
      <JobIcon state={job.state} />
      <span>
        {hasEnded(job.state) ? null : `${t(STATES[job.state])} · `}
        <JobTime job={job} />
      </span>
    </span>
  );
}

/**
 * A chat, over which the log of a background command opens from anything in
 * it. The log stays as the strip it was opened from goes, and closes as the
 * chat does.
 */
export function JobLogs({
  visible,
  children,
}: {
  /** The chat is in sight. */
  readonly visible: boolean;
  readonly children: ReactNode;
}) {
  const [shown, setShown] = useState<number | null>(null);
  const opener = useRef<HTMLElement | null>(null);
  const openLog = useCallback((id: number, from: HTMLElement) => {
    opener.current = from;
    setShown(id);
  }, []);
  if (shown !== null && !visible) {
    setShown(null);
  }
  return (
    <OpenLogContext value={openLog}>
      {children}
      <DialogExit>
        {shown === null ? null : (
          <LogDialog
            key={shown}
            id={shown}
            opener={opener}
            onClose={() => {
              setShown(null);
            }}
          />
        )}
      </DialogExit>
    </OpenLogContext>
  );
}
