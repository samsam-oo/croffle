import { ChevronRight, Pause, Pencil, Play, Trash2 } from "lucide-react";
import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";

import { t, type PlainKey } from "../../i18n";
import { Badge, Button, ConfirmDialog, DetailDialog } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { replyErrorMessage } from "../chat/text";
import { ConnectionActions } from "../settings/ConnectionRow";
import { Problem } from "../settings/Problem";
import {
  actOnSchedule,
  deleteSchedule,
  getRuns,
  RequestError,
  updateSchedule,
  type Run,
  type Schedule,
} from "./api";
import {
  botName,
  chatOf,
  homeName,
  RunsIn,
  type Places,
} from "./ScheduleParts";
import { fullTime, ruleWords } from "./words";

const OUTCOMES = {
  running: { label: "schedules.outcome.running", variant: "working" },
  waiting: { label: "schedules.outcome.waiting", variant: "warning" },
  done: { label: "schedules.outcome.done", variant: "success" },
  failed: { label: "schedules.outcome.failed", variant: "destructive" },
  stopped: { label: "schedules.outcome.stopped", variant: "secondary" },
} as const;

type Step = "pause" | "resume" | "run" | "place" | "delete";

const FAILURES: Readonly<Record<Step, PlainKey>> = {
  pause: "schedules.problem.pause",
  resume: "schedules.problem.resume",
  run: "schedules.problem.run",
  place: "schedules.problem.place",
  delete: "schedules.problem.delete",
};

function problemOf(step: Step, error: unknown): PlainKey {
  switch (error instanceof RequestError ? error.code : "") {
    case "conflict":
      return step === "resume"
        ? "schedules.problem.past"
        : "schedules.problem.changed";
    case "limited":
      return "schedules.problem.limited";
    case "forbidden":
      return "schedules.problem.chat";
    case "unauthorized":
      return "schedules.problem.access";
    default:
      return FAILURES[step];
  }
}

function Fact({
  label,
  children,
}: {
  readonly label: string;
  readonly children: ReactNode;
}) {
  return (
    <div className="flex items-baseline justify-between gap-4">
      <dt className="shrink-0 text-muted-foreground">{label}</dt>
      <dd className="min-w-0 text-right wrap-anywhere">{children}</dd>
    </div>
  );
}

function RunRow({
  run,
  now,
  onOpen,
}: {
  readonly run: Run;
  readonly now: number;
  /** Opens its chat; null when the app does not show that one. */
  readonly onOpen: (() => void) | null;
}) {
  const { label, variant } = OUTCOMES[run.outcome];
  const note =
    run.outcome === "failed"
      ? replyErrorMessage(run.fault)
      : run.manual
        ? t("schedules.runs.manual")
        : null;
  const content = (
    <>
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="text-base">{fullTime(run.at_ms, now)}</span>
        {note === null ? null : (
          <span className="text-sm wrap-anywhere text-muted-foreground">
            {note}
          </span>
        )}
      </span>
      <Badge variant={variant} dot>
        {t(label)}
      </Badge>
    </>
  );
  return onOpen === null ? (
    <li className="flex min-w-0 items-center gap-3 px-3 py-2">{content}</li>
  ) : (
    <li>
      <Button
        variant="ghost"
        onClick={onOpen}
        className="
          w-full min-w-0 justify-start gap-3 rounded-lg px-3 py-2 text-left
          font-normal whitespace-normal text-foreground
        "
      >
        {content}
        <ChevronRight
          aria-hidden="true"
          className="size-4 shrink-0 text-muted-foreground"
        />
      </Button>
    </li>
  );
}

/** The newest runs, read again when the last one is another or has changed. */
function RecentRuns({
  engineKey,
  online,
  schedule,
  now,
  onOpenChat,
}: {
  readonly engineKey: string;
  readonly online: boolean;
  readonly schedule: Schedule;
  readonly now: number;
  readonly onOpenChat: (sessionId: number, cursor: number) => void;
}) {
  const headingId = useId();
  const { id, channel, last_run } = schedule;
  const [runs, setRuns] = useState<readonly Run[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const lastId = last_run?.id;
  const outcome = last_run?.outcome;
  useEffect(() => {
    if (!online || lastId === undefined) return;
    let active = true;
    getRuns(engineKey, id).then(
      (found) => {
        if (!active) return;
        setRuns(found);
        setFailed(false);
      },
      () => {
        if (active) setFailed(true);
      },
    );
    return () => {
      active = false;
    };
  }, [engineKey, online, id, lastId, outcome, attempt]);
  // The last one is known already, so the list does not start out empty.
  const shown = runs ?? (last_run === null ? [] : [last_run]);
  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-1">
      <h3 id={headingId} className="text-sm font-medium">
        {t("schedules.runs")}
      </h3>
      {shown.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          {t("schedules.runs.empty")}
        </p>
      ) : (
        <ul className="-mx-3 flex flex-col">
          {shown.map((run) => (
            <RunRow
              key={run.id}
              run={run}
              now={now}
              onOpen={
                channel === null
                  ? () => {
                      onOpenChat(run.session_id, run.cursor);
                    }
                  : null
              }
            />
          ))}
        </ul>
      )}
      <Problem
        onRetry={() => {
          setAttempt((count) => count + 1);
        }}
      >
        {failed ? t("schedules.runs.failed") : null}
      </Problem>
    </section>
  );
}

/** One schedule with everything about it: a dialog, on a phone a sheet. */
export function ScheduleDetail({
  engineKey,
  online,
  schedule,
  places,
  now,
  returnFocus,
  onChanged,
  onReload,
  onEdit,
  onDeleted,
  onOpenChat,
  onClose,
}: {
  readonly engineKey: string;
  readonly online: boolean;
  readonly schedule: Schedule;
  readonly places: Places;
  readonly now: number;
  readonly returnFocus: RefObject<HTMLElement | null>;
  readonly onChanged: (schedule: Schedule) => void;
  /** Reads the schedules again, as one was not as shown. */
  readonly onReload: () => void;
  readonly onEdit: () => void;
  readonly onDeleted: () => void;
  /** Opens a chat, at one of its events if one is given. */
  readonly onOpenChat: (sessionId: number, cursor?: number) => void;
  readonly onClose: () => void;
}) {
  const menu = useRef<HTMLButtonElement>(null);
  const pauseButton = useRef<HTMLButtonElement>(null);
  const [asking, setAsking] = useState(false);
  /** A request runs: set at once, so a second press sends nothing. */
  const working = useRef(false);
  const [step, setStep] = useState<Step | null>(null);
  /** The choice of where it runs, shown while it is being saved. */
  const [placing, setPlacing] = useState<boolean | null>(null);
  const [problem, setProblem] = useState<PlainKey | null>(null);
  const { id, bot_id, kind, new_chat, paused, session_id, text } = schedule;
  const name = botName(places, bot_id);
  const home = homeName(schedule, places);
  const outcome = schedule.last_run?.outcome;
  const running = schedule.requested
    ? t("schedules.run.starting")
    : outcome === "running" || outcome === "waiting"
      ? t("schedules.run.running")
      : null;

  // Pause and Resume take each other's place, and the focus with it.
  const moved = useRef(false);
  useLayoutEffect(() => {
    if (!moved.current) return;
    moved.current = false;
    pauseButton.current?.focus({ preventScroll: true });
  }, [paused]);

  const act = <T,>(
    next: Step,
    task: () => Promise<T>,
    done: (value: T) => void,
  ) => {
    if (working.current) return;
    working.current = true;
    setStep(next);
    setProblem(null);
    task()
      .then(done, (error: unknown) => {
        setProblem(problemOf(next, error));
        onReload();
      })
      .finally(() => {
        working.current = false;
        setStep(null);
        setPlacing(null);
      });
  };
  const place =
    schedule.channel !== null || chatOf(places, session_id) === undefined ? (
      home
    ) : (
      <Button
        variant="outline"
        size="sm"
        aria-label={t("schedules.place.open", { chat: home })}
        className="max-w-full min-w-0 shrink"
        onClick={() => {
          onOpenChat(session_id);
        }}
      >
        <span className="truncate">{home}</span>
        <ChevronRight aria-hidden="true" className="size-4 shrink-0" />
      </Button>
    );
  const pause = (
    <Button
      ref={pauseButton}
      size="sm"
      variant={paused ? "default" : "secondary"}
      disabled={!online}
      onClick={() => {
        const next = paused ? "resume" : "pause";
        act(
          next,
          () => actOnSchedule(engineKey, id, next),
          (changed) => {
            moved.current = changed.paused !== paused;
            onChanged(changed);
          },
        );
      }}
    >
      {paused ? (
        <Play aria-hidden="true" className="size-4" />
      ) : (
        <Pause aria-hidden="true" className="size-4" />
      )}
      {paused ? t("schedules.resume") : t("schedules.pause")}
    </Button>
  );
  return (
    <DetailDialog
      title={
        kind === "prompt" ? t("schedules.prompt") : t("schedules.reminder")
      }
      description={t("schedules.schedule")}
      onClose={onClose}
      onEscape={undefined}
      returnFocus={returnFocus}
      action={
        <ConnectionActions
          ref={menu}
          actions={[
            {
              label: t("schedules.delete"),
              name: t("schedules.delete.confirm"),
              icon: Trash2,
              disabled: !online,
              onSelect: () => {
                setProblem(null);
                setAsking(true);
              },
            },
          ]}
        />
      }
    >
      <ConfirmDialog
        open={asking}
        onOpenChange={setAsking}
        title={t("schedules.delete.question")}
        problem={problem === null ? null : t(problem)}
        cancel={t("schedules.delete.keep")}
        confirm={t("schedules.delete.confirm")}
        destructive
        busy={step === "delete"}
        disabled={!online}
        onConfirm={() => {
          act("delete", () => deleteSchedule(engineKey, id), onDeleted);
        }}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          menu.current?.focus({ preventScroll: true });
        }}
      />
      <div className="flex min-w-0 items-start gap-3">
        <BotAvatar name={name} botId={bot_id} />
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="text-sm text-muted-foreground">{name}</span>
          <p
            className="text-base wrap-anywhere whitespace-pre-wrap select-text"
          >
            {text}
          </p>
        </div>
      </div>
      <dl className="flex flex-col gap-2 rounded-lg bg-surface p-3 text-base">
        <Fact label={t("schedules.when")}>{ruleWords(schedule)}</Fact>
        <Fact label={t("schedules.zone")}>{schedule.zone}</Fact>
        <Fact label={t("schedules.next")}>
          {paused ? (
            <Badge variant="secondary">{t("schedules.paused")}</Badge>
          ) : (
            fullTime(schedule.due_at_ms, now)
          )}
        </Fact>
        {kind === "reminder" || schedule.channel !== null ? (
          <Fact label={t("schedules.place")}>{place}</Fact>
        ) : null}
      </dl>
      <div className="flex flex-wrap gap-2">
        {paused ? pause : null}
        <Button
          size="sm"
          variant={paused ? "secondary" : "default"}
          disabled={!online}
          // It keeps the focus while it waits for the run.
          aria-disabled={running === null ? undefined : true}
          className="aria-disabled:cursor-not-allowed aria-disabled:opacity-50"
          onClick={() => {
            if (running !== null) return;
            act("run", () => actOnSchedule(engineKey, id, "run"), onChanged);
          }}
        >
          {running ?? t("schedules.run")}
        </Button>
        {paused ? null : pause}
        <Button
          size="sm"
          variant="secondary"
          disabled={!online}
          onClick={onEdit}
        >
          <Pencil aria-hidden="true" className="size-4" />
          {t("schedules.edit")}
        </Button>
      </div>
      <Problem>{problem === null || asking ? null : t(problem)}</Problem>
      {online ? null : (
        <p role="status" className="text-sm text-muted-foreground">
          {t("schedules.offline")}
        </p>
      )}
      {kind === "prompt" && schedule.channel === null ? (
        <RunsIn
          value={placing ?? new_chat}
          disabled={!online}
          onChange={(next) => {
            if (working.current) return;
            setPlacing(next);
            act(
              "place",
              () => updateSchedule(engineKey, schedule, { new_chat: next }),
              onChanged,
            );
          }}
        >
          {place}
        </RunsIn>
      ) : null}
      <RecentRuns
        engineKey={engineKey}
        online={online}
        schedule={schedule}
        now={now}
        onOpenChat={onOpenChat}
      />
    </DetailDialog>
  );
}
