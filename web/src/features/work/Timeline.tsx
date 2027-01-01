import {
  Check,
  CircleCheck,
  CircleX,
  ListChecks,
  Maximize2,
  MessageCircleQuestionMark,
  MessageSquare,
  Reply,
  ShieldAlert,
  ShieldCheck,
  ShieldX,
} from "lucide-react";
import { useMemo, type ReactNode } from "react";

import { t, useT } from "../../i18n";
import { Button, cn } from "../../ui";
import { ActivityLine } from "../chat/ActivityRow";
import { Disclosure } from "../chat/Disclosure";
import { PlainText } from "../chat/PlainText";
import { JobIcon } from "../jobs/JobIcon";
import { Lines, Loading } from "./Lines";
import { useBody, type DetailState } from "./useWorkDetail";
import { useWorkHere } from "./useWork";
import type { Tab } from "./views";
import { Counts } from "./WorkIcon";
import {
  bytesOf,
  commandIn,
  entriesOf,
  isOver,
  linesOf,
  plan,
  splitPath,
  type Entry,
  type Step,
  type Tool,
  type WorkDetail,
} from "./work";

/** More tools than this in a row fold to one line, but for the last. */
const IN_SIGHT = 3;
/** How much of an output shows before it is opened by itself. */
const LAST_LINES = 8;

const ICON = "size-4 shrink-0";

/** One row, joined to the ones around it by the line through their icons. */
function Row({
  icon,
  dot = false,
  after,
  first,
  last,
  children,
  body,
}: {
  readonly icon?: ReactNode;
  readonly dot?: boolean;
  readonly after?: ReactNode;
  readonly first: boolean;
  readonly last: boolean;
  readonly children: ReactNode;
  readonly body?: ReactNode;
}) {
  return (
    <li
      data-above={!first || undefined}
      data-below={!last || undefined}
      data-dot={dot || undefined}
      className="activity-node min-w-0 text-sm"
    >
      <div className="flex min-h-8 min-w-0">
        <ActivityLine
          icon={
            dot ? <span aria-hidden="true" className="activity-dot" /> : icon
          }
          after={after}
        >
          {children}
        </ActivityLine>
      </div>
      {body === undefined || body === null ? null : (
        <div className="min-w-0 pr-2 pb-2 activity-body">{body}</div>
      )}
    </li>
  );
}

/** The end of an output, and the way to all of it. */
function OutputEnd({
  workId,
  step,
  title,
  onOpen,
}: {
  readonly workId: number;
  readonly step: Step;
  readonly title: string;
  readonly onOpen: (tab: Tab) => void;
}) {
  const say = useT();
  const { body, failed, retry } = useBody(workId, step.id);
  if (body === null) return <Loading failed={failed} onRetry={retry} />;
  const lines = linesOf(body.text);
  return (
    <div className="flex min-w-0 flex-col">
      <Lines lines={lines.slice(-LAST_LINES)} label={say("jobs.log.output")} />
      {lines.length > LAST_LINES || body.cut ? (
        <Button
          variant="ghost"
          size="sm"
          className="font-normal"
          onClick={() => {
            onOpen({ kind: "output", id: workId, step: step.id, title });
          }}
        >
          {body.cut
            ? say("work.allOutput")
            : say("work.allLines", { count: lines.length })}
          <Maximize2 aria-hidden="true" className={cn(ICON)} />
        </Button>
      ) : null}
    </div>
  );
}

/** How much output there is, before any of it is read. */
function outputSize({ lines, size }: Step): string {
  return lines !== null
    ? t("work.output", { count: lines })
    : t("work.outputSize", { size: Math.max(1, Math.round(size / 1024)) });
}

/** A tool it used: what it did, its edits in numbers, and its output. */
function ToolRow({
  workId,
  folder,
  tool: { step, output, edits },
  running,
  first,
  last,
  onOpen,
}: {
  readonly workId: number;
  readonly folder: string;
  readonly tool: Tool;
  /** It is what goes on now. */
  readonly running: boolean;
  readonly first: boolean;
  readonly last: boolean;
  readonly onOpen: (tab: Tab) => void;
}) {
  const say = useT();
  const [edit] = edits;
  const title =
    step?.summary ??
    (edit?.file ? splitPath(edit.file, folder).name : say("work.toolUnnamed"));
  const sum = (key: "added" | "removed") =>
    edits.reduce((all, one) => all + (one[key] ?? 0), 0);
  const line = (
    <>
      <span
        className={cn(
          "min-w-0 truncate",
          running ? "font-medium text-foreground" : "text-muted-foreground",
        )}
        title={title}
      >
        <PlainText text={title} />
      </span>
      {edits.length === 0 ? null : (
        <Counts added={sum("added")} removed={sum("removed")} />
      )}
    </>
  );
  const icon = running ? (
    <JobIcon state="running" />
  ) : (
    <span aria-hidden="true" className="activity-dot" />
  );
  if (output === null || output.size === 0) {
    return (
      <Row icon={icon} dot={!running} first={first} last={last}>
        {line}
      </Row>
    );
  }
  return (
    <li
      data-above={!first || undefined}
      data-below={!last || undefined}
      data-dot={!running || undefined}
      className="activity-node min-w-0"
    >
      <Disclosure
        row
        icon={icon}
        title={title}
        summary={
          <span className="flex min-w-0 items-center gap-2 text-sm">
            {line}
            <span className="shrink-0 text-muted-foreground">
              {outputSize(output)}
            </span>
          </span>
        }
      >
        {() => (
          <OutputEnd
            workId={workId}
            step={output}
            title={title}
            onOpen={onOpen}
          />
        )}
      </Disclosure>
    </li>
  );
}

/** Words that may be cut short here, and then open to all of them. */
function Words({
  workId,
  step,
  quiet = false,
}: {
  readonly workId: number;
  readonly step: Step;
  readonly quiet?: boolean;
}) {
  const say = useT();
  const text = step.summary.trim();
  // The engine keeps 240 bytes of a body in its summary.
  const whole = bytesOf(step.summary) >= step.size;
  const words = (shown: string) => (
    <p
      className={cn(
        "text-sm wrap-anywhere whitespace-pre-wrap select-text",
        quiet ? "text-muted-foreground" : "text-foreground",
      )}
    >
      <PlainText text={shown} />
    </p>
  );
  return whole ? (
    words(text)
  ) : (
    <Disclosure
      row
      icon={null}
      title={say("work.showAll")}
      summary={<span className="truncate text-sm">{text}</span>}
    >
      {() => <Whole workId={workId} step={step} render={words} />}
    </Disclosure>
  );
}

function Whole({
  workId,
  step,
  render,
}: {
  readonly workId: number;
  readonly step: Step;
  readonly render: (text: string) => ReactNode;
}) {
  const say = useT();
  const { body, failed, retry } = useBody(workId, step.id);
  return body === null ? (
    <Loading failed={failed} onRetry={retry} />
  ) : (
    <>
      {render(body.text.trim())}
      {body.cut ? (
        <p className="text-xs text-muted-foreground">{say("work.cut")}</p>
      ) : null}
    </>
  );
}

/** What was asked, what was answered, and why, as far as that is told. */
function Answer({
  workId,
  step,
  about,
}: {
  readonly workId: number;
  readonly step: Step;
  readonly about: Step | null;
}) {
  const say = useT();
  return (
    <div className="flex flex-col gap-1 rounded-lg bg-surface-raised p-3">
      {about === null ? null : <Words workId={workId} step={about} quiet />}
      <Words workId={workId} step={step} />
      {step.reason === null ? null : (
        <p className="text-xs wrap-anywhere text-muted-foreground select-text">
          {say("work.reason")} <PlainText text={step.reason} />
        </p>
      )}
    </div>
  );
}

const DECIDED = {
  approved: { Icon: ShieldCheck, color: "text-success", key: "work.approved" },
  auto_approved: {
    Icon: ShieldCheck,
    color: "text-muted-foreground",
    key: "work.autoApproved",
  },
  denied: { Icon: ShieldX, color: "text-destructive", key: "work.denied" },
} as const;

const isDecision = (kind: string): kind is keyof typeof DECIDED =>
  Object.hasOwn(DECIDED, kind);

function StepRow({
  workId,
  bot,
  entry: { step, about },
  waits,
  ...at
}: {
  readonly workId: number;
  readonly bot: string;
  readonly entry: Extract<Entry, { kind: "step" }>;
  /** It is what the work waits for now. */
  readonly waits: boolean;
  readonly first: boolean;
  readonly last: boolean;
}) {
  const say = useT();
  const { kind } = step;
  const title = (text: string, className?: string) => (
    <span className={cn("min-w-0 truncate font-medium", className)}>
      {text}
    </span>
  );
  if (isDecision(kind)) {
    const { Icon, color, key } = DECIDED[kind];
    return (
      <Row
        {...at}
        icon={<Icon aria-hidden="true" className={cn(ICON, color)} />}
      >
        <span className="shrink-0 font-medium">{say(key)}</span>
        {about === null ? null : (
          <span className="truncate font-mono text-xs text-muted-foreground">
            <PlainText text={commandIn(about.summary)} strict />
          </span>
        )}
      </Row>
    );
  }
  switch (kind) {
    case "approval":
      return (
        <Row
          {...at}
          icon={
            <ShieldAlert
              aria-hidden="true"
              className={cn(ICON, waits && "text-waiting")}
            />
          }
        >
          {title(
            say(waits ? "work.waitsApproval" : "work.askedApproval"),
            waits ? "text-waiting" : undefined,
          )}
        </Row>
      );
    case "question":
      return (
        <Row
          {...at}
          icon={
            <MessageCircleQuestionMark
              aria-hidden="true"
              className={cn(ICON, waits && "text-waiting")}
            />
          }
          // What still waits stands whole beside its buttons.
          body={waits ? null : <Words workId={workId} step={step} quiet />}
        >
          {title(say("work.asked"), waits ? "text-waiting" : undefined)}
        </Row>
      );
    case "bot_answer":
    case "user_answer":
      return (
        <Row
          {...at}
          icon={<Reply aria-hidden="true" className={cn(ICON)} />}
          body={<Answer workId={workId} step={step} about={about} />}
        >
          {title(
            kind === "bot_answer"
              ? say("work.botAnswered", { name: bot })
              : say("work.youAnswered"),
          )}
        </Row>
      );
    case "instruction":
      return (
        <Row
          {...at}
          icon={<MessageSquare aria-hidden="true" className={cn(ICON)} />}
          body={<Words workId={workId} step={step} />}
        >
          {title(say("work.instructed"))}
        </Row>
      );
    case "done":
      return (
        <Row
          {...at}
          icon={<JobIcon state="succeeded" />}
          body={
            step.size === 0 ? undefined : <Words workId={workId} step={step} />
          }
        >
          {title(say("work.finished"))}
        </Row>
      );
    case "failed":
      return (
        <Row
          {...at}
          icon={
            <CircleX
              aria-hidden="true"
              className={cn(ICON, "text-destructive")}
            />
          }
        >
          {title(say("jobs.failed"))}
        </Row>
      );
    case "step": {
      const planned = plan(step.summary);
      const Icon = planned?.state === "completed" ? Check : ListChecks;
      return (
        <Row {...at} icon={<Icon aria-hidden="true" className={cn(ICON)} />}>
          <span className="min-w-0 truncate text-foreground">
            <PlainText text={planned?.text ?? step.summary} />
          </span>
        </Row>
      );
    }
    default:
      return (
        <Row
          {...at}
          icon={<MessageSquare aria-hidden="true" className={cn(ICON)} />}
        >
          <div className="min-w-0 flex-1 py-1">
            <Words workId={workId} step={step} />
          </div>
        </Row>
      );
  }
}

/**
 * What a session did, oldest first. Many tools in a row are one line that
 * opens to them; a body is read only once its line is opened, and older steps
 * only when asked for.
 */
export function Timeline({
  detail,
  older,
  onOpen,
}: {
  readonly detail: WorkDetail;
  readonly older: DetailState["older"];
  readonly onOpen: (tab: Tab) => void;
}) {
  const say = useT();
  const { botName } = useWorkHere();
  const { work, steps, folder, pending } = detail;
  const entries = useMemo(() => entriesOf(steps), [steps]);
  const over = isOver(work.state);
  const busy = !over && !work.needsUser;
  const end = entries.at(-1);
  // What goes on now is the last tool, unless something else came after it.
  const toolRuns = busy && end?.kind === "tools";
  const tool = (one: Tool, index: number, all: number, at: InPlace) => (
    <ToolRow
      key={one.step?.id ?? one.output?.id ?? one.edits[0]?.id ?? index}
      workId={work.id}
      folder={folder}
      tool={one}
      running={at.running && index === all - 1}
      first={at.first && index === 0}
      last={at.last && index === all - 1}
      onOpen={onOpen}
    />
  );
  return (
    <div className="flex min-w-0 flex-col">
      {detail.more ? (
        <Button
          variant="ghost"
          size="sm"
          className="self-start font-normal"
          disabled={older.loading}
          onClick={older.load}
        >
          {say(older.failed ? "work.olderFailed" : "work.older")}
        </Button>
      ) : null}
      <ul className="flex min-w-0 flex-col">
        {entries.map((entry, index) => {
          const first = index === 0;
          const last = index === entries.length - 1 && (toolRuns || !busy);
          if (entry.kind === "step") {
            return (
              <StepRow
                key={entry.id}
                workId={work.id}
                bot={botName(work.botId)}
                entry={entry}
                waits={entry.id === pending?.id}
                first={first}
                last={last}
              />
            );
          }
          const running = toolRuns && entry === end;
          const { tools } = entry;
          if (tools.length <= IN_SIGHT) {
            return tools.map((one, at) =>
              tool(one, at, tools.length, { first, last, running }),
            );
          }
          const folded = tools.slice(0, -1);
          const count = say("work.tools", { count: folded.length });
          return [
            <li key={entry.id} className="min-w-0">
              <Disclosure
                row
                nested
                below
                icon={<CircleCheck aria-hidden="true" className={cn(ICON)} />}
                title={count}
                summary={
                  <span className="truncate text-sm font-medium">{count}</span>
                }
              >
                {() => (
                  <ul className="flex min-w-0 flex-col">
                    {folded.map((one, at) =>
                      tool(one, at, folded.length + 1, {
                        first: false,
                        last: false,
                        running: false,
                      }),
                    )}
                  </ul>
                )}
              </Disclosure>
            </li>,
            tool(
              tools.at(-1) ?? { step: null, output: null, edits: [] },
              1,
              2,
              {
                first: false,
                last,
                running,
              },
            ),
          ];
        })}
        {busy && !toolRuns ? (
          <Row
            icon={<JobIcon state="running" />}
            first={entries.length === 0}
            last
          >
            <span className="font-medium">
              {say(
                work.state === "bot_question"
                  ? "work.botAnswering"
                  : work.state === "stopping"
                    ? "jobs.stopping"
                    : "work.goesOn",
                { name: botName(work.botId) },
              )}
            </span>
          </Row>
        ) : null}
      </ul>
    </div>
  );
}

interface InPlace {
  readonly first: boolean;
  readonly last: boolean;
  readonly running: boolean;
}
