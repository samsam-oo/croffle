import { ChevronRight, Pause, Pencil, Play, Trash2 } from "lucide-react";
import { useId, useRef, useState, type ReactNode, type RefObject } from "react";

import { BotAvatar } from "../features/bots/BotAvatar";
import { ConnectionDialog } from "../features/settings/ConnectionDialog";
import { ConnectionActions } from "../features/settings/ConnectionRow";
import { Confirm } from "../features/settings/McpPage";
import { Badge, Button } from "../ui";
import { botName, chatName, RunsIn, type Places } from "./ScheduleParts";
import {
  fullTime,
  nextRun,
  ruleWords,
  runTitle,
  type Run,
  type Schedule,
} from "./schedules";

const OUTCOMES = {
  running: { label: "Running", variant: "working" },
  done: { label: "Done", variant: "success" },
  failed: { label: "Failed", variant: "destructive" },
  waiting: { label: "Waiting for approval", variant: "warning" },
} as const;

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
  onOpen,
}: {
  readonly run: Run;
  /** Opens its chat. */
  readonly onOpen: () => void;
}) {
  const { label, variant } = OUTCOMES[run.outcome];
  return (
    <li>
      <Button
        variant="ghost"
        onClick={onOpen}
        className="
          w-full min-w-0 justify-start gap-3 rounded-lg px-3 py-2 text-left
          font-normal whitespace-normal text-foreground
        "
      >
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="text-base">{fullTime(run.time)}</span>
          {run.note === undefined ? null : (
            <span className="text-sm wrap-anywhere text-muted-foreground">
              {run.note}
            </span>
          )}
        </span>
        <Badge variant={variant} dot>
          {label}
        </Badge>
        <ChevronRight
          aria-hidden="true"
          className="size-4 shrink-0 text-muted-foreground"
        />
      </Button>
    </li>
  );
}

/** One schedule with everything about it: a dialog, on a phone a sheet. */
export function ScheduleDetail({
  schedule,
  places,
  returnFocus,
  onChange,
  onRun,
  onEdit,
  onDelete,
  onOpenChat,
  onClose,
}: {
  readonly schedule: Schedule;
  readonly places: Places;
  readonly returnFocus: RefObject<HTMLElement | null>;
  readonly onChange: (
    change: Partial<Pick<Schedule, "new_chat" | "paused">>,
  ) => void;
  readonly onRun: () => void;
  readonly onEdit: () => void;
  readonly onDelete: () => void;
  /** Opens a chat, named here only by its title. */
  readonly onOpenChat: (title: string) => void;
  readonly onClose: () => void;
}) {
  const runsId = useId();
  const menu = useRef<HTMLButtonElement>(null);
  const [asking, setAsking] = useState(false);
  const { bot, kind, paused, runs, text } = schedule;
  const name = botName(places, bot);
  const chat = chatName(places, schedule.chat);
  const next = nextRun(schedule);
  const running = runs[0]?.outcome === "running";
  const keep = () => {
    setAsking(false);
    menu.current?.focus();
  };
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
          busy={false}
          onConfirm={onDelete}
          onKeep={keep}
        />
      ) : null}
      <div className="flex min-w-0 items-start gap-3">
        <BotAvatar name={name} botId={bot} />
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
          ) : next === null ? (
            "None"
          ) : (
            fullTime(next)
          )}
        </Fact>
        {kind === "reminder" ? <Fact label="Runs in">{chat}</Fact> : null}
      </dl>
      <div className="flex flex-wrap gap-2">
        {paused ? (
          <Button
            size="sm"
            onClick={() => {
              onChange({ paused: false });
            }}
          >
            <Play aria-hidden="true" className="size-4" />
            Resume
          </Button>
        ) : null}
        <Button
          size="sm"
          variant={paused ? "secondary" : "default"}
          disabled={running}
          onClick={onRun}
        >
          {running ? "Running…" : "Run now"}
        </Button>
        {paused ? null : (
          <Button
            size="sm"
            variant="secondary"
            onClick={() => {
              onChange({ paused: true });
            }}
          >
            <Pause aria-hidden="true" className="size-4" />
            Pause
          </Button>
        )}
        <Button size="sm" variant="secondary" onClick={onEdit}>
          <Pencil aria-hidden="true" className="size-4" />
          Edit
        </Button>
      </div>
      {kind === "prompt" ? (
        <RunsIn
          value={schedule.new_chat}
          onChange={(newChat) => {
            onChange({ new_chat: newChat });
          }}
        >
          {chat}
        </RunsIn>
      ) : null}
      <section aria-labelledby={runsId} className="flex flex-col gap-1">
        <h3 id={runsId} className="text-sm font-medium">
          Recent runs
        </h3>
        {runs.length === 0 ? (
          <p className="text-sm text-muted-foreground">No runs yet.</p>
        ) : (
          <ul className="-mx-3 flex flex-col">
            {runs.map((run) => (
              <RunRow
                key={run.id}
                run={run}
                onOpen={() => {
                  onOpenChat(run.new_chat ? runTitle(schedule, run) : chat);
                }}
              />
            ))}
          </ul>
        )}
      </section>
    </ConnectionDialog>
  );
}
