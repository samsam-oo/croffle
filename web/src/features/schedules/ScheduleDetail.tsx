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

import { Badge, Button } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { replyErrorMessage } from "../chat/text";
import { ConnectionDialog } from "../settings/ConnectionDialog";
import { ConnectionActions } from "../settings/ConnectionRow";
import { Confirm } from "../settings/McpPage";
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
  OFFLINE,
  RunsIn,
  type Places,
} from "./ScheduleParts";
import { fullTime, ruleWords } from "./words";

const OUTCOMES = {
  running: { label: "Running", variant: "working" },
  waiting: { label: "Waiting for approval", variant: "warning" },
  done: { label: "Done", variant: "success" },
  failed: { label: "Failed", variant: "destructive" },
  stopped: { label: "Stopped", variant: "secondary" },
} as const;

type Step = "pause" | "resume" | "run" | "place" | "delete";

const FAILURES: Readonly<Record<Step, string>> = {
  pause: "Could not pause the schedule. Try again.",
  resume: "Could not resume the schedule. Try again.",
  run: "Could not start a run. Try again.",
  place: "Could not change where it runs. Try again.",
  delete: "Could not delete the schedule. Try again.",
};

function problemText(step: Step, error: unknown): string {
  switch (error instanceof RequestError ? error.code : "") {
    case "conflict":
      return step === "resume"
        ? "Its time has passed. Edit it to choose another, or run it now."
        : "The schedule was changed elsewhere. Try again.";
    case "limited":
      return "Too many requests. Wait a moment and try again.";
    case "forbidden":
      return "Its chat does not allow that.";
    case "unauthorized":
      return "This device can no longer change schedules.";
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
        ? "Started with Run now"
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
        {label}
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
        Recent runs
      </h3>
      {shown.length === 0 ? (
        <p className="text-sm text-muted-foreground">No runs yet.</p>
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
        {failed ? "Could not load the recent runs." : null}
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
  const [problem, setProblem] = useState<string | null>(null);
  const { id, bot_id, kind, new_chat, paused, session_id, text } = schedule;
  const name = botName(places, bot_id);
  const home = homeName(schedule, places);
  const outcome = schedule.last_run?.outcome;
  const running = schedule.requested
    ? "Starting…"
    : outcome === "running" || outcome === "waiting"
      ? "Running…"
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
        setProblem(problemText(next, error));
        onReload();
      })
      .finally(() => {
        working.current = false;
        setStep(null);
        setPlacing(null);
      });
  };
  const keep = () => {
    setAsking(false);
    menu.current?.focus();
  };
  const place =
    schedule.channel !== null || chatOf(places, session_id) === undefined ? (
      home
    ) : (
      <Button
        variant="outline"
        size="sm"
        aria-label={`Open chat ${home}`}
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
      {paused ? "Resume" : "Pause"}
    </Button>
  );
  return (
    <ConnectionDialog
      title={kind === "prompt" ? "Scheduled prompt" : "Reminder"}
      description="Schedule"
      onClose={onClose}
      onEscape={asking ? keep : undefined}
      returnFocus={returnFocus}
      action={
        <ConnectionActions
          ref={menu}
          actions={[
            {
              label: "Delete",
              name: "Delete schedule",
              icon: Trash2,
              disabled: !online,
              onSelect: () => {
                setAsking(true);
              },
            },
          ]}
        />
      }
    >
      {asking ? (
        <Confirm
          question="Delete this schedule?"
          confirm="Delete schedule"
          keep="Keep"
          destructive
          busy={!online || step === "delete"}
          onConfirm={() => {
            act("delete", () => deleteSchedule(engineKey, id), onDeleted);
          }}
          onKeep={keep}
        />
      ) : null}
      <div className="flex min-w-0 items-start gap-3">
        <BotAvatar name={name} botId={bot_id} />
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="text-sm text-muted-foreground">{name}</span>
          <p className="text-base wrap-anywhere whitespace-pre-wrap">{text}</p>
        </div>
      </div>
      <dl className="flex flex-col gap-2 rounded-lg bg-surface p-3 text-base">
        <Fact label="When">{ruleWords(schedule)}</Fact>
        <Fact label="Time zone">{schedule.zone}</Fact>
        <Fact label="Next run">
          {paused ? (
            <Badge variant="secondary">Paused</Badge>
          ) : (
            fullTime(schedule.due_at_ms, now)
          )}
        </Fact>
        {kind === "reminder" || schedule.channel !== null ? (
          <Fact label="Runs in">{place}</Fact>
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
          {running ?? "Run now"}
        </Button>
        {paused ? null : pause}
        <Button
          size="sm"
          variant="secondary"
          disabled={!online}
          onClick={onEdit}
        >
          <Pencil aria-hidden="true" className="size-4" />
          Edit
        </Button>
      </div>
      <Problem>{problem}</Problem>
      {online ? null : (
        <p role="status" className="text-sm text-muted-foreground">
          {OFFLINE}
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
    </ConnectionDialog>
  );
}
